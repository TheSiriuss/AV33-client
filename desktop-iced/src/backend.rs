#[derive(Debug, Clone)]
struct BackendInfo {
    url: String,
    message: String,
    pid: Option<u32>,
}

async fn start_backend() -> Result<BackendInfo, String> {
    if let Ok(url) = std::env::var("AV33_BACKEND_URL") {
        if !url.trim().is_empty() {
            return Ok(BackendInfo {
                url: url.trim().to_string(),
                message: format!("using backend {url}"),
                pid: None,
            });
        }
    }
    let backend = materialize_embedded_runtime()?
        .or_else(find_backend_binary)
        .ok_or_else(|| "AV33 backend is not embedded and av33-app.exe was not found".to_string())?;
    let listen = reserve_local_listen()?;
    let url = format!("http://{listen}");
    let mut command = Command::new(&backend);
    command
        .arg("--listen")
        .arg(&listen)
        .arg("--no-open")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(cwd) = package_root(&backend) {
        command.current_dir(cwd);
    }
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    let child = command
        .spawn()
        .map_err(|err| format!("start backend: {err}"))?;
    let backend_pid = child.id();
    drop(child);

    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(8) {
        if wait_health(&url, Duration::from_millis(500)).await {
            return Ok(BackendInfo {
                url: url.clone(),
                message: format!("backend ready at {url}"),
                pid: Some(backend_pid),
            });
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Err("backend did not become ready".to_string())
}

fn materialize_embedded_runtime() -> Result<Option<PathBuf>, String> {
    if !HAS_EMBEDDED_RUNTIME
        || EMBEDDED_BACKEND.is_empty()
        || EMBEDDED_CORE.is_empty()
        || EMBEDDED_XRAY.is_empty()
        || EMBEDDED_WINTUN.is_empty()
    {
        return Ok(None);
    }
    let runtime = state_dir().join("runtime");
    fs::create_dir_all(&runtime)
        .map_err(|err| format!("create embedded runtime directory: {err}"))?;
    let backend = write_embedded_file(&runtime, "av33-app.exe", EMBEDDED_BACKEND)?;
    let core = write_embedded_file(&runtime, "sing-box.exe", EMBEDDED_CORE)?;
    let xray = write_embedded_file(&runtime, "xray.exe", EMBEDDED_XRAY)?;
    write_embedded_file(&runtime, "wintun.dll", EMBEDDED_WINTUN)?;
    std::env::set_var("AV33_SING_BOX", &core);
    std::env::set_var("AV33_XRAY", &xray);
    Ok(Some(backend))
}

fn write_embedded_file(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let path = dir.join(name);
    if fs::read(&path).ok().as_deref() == Some(bytes) {
        return Ok(path);
    }
    let temporary = dir.join(format!("{name}.{}.tmp", std::process::id()));
    fs::write(&temporary, bytes).map_err(|err| format!("extract embedded {name}: {err}"))?;
    if path.exists() {
        fs::remove_file(&path).map_err(|err| format!("replace embedded {name}: {err}"))?;
    }
    fs::rename(&temporary, &path).map_err(|err| format!("activate embedded {name}: {err}"))?;
    Ok(path)
}

fn reserve_local_listen() -> Result<String, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|err| format!("reserve local backend port: {err}"))?;
    let addr = listener
        .local_addr()
        .map_err(|err| format!("read local backend port: {err}"))?;
    drop(listener);
    Ok(addr.to_string())
}

async fn wait_health(base: &str, timeout: Duration) -> bool {
    reqwest::Client::new()
        .get(format!("{base}/api/client/status"))
        .timeout(timeout)
        .send()
        .await
        .is_ok()
}

fn find_backend_binary() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    let cwd = std::env::current_dir().ok();
    let mut candidates = Vec::new();
    if let Some(dir) = exe_dir {
        candidates.push(dir.join("av33-app.exe"));
        candidates.push(dir.join("bin").join("av33-app-windows-amd64.exe"));
    }
    if let Some(dir) = cwd {
        candidates.push(dir.join("av33-app.exe"));
        candidates.push(dir.join("dist").join("av33-app.exe"));
        candidates.push(
            dir.join("dist")
                .join("bin")
                .join("av33-app-windows-amd64.exe"),
        );
        candidates.push(
            dir.join("dist")
                .join("packages-shutdown")
                .join("av33-windows-amd64")
                .join("av33-app.exe"),
        );
    }
    candidates.into_iter().find(|path| path.is_file())
}

fn package_root(path: &Path) -> Option<PathBuf> {
    path.parent().map(Path::to_path_buf)
}

async fn api_join(
    base: String,
    server: ServerItem,
    key: String,
    device_id: String,
) -> Result<JoinData, ApiError> {
    let url = format!(
        "{base}/api/agent/join?agent_url={}",
        urlencoding::encode(&server.agent_url)
    );
    post_json(
        &url,
        json!({
            "key": key,
            "host": server.host,
            "device_name": "windows-iced",
            "client_device_id": device_id
        }),
    )
    .await
}

async fn api_connect(
    base: String,
    agent_url: String,
    profile: Value,
    device_id: String,
    access_token: String,
    split_tunnel: Value,
    bypass_hosts: Vec<String>,
) -> Result<ClientStatus, ApiError> {
    post_json(
        &format!("{base}/api/client/start"),
        json!({
            "profile": profile,
            "sing_box_path": "auto",
            "mixed_port": 0,
            "tun": true,
            "platform": platform_name(),
            "split_tunnel": split_tunnel,
            "bypass_hosts": bypass_hosts,
            "access_check_url": if device_id.is_empty() { "".to_string() } else { format!("{}/access", agent_url.trim_end_matches('/')) },
            "device_id": device_id,
            "access_token": access_token,
        }),
    )
    .await
}

async fn api_stop(base: String) -> Result<ClientStatus, ApiError> {
    post_json(&format!("{base}/api/client/stop"), json!({})).await
}
async fn api_status(base: String) -> Result<ClientStatus, ApiError> {
    get_json(&format!("{base}/api/client/status")).await
}
async fn api_logs(base: String) -> Result<ClientLogs, ApiError> {
    get_json(&format!("{base}/api/client/logs?lines=80")).await
}

async fn api_diagnostics(base: String) -> Result<ClientDiagnostics, ApiError> {
    post_json(&format!("{base}/api/client/diagnostics"), json!({})).await
}

async fn get_json<T: for<'de> Deserialize<'de>>(url: &str) -> Result<T, ApiError> {
    let response = reqwest::Client::new()
        .get(url)
        .timeout(Duration::from_secs(35))
        .send()
        .await
        .map_err(ApiError::transport)?;
    decode_response(response).await
}

async fn post_json<T: for<'de> Deserialize<'de>>(url: &str, body: Value) -> Result<T, ApiError> {
    let response = reqwest::Client::new()
        .post(url)
        .json(&body)
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .map_err(ApiError::transport)?;
    decode_response(response).await
}

async fn decode_response<T: for<'de> Deserialize<'de>>(
    response: reqwest::Response,
) -> Result<T, ApiError> {
    let status = response.status();
    let text = response.text().await.map_err(ApiError::transport)?;
    if !status.is_success() {
        let message = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|value| {
                value
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| text.clone());
        return Err(ApiError {
            message: format!("HTTP {status}: {message}"),
        });
    }
    serde_json::from_str(&text).map_err(|err| ApiError {
        message: format!("decode response: {err}: {text}"),
    })
}

#[derive(Debug, Clone)]
struct ApiError {
    message: String,
}
impl ApiError {
    fn transport(err: impl fmt::Display) -> Self {
        Self {
            message: err.to_string(),
        }
    }
}
impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

fn choice_hash(value: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(value.as_bytes());
    format!("sha256:{:x}", digest.finalize())
}

fn serialize_choice_hash<S>(value: &str, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_str(&choice_hash(value))
}

fn serialize_optional_choice_hash<S>(
    value: &Option<String>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    match value {
        Some(value) => serializer.serialize_some(&choice_hash(value)),
        None => serializer.serialize_none(),
    }
}

fn resolve_saved_server_id(value: &str) -> String {
    default_servers()
        .into_iter()
        .find(|server| server.id == value || choice_hash(&server.id) == value)
        .map(|server| server.id)
        .unwrap_or_else(|| value.to_string())
}

fn resolve_saved_protocol_id(join: &JoinData, value: Option<String>) -> Option<String> {
    let value = value?;
    join.profiles.iter().find_map(|profile| {
        let id = profile_id_of(profile);
        (id == value || choice_hash(&id) == value).then_some(id)
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedSession {
    key: String,
    #[serde(default)]
    join: Option<JoinData>,
    #[serde(default)]
    joins: Vec<SavedJoin>,
    #[serde(serialize_with = "serialize_choice_hash")]
    selected_server_id: String,
    #[serde(serialize_with = "serialize_optional_choice_hash")]
    selected_protocol_id: Option<String>,
    #[serde(default)]
    split_mode: String,
    #[serde(default)]
    split_processes: Vec<String>,
    #[serde(default)]
    split_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PortableState {
    #[serde(default)]
    version: u8,
    #[serde(default)]
    key: String,
    #[serde(default)]
    session: Option<SavedSession>,
    #[serde(default)]
    theme: String,
}

impl PortableState {
    fn is_empty(&self) -> bool {
        self.key.trim().is_empty() && self.session.is_none() && self.theme.trim().is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedJoin {
    #[serde(serialize_with = "serialize_choice_hash")]
    server_id: String,
    join: JoinData,
    #[serde(serialize_with = "serialize_optional_choice_hash")]
    selected_protocol_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JoinData {
    device: PublicDevice,
    invite: PublicInvite,
    #[serde(default)]
    servers: Vec<ServerItem>,
    #[serde(default)]
    profiles: Vec<Value>,
    #[serde(default)]
    client_server_id: String,
    #[serde(default)]
    client_server_host: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PublicDevice {
    id: String,
    #[serde(default)]
    access_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PublicInvite {
    expires_at: Option<String>,
    valid_days_after: Option<i64>,
    max_devices: Option<i64>,
    speed_limit_mbps: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ServerItem {
    id: String,
    name: String,
    host: String,
    #[serde(default)]
    agent_url: String,
    #[serde(default)]
    city: String,
    #[serde(default)]
    country: String,
    #[serde(default)]
    lat: f64,
    #[serde(default)]
    lon: f64,
    #[serde(skip)]
    up: Option<bool>,
    #[serde(skip)]
    ping_ms: Option<i64>,
    #[serde(skip)]
    error: String,
    #[serde(skip)]
    probe_failures: u8,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ClientStatus {
    #[serde(default)]
    running: bool,
    protocol_id: Option<String>,
    probe: Option<ClientProbe>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ClientProbe {
    #[serde(default)]
    proxy_ok: bool,
    #[serde(default)]
    system_ok: bool,
    #[serde(default)]
    proxy_dns_ok: bool,
    #[serde(default)]
    system_dns_ok: bool,
    #[serde(default)]
    proxy_ip: Option<String>,
    #[serde(default)]
    system_ip: Option<String>,
    #[serde(default)]
    proxy_error: Option<String>,
    #[serde(default)]
    system_error: Option<String>,
    #[serde(default)]
    proxy_dns_error: Option<String>,
    #[serde(default)]
    system_dns_error: Option<String>,
    effective_note: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ClientDiagnostics {
    #[serde(default)]
    running: bool,
    protocol_id: Option<String>,
    probe: Option<ClientProbe>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ClientLogs {
    log_path: Option<String>,
    event_log: Option<String>,
    #[serde(default)]
    lines: Vec<String>,
}

fn default_servers() -> Vec<ServerItem> {
    vec![
        ServerItem {
            id: "av33-primary".to_string(),
            name: "London 1Gbit".to_string(),
            host: "132.243.207.174".to_string(),
            agent_url: "https://132.243.207.174".to_string(),
            city: "London".to_string(),
            country: "United Kingdom".to_string(),
            lat: 51.5072,
            lon: -0.1276,
            up: None,
            ping_ms: None,
            error: String::new(),
            probe_failures: 0,
        },
        ServerItem {
            id: "av33-helsinki".to_string(),
            name: "Helsinki 1Gbit".to_string(),
            host: "87.58.213.64".to_string(),
            agent_url: "http://87.58.213.64:4833".to_string(),
            city: "Helsinki".to_string(),
            country: "Finland".to_string(),
            lat: 60.1699,
            lon: 24.9384,
            up: None,
            ping_ms: None,
            error: String::new(),
            probe_failures: 0,
        },
    ]
}

fn merge_servers(state: &mut Av33) {
    let mut merged = default_servers();
    for server in &mut merged {
        if let Some(previous) = state.servers.iter().find(|item| item.id == server.id) {
            server.up = previous.up;
            server.ping_ms = previous.ping_ms;
            server.error = previous.error.clone();
            server.probe_failures = previous.probe_failures;
        }
    }
    state.servers = merged;
    state.selected_server_id = normalize_server_id(&state.selected_server_id);
    if !state
        .servers
        .iter()
        .any(|server| server.id == state.selected_server_id)
    {
        state.selected_server_id = state
            .servers
            .first()
            .map(|server| server.id.clone())
            .unwrap_or_default();
    }
}

fn normalize_server_id(id: &str) -> String {
    match id {
        "av33-amsterdam" => "av33-helsinki".to_string(),
        known if default_servers().iter().any(|server| server.id == known) => known.to_string(),
        _ => "av33-primary".to_string(),
    }
}

fn profile_id_of(profile: &Value) -> String {
    profile
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}
fn profile_name_of(profile: &Value) -> String {
    profile
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| display_protocol_id(&profile_id_of(profile)))
}

fn profile_uri_of(profile: &Value) -> Option<String> {
    profile
        .get("uri")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|uri| !uri.is_empty())
        .map(str::to_string)
}

fn diagnostics_summary(report: &ClientDiagnostics) -> String {
    let Some(probe) = report.probe.as_ref() else {
        return "Diagnostics finished: no probe data returned.".to_string();
    };
    let check = |ok: bool| if ok { "OK" } else { "FAIL" };
    let proxy_ip = probe.proxy_ip.as_deref().unwrap_or("-");
    let system_ip = probe.system_ip.as_deref().unwrap_or("-");
    let error = probe
        .proxy_error
        .as_deref()
        .or(probe.system_error.as_deref())
        .or(probe.proxy_dns_error.as_deref())
        .or(probe.system_dns_error.as_deref())
        .unwrap_or("");
    let protocol = report
        .protocol_id
        .as_deref()
        .map(display_protocol_id)
        .unwrap_or_else(|| "none".to_string());
    format!(
        "Diagnostics: {} / {}: proxy={} ({}), system={} ({}), proxy DNS={}, system DNS={}. {}{}",
        if report.running { "running" } else { "stopped" },
        protocol,
        check(probe.proxy_ok),
        proxy_ip,
        check(probe.system_ok),
        system_ip,
        check(probe.proxy_dns_ok),
        check(probe.system_dns_ok),
        probe
            .effective_note
            .as_deref()
            .unwrap_or("No additional note."),
        if error.is_empty() {
            "".to_string()
        } else {
            format!(" Error: {error}")
        },
    )
}

fn time_stamp_for_filename() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    now.to_string()
}

fn profile_uses_legacy_vless_port(profile: &Value) -> bool {
    profile_id_of(profile) == "vless-reality"
        && profile
            .get("uri")
            .and_then(Value::as_str)
            .is_some_and(|uri| uri.contains(":443?"))
}

fn display_protocol_id(id: &str) -> String {
    match id {
        "vless-reality" => "VLESS REALITY",
        "hysteria2" => "Hysteria2",
        "trojan-anytls-shadowtls" => "Trojan",
        "shadowsocks-2022" => "Shadowsocks 2022",
        "amneziawg2" => "AmneziaWG 2",
        "" => "unknown",
        other => other,
    }
    .to_string()
}

fn state_dir() -> PathBuf {
    if let Ok(root) = std::env::var("AV33_PERSISTENT_STATE_DIR") {
        if !root.trim().is_empty() {
            return PathBuf::from(root).join("iced");
        }
    }
    if let Ok(root) = std::env::var("AV33_PORTABLE_DIR") {
        if !root.trim().is_empty() {
            return PathBuf::from(root).join("data").join("iced");
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("AV33").join("iced");
    }
    std::env::temp_dir().join("AV33").join("iced")
}
fn session_path() -> PathBuf {
    state_dir().join("session.json")
}
fn theme_path() -> PathBuf {
    state_dir().join("theme.txt")
}
fn device_path() -> PathBuf {
    state_dir().join("device-id.txt")
}

fn legacy_state_file(name: &str) -> Option<PathBuf> {
    std::env::var_os("AV33_LEGACY_STATE_DIR")
        .map(PathBuf::from)
        .map(|root| root.join("iced").join(name))
}

fn theme_from_str(value: &str) -> AppTheme {
    match value.trim() {
        "light" => AppTheme::Light,
        "dark" => AppTheme::Dark,
        _ => AppTheme::System,
    }
}

fn load_theme() -> AppTheme {
    if HAS_EMBEDDED_RUNTIME {
        if let Some(theme) = load_portable_state()
            .map(|state| state.theme)
            .filter(|theme| !theme.trim().is_empty())
        {
            return theme_from_str(&theme);
        }
        if let Some(path) = legacy_state_file("theme.txt") {
            if let Ok(theme) = fs::read_to_string(path) {
                return theme_from_str(&theme);
            }
        }
    }
    theme_from_str(&fs::read_to_string(theme_path()).unwrap_or_default())
}

fn save_theme(theme: AppTheme) -> Result<(), String> {
    fs::create_dir_all(state_dir()).map_err(|err| err.to_string())?;
    fs::write(theme_path(), theme.as_str()).map_err(|err| err.to_string())?;
    if HAS_EMBEDDED_RUNTIME {
        let mut state = load_portable_state().unwrap_or_default();
        state.version = 2;
        state.theme = theme.as_str().to_string();
        schedule_portable_state_update(&state)?;
    }
    Ok(())
}

#[cfg(any())]
mod retired_live_map_data {
    fn map_data_path() -> PathBuf {
        state_dir().join("map-data.json")
    }

    fn unix_now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_secs())
            .unwrap_or(0)
    }

    fn utc_day_label(timestamp: u64) -> String {
        // Civil date conversion from Howard Hinnant's public-domain algorithm.
        let days = (timestamp / 86_400) as i64 + 719_468;
        let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
        let day_of_era = days - era * 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let year = year_of_era + era * 400;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month_prime = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
        let month = month_prime + if month_prime < 10 { 3 } else { -9 };
        let year = year + if month <= 2 { 1 } else { 0 };
        format!("{year:04}-{month:02}-{day:02}")
    }

    async fn load_map_data() -> Result<MapData, String> {
        let cached = fs::read_to_string(map_data_path())
            .ok()
            .and_then(|raw| serde_json::from_str::<MapData>(&raw).ok());
        let now = unix_now();
        if let Some(data) = cached.clone().filter(|data| {
            data.source_version == MAP_DATA_SCHEMA_VERSION
                && data.fetched_at > 0
                && now.saturating_sub(data.fetched_at) < MAP_DATA_CACHE_TTL
        }) {
            return Ok(data);
        }

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(35))
            .user_agent("AV33 portable map/1.0")
            .build()
            .map_err(|err| format!("map HTTP client: {err}"))?;
        let mut errors = Vec::new();

        let control = match fetch_text(&client, ISW_CONTROL_URL).await {
            Ok(raw) => parse_geojson_polygons(&raw, "Новороссия (Novorossia)"),
            Err(err) => Err(err),
        };
        let russian_gains = match fetch_text(&client, ISW_RUSSIAN_GAINS_URL).await {
            Ok(raw) => parse_geojson_polygons(&raw, "Новороссия (Novorossia)"),
            Err(err) => Err(err),
        };
        let ukrainian_gains = match fetch_text(&client, ISW_UKRAINIAN_GAINS_URL).await {
            Ok(raw) => parse_geojson_polygons(&raw, "Укростан (Ukrostan)"),
            Err(err) => Err(err),
        };
        let speed = match fetch_text(&client, OOKLA_GLOBAL_INDEX_URL).await {
            Ok(html) => parse_ookla_global_index_html(&html),
            Err(err) => Err(err),
        };

        let (control_polygons, russian_gains, ukrainian_gains, (speed_by_country, speed_date)) = (
            control.unwrap_or_else(|err| {
                errors.push(format!("ISW control: {err}"));
                cached
                    .as_ref()
                    .map(|data| data.control_polygons.clone())
                    .unwrap_or_default()
            }),
            russian_gains.unwrap_or_else(|err| {
                errors.push(format!("ISW Russian gains: {err}"));
                cached
                    .as_ref()
                    .map(|data| data.russian_gains.clone())
                    .unwrap_or_default()
            }),
            ukrainian_gains.unwrap_or_else(|err| {
                errors.push(format!("ISW Ukrainian gains: {err}"));
                cached
                    .as_ref()
                    .map(|data| data.ukrainian_gains.clone())
                    .unwrap_or_default()
            }),
            speed.unwrap_or_else(|err| {
                errors.push(format!("Ookla Global Index: {err}"));
                cached
                    .as_ref()
                    .map(|data| (data.speed_by_country.clone(), data.speed_date.clone()))
                    .unwrap_or_default()
            }),
        );

        if control_polygons.is_empty() && speed_by_country.is_empty() {
            return Err(if errors.is_empty() {
                "no map data returned".to_string()
            } else {
                errors.join("; ")
            });
        }

        let data = MapData {
            source_version: MAP_DATA_SCHEMA_VERSION,
            fetched_at: now,
            checked_at_label: format!("{} · ISW/Ookla", utc_day_label(now)),
            source_error: errors.join("; "),
            control_polygons,
            russian_gains,
            ukrainian_gains,
            speed_by_country,
            speed_date,
        };
        let _ = fs::create_dir_all(state_dir());
        if let Ok(raw) = serde_json::to_vec(&data) {
            let _ = fs::write(map_data_path(), raw);
        }
        Ok(data)
    }

    async fn fetch_text(client: &reqwest::Client, url: &str) -> Result<String, String> {
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|err| format!("request failed: {err}"))?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        response
            .text()
            .await
            .map_err(|err| format!("read response: {err}"))
    }

    fn parse_geojson_polygons(raw: &str, label: &str) -> Result<Vec<MapPolygon>, String> {
        let root: Value = serde_json::from_str(raw).map_err(|err| format!("GeoJSON: {err}"))?;
        let features = root
            .get("features")
            .and_then(Value::as_array)
            .ok_or_else(|| "GeoJSON feature collection is missing".to_string())?;
        let mut polygons = Vec::new();
        for feature in features {
            let Some(geometry) = feature.get("geometry") else {
                continue;
            };
            let geometry_type = geometry.get("type").and_then(Value::as_str).unwrap_or("");
            let Some(coordinates) = geometry.get("coordinates") else {
                continue;
            };
            let mut rings = Vec::new();
            match geometry_type {
                "Polygon" => parse_polygon_rings(coordinates, &mut rings),
                "MultiPolygon" => {
                    if let Some(polygons_value) = coordinates.as_array() {
                        for polygon in polygons_value {
                            parse_polygon_rings(polygon, &mut rings);
                        }
                    }
                }
                _ => {}
            }
            if !rings.is_empty() {
                polygons.push(MapPolygon {
                    label: label.to_string(),
                    rings,
                });
            }
        }
        Ok(polygons)
    }

    fn parse_polygon_rings(value: &Value, output: &mut CountryRings) {
        let Some(rings) = value.as_array() else {
            return;
        };
        for ring in rings {
            let Some(points) = ring.as_array() else {
                continue;
            };
            let parsed = points
                .iter()
                .filter_map(|point| {
                    let pair = point.as_array()?;
                    Some((
                        pair.first()?.as_f64()? as f32,
                        pair.get(1)?.as_f64()? as f32,
                    ))
                })
                .filter(|(lon, lat)| lon.is_finite() && lat.is_finite())
                .collect::<Vec<_>>();
            if parsed.len() >= 3 {
                output.push(parsed);
            }
        }
    }

    fn parse_ookla_global_index_html(raw: &str) -> Result<(HashMap<String, f32>, String), String> {
        let marker = "var results = ";
        let start = raw
            .find(marker)
            .map(|index| index + marker.len())
            .ok_or_else(|| "Ookla page did not expose the results payload".to_string())?;
        let end = raw[start..]
            .find(';')
            .map(|index| start + index)
            .ok_or_else(|| "Ookla results payload is incomplete".to_string())?;
        let root: Value = serde_json::from_str(&raw[start..end])
            .map_err(|err| format!("Ookla results JSON: {err}"))?;
        let rows = root
            .get("fixedMean")
            .and_then(Value::as_array)
            .ok_or_else(|| "Ookla fixedMean data is missing".to_string())?;
        let mut values = HashMap::new();
        let mut date = String::new();
        for row in rows {
            let Some(country) = row
                .get("country")
                .and_then(|value| value.get("country_name"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            if date.is_empty() {
                date = row
                    .get("global_index_date")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
            }
            if let Some(speed) = row
                .get("download_mbps")
                .and_then(Value::as_str)
                .and_then(|value| value.parse::<f32>().ok())
            {
                values.insert(country.to_string(), speed);
            }
        }
        if values.is_empty() {
            return Err("Ookla fixedMean contained no country speeds".to_string());
        }
        Ok((values, date))
    }
}

async fn load_session() -> Option<SavedSession> {
    if HAS_EMBEDDED_RUNTIME {
        if let Some(session) = load_portable_state().and_then(|state| state.session) {
            return Some(session);
        }
        if let Some(path) = legacy_state_file("session.json") {
            if let Some(session) = fs::read_to_string(path)
                .ok()
                .and_then(|raw| serde_json::from_str(&raw).ok())
            {
                return Some(session);
            }
        }
    }
    fs::read_to_string(session_path())
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
}

fn save_session(session: SavedSession) -> Result<(), String> {
    fs::create_dir_all(state_dir()).map_err(|err| err.to_string())?;
    let data = serde_json::to_vec_pretty(&session).map_err(|err| err.to_string())?;
    fs::write(session_path(), data).map_err(|err| err.to_string())?;
    if HAS_EMBEDDED_RUNTIME {
        let mut state = load_portable_state().unwrap_or_default();
        state.version = 2;
        state.key = session.key.clone();
        state.session = Some(session);
        schedule_portable_state_update(&state)?;
    }
    Ok(())
}

fn load_device_id() -> String {
    if HAS_EMBEDDED_RUNTIME {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        std::env::var("COMPUTERNAME")
            .unwrap_or_default()
            .hash(&mut hasher);
        std::env::var("USERNAME")
            .unwrap_or_default()
            .hash(&mut hasher);
        return format!("windows_iced_{:016x}", hasher.finish());
    }
    if let Ok(id) = fs::read_to_string(device_path()) {
        let id = id.trim();
        if !id.is_empty() {
            return id.to_string();
        }
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    let id = format!("windows_iced_{nanos:x}");
    let _ = fs::create_dir_all(state_dir());
    let _ = fs::write(device_path(), &id);
    id
}
