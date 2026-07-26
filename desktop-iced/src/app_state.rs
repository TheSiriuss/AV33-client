#[derive(Debug, Clone)]
enum Message {
    BackendReady(Result<BackendInfo, String>),
    SessionLoaded(Option<SavedSession>),
    InviteChanged(String),
    PersistInvite(String),
    PasteShortcut,
    PasteInvite(Option<String>),
    FocusInvite,
    CopyInvite,
    Unlock,
    UnlockFinished(Result<JoinData, ApiError>),
    ProtocolPicked(String),
    ServerPicked(String),
    RefreshMetrics,
    Connect,
    Connected(Result<ClientStatus, ApiError>),
    ServerJoinFinished(String, Result<JoinData, ApiError>),
    Stop,
    Stopped(Result<ClientStatus, ApiError>),
    StatusLoaded(Result<ClientStatus, ApiError>),
    LogsLoaded(Result<ClientLogs, ApiError>),
    Diagnostics,
    DiagnosticsFinished(Result<ClientDiagnostics, ApiError>),
    SplitModePicked(SplitMode),
    OpenAppPicker,
    CloseAppPicker,
    AppSearchChanged(String),
    AppsLoaded(Result<Vec<DesktopApp>, String>),
    AppToggled(String),
    CopySelectedProfile,
    BackupSession,
    RefreshLogs,
    CopyLogs,
    ThemePicked(AppTheme),
    WindowFocused,
    WindowUnfocused,
    StatusTick,
    PingTick,
    PingFinished(String, Result<i64, String>),
    ToggleDrawer,
    CloseDrawer,
    MapPressed(Point),
    MapMoved(Point),
    MapReleased,
    MapScrolled {
        delta: mouse::ScrollDelta,
        cursor: Point,
        viewport: Size,
    },
    MapZoomTick,
    MapStressTick,
    MapHover(Option<String>),
    Noop,
}

#[derive(Debug, Clone, Copy)]
struct MapDrag {
    start: Point,
    pan_x: f32,
    pan_y: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct DesktopApp {
    name: String,
    path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SplitMode {
    All,
    Include,
    Exclude,
}

impl SplitMode {
    const ALL: [SplitMode; 3] = [SplitMode::All, SplitMode::Include, SplitMode::Exclude];

    fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Include => "include",
            Self::Exclude => "exclude",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::All => "All applications use the tunnel",
            Self::Include => "Only listed applications use the tunnel",
            Self::Exclude => "Listed applications bypass the tunnel",
        }
    }
}

impl fmt::Display for SplitMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::All => "All apps",
            Self::Include => "Only listed",
            Self::Exclude => "Exclude listed",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppTheme {
    System,
    Light,
    Dark,
}

impl AppTheme {
    const ALL: [AppTheme; 3] = [AppTheme::System, AppTheme::Light, AppTheme::Dark];

    fn theme(self) -> Theme {
        match self {
            Self::System | Self::Dark => Theme::Dark,
            Self::Light => Theme::Light,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

impl fmt::Display for AppTheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        })
    }
}

struct Av33 {
    backend_url: String,
    backend_state: String,
    backend_ready: bool,
    session_loaded: bool,
    backend_pid: Option<u32>,
    invite_key: String,
    device_id: String,
    servers: Vec<ServerItem>,
    selected_server_id: String,
    selected_protocol_id: Option<String>,
    joins: Vec<SavedJoin>,
    join: Option<JoinData>,
    status: ClientStatus,
    log_text: String,
    diagnostics: Option<ClientDiagnostics>,
    diagnostics_busy: bool,
    split_mode: SplitMode,
    split_processes: String,
    split_paths: String,
    app_picker_open: bool,
    apps_loading: bool,
    app_search: String,
    desktop_apps: Vec<DesktopApp>,
    busy: bool,
    cancel_connect: bool,
    server_join_busy: bool,
    server_join_pending: usize,
    theme_choice: AppTheme,
    theme: Theme,
    drawer_open: bool,
    window_active: bool,
    map_zoom: f32,
    map_zoom_target: f32,
    map_zoom_anchor: Point,
    map_zoom_viewport: Size,
    map_pan_x: f32,
    map_pan_y: f32,
    map_drag: Option<MapDrag>,
    map_hover: Option<String>,
    country_paths: Arc<Vec<CountryPath>>,
    nautical_glyphs: Arc<Vec<NauticalGlyph>>,
}

impl Av33 {
    fn new() -> Self {
        let servers = default_servers();
        let selected_server_id = servers
            .first()
            .map(|server| server.id.clone())
            .unwrap_or_default();
        let theme_choice = load_theme();
        Self {
            backend_url: LOCAL_API.to_string(),
            backend_state: "starting local backend".to_string(),
            backend_ready: false,
            session_loaded: false,
            backend_pid: None,
            invite_key: load_portable_key().unwrap_or_default(),
            device_id: load_device_id(),
            servers,
            selected_server_id,
            selected_protocol_id: None,
            joins: Vec::new(),
            join: None,
            status: ClientStatus::default(),
            log_text: String::new(),
            diagnostics: None,
            diagnostics_busy: false,
            split_mode: SplitMode::All,
            split_processes: String::new(),
            split_paths: String::new(),
            app_picker_open: false,
            apps_loading: false,
            app_search: String::new(),
            desktop_apps: Vec::new(),
            busy: false,
            cancel_connect: false,
            server_join_busy: false,
            server_join_pending: 0,
            theme: theme_choice.theme(),
            theme_choice,
            drawer_open: false,
            window_active: true,
            map_zoom: 1.0,
            map_zoom_target: 1.0,
            map_zoom_anchor: Point::ORIGIN,
            map_zoom_viewport: Size::ZERO,
            map_pan_x: 0.0,
            map_pan_y: 0.0,
            map_drag: None,
            map_hover: None,
            country_paths: Arc::new(extract_country_paths(INDEX_HTML)),
            nautical_glyphs: Arc::new(load_nautical_glyphs()),
        }
    }

    fn preview() -> Self {
        let mut state = Self::new();
        state.backend_ready = true;
        state.backend_state = "Local service ready".to_string();
        state.invite_key = "AV33-PREVIEW-NORTH-SEA0-ATLS-MODE".to_string();
        state.selected_server_id = "av33-helsinki".to_string();
        state.selected_protocol_id = Some("vless-reality".to_string());
        state.status = ClientStatus {
            running: true,
            protocol_id: Some("vless-reality".to_string()),
            probe: None,
        };
        state.drawer_open = false;
        state.theme_choice = AppTheme::Dark;
        state.theme = Theme::Dark;
        for (server, ping) in state.servers.iter_mut().zip([42, 29]) {
            server.up = Some(true);
            server.ping_ms = Some(ping);
        }
        state.join = Some(JoinData {
            device: PublicDevice {
                id: "preview".to_string(),
                access_token: String::new(),
            },
            invite: PublicInvite::default(),
            servers: state.servers.clone(),
            profiles: vec![
                json!({"id": "vless-reality", "name": "VLESS REALITY"}),
                json!({"id": "hysteria2", "name": "Hysteria2"}),
                json!({"id": "trojan-anytls-shadowtls", "name": "Trojan"}),
                json!({"id": "shadowsocks-2022", "name": "Shadowsocks 2022"}),
                json!({"id": "amneziawg2", "name": "AmneziaWG 2"}),
            ],
            client_server_id: "av33-helsinki".to_string(),
            client_server_host: "87.58.213.64".to_string(),
        });
        state.log_text = "North Sea route is ready.".to_string();
        if std::env::var_os("AV33_PREVIEW_ZOOMED").is_some() {
            state.map_zoom = 2.35;
            state.map_zoom_target = state.map_zoom;
            state.map_pan_x = -140.0;
            state.map_pan_y = 80.0;
            state.map_hover = Some("France".to_string());
        }
        state
    }

    fn selected_server(&self) -> Option<&ServerItem> {
        self.servers
            .iter()
            .find(|server| server.id == self.selected_server_id)
            .or_else(|| self.servers.first())
    }

    fn selected_server_mut(&mut self, id: &str) -> Option<&mut ServerItem> {
        self.servers.iter_mut().find(|server| server.id == id)
    }

    fn selected_profile(&self) -> Option<Value> {
        let profile_id = self.selected_protocol_id.as_deref()?;
        self.join.as_ref()?.profiles.iter().find_map(|profile| {
            if profile_id_of(profile) == profile_id {
                Some(profile.clone())
            } else {
                None
            }
        })
    }

    fn protocol_names(&self) -> Vec<String> {
        self.join
            .as_ref()
            .map(|join| {
                join.profiles
                    .iter()
                    .filter(|profile| {
                        profile
                            .get("enabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(true)
                    })
                    .map(profile_name_of)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn selected_protocol_name(&self) -> Option<String> {
        let id = self.selected_protocol_id.as_deref()?;
        self.join.as_ref()?.profiles.iter().find_map(|profile| {
            if profile_id_of(profile) == id {
                Some(profile_name_of(profile))
            } else {
                None
            }
        })
    }

    fn selected_protocol_from_name(&self, name: &str) -> Option<String> {
        self.join.as_ref()?.profiles.iter().find_map(|profile| {
            if profile_name_of(profile) == name {
                Some(profile_id_of(profile))
            } else {
                None
            }
        })
    }

    fn access_left(&self) -> String {
        let Some(invite) = self.join.as_ref().map(|join| &join.invite) else {
            return "No key".to_string();
        };
        if let Some(days) = invite.valid_days_after {
            return format!("{days}d");
        }
        if invite.expires_at.is_some() {
            return "Limited".to_string();
        }
        "Unlimited".to_string()
    }

    fn speed_limit(&self) -> String {
        let limit = self
            .join
            .as_ref()
            .and_then(|join| join.invite.speed_limit_mbps);
        match limit {
            Some(value) if value > 0 => format!("{value} Mbps"),
            Some(_) | None => "Unlimited".to_string(),
        }
    }

    fn connection_label(&self) -> String {
        if self.status.running {
            format!(
                "connected - {}",
                display_protocol_id(self.status.protocol_id.as_deref().unwrap_or(""))
            )
        } else if self.join.is_some() {
            "key unlocked".to_string()
        } else {
            "key required".to_string()
        }
    }

    fn stored_join_for_selected(&self) -> Option<&SavedJoin> {
        self.joins
            .iter()
            .find(|stored| stored.server_id == self.selected_server_id)
    }

    fn join_for_selected(&self) -> Option<JoinData> {
        self.stored_join_for_selected()
            .map(|stored| stored.join.clone())
    }

    fn store_join_for_server(&mut self, server_id: &str, join: &JoinData) {
        let mut copy = join.clone();
        copy.client_server_id = server_id.to_string();
        if let Some(server) = self.servers.iter().find(|server| server.id == server_id) {
            copy.client_server_host = server.host.clone();
        }
        let selected_protocol_id = self
            .selected_protocol_id
            .clone()
            .filter(|id| {
                copy.profiles
                    .iter()
                    .any(|profile| profile_id_of(profile) == *id)
            })
            .or_else(|| copy.profiles.iter().map(profile_id_of).next());
        if let Some(stored) = self
            .joins
            .iter_mut()
            .find(|stored| stored.server_id == server_id)
        {
            stored.join = copy;
            stored.selected_protocol_id = selected_protocol_id;
        } else {
            self.joins.push(SavedJoin {
                server_id: server_id.to_string(),
                join: copy,
                selected_protocol_id,
            });
        }
    }

    fn update_stored_protocol_for_selected(&mut self) {
        let server_id = self.selected_server_id.clone();
        let selected_protocol_id = self.selected_protocol_id.clone();
        if let Some(stored) = self
            .joins
            .iter_mut()
            .find(|stored| stored.server_id == server_id)
        {
            stored.selected_protocol_id = selected_protocol_id;
        }
    }

    fn clear_saved_access(&mut self) {
        self.invite_key.clear();
        self.join = None;
        self.joins.clear();
        self.selected_protocol_id = None;
        self.server_join_busy = false;
        self.server_join_pending = 0;
        let _ = fs::remove_file(session_path());
    }

    fn split_payload(&self) -> Value {
        json!({
            "mode": self.split_mode.as_str(),
            "process_names": split_lines(&self.split_processes),
            "process_paths": split_lines(&self.split_paths),
        })
    }

    fn save_current_session(&self) -> Result<(), String> {
        save_session(SavedSession {
            key: self.invite_key.trim().to_string(),
            join: None,
            joins: self.joins.clone(),
            selected_server_id: self.selected_server_id.clone(),
            selected_protocol_id: self.selected_protocol_id.clone(),
            split_mode: self.split_mode.as_str().to_string(),
            split_processes: split_lines(&self.split_processes),
            split_paths: split_lines(&self.split_paths),
        })
    }
}

fn split_lines(value: &str) -> Vec<String> {
    value
        .split(['\n', ',', ';'])
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect()
}

fn platform_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "freebsd") {
        "freebsd"
    } else if cfg!(target_os = "openbsd") {
        "openbsd"
    } else if cfg!(target_os = "netbsd") {
        "netbsd"
    } else {
        "unknown"
    }
}

fn split_supported_on_current_platform() -> bool {
    matches!(platform_name(), "windows" | "linux" | "darwin")
}

impl Drop for Av33 {
    fn drop(&mut self) {
        if let Some(pid) = self.backend_pid {
            let mut command = Command::new("taskkill");
            command
                .arg("/PID")
                .arg(pid.to_string())
                .arg("/F")
                .arg("/T")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            command.creation_flags(CREATE_NO_WINDOW);
            let _ = command.status();
        }
        cleanup_ephemeral_runtime();
    }
}

fn subscription(state: &Av33) -> Subscription<Message> {
    let window_events = event::listen_with(window_event);
    let paste_shortcut = event::listen_with(paste_shortcut_event);

    let ping_tick = if state.window_active {
        iced::time::every(Duration::from_secs(15)).map(|_| Message::PingTick)
    } else {
        Subscription::none()
    };
    let status_tick = if state.busy || state.status.running {
        iced::time::every(Duration::from_secs(2)).map(|_| Message::StatusTick)
    } else {
        Subscription::none()
    };
    let map_stress = if std::env::var_os("AV33_PREVIEW_ZOOM_STRESS").is_some() {
        iced::time::every(Duration::from_millis(16)).map(|_| Message::MapStressTick)
    } else {
        Subscription::none()
    };
    let map_zoom = if (state.map_zoom_target - state.map_zoom).abs() > 0.0005 {
        iced::time::every(Duration::from_millis(16)).map(|_| Message::MapZoomTick)
    } else {
        Subscription::none()
    };

    Subscription::batch(vec![
        window_events,
        paste_shortcut,
        ping_tick,
        status_tick,
        map_stress,
        map_zoom,
    ])
}

fn paste_shortcut_event(
    event: iced::Event,
    _status: event::Status,
    _id: window::Id,
) -> Option<Message> {
    match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            ..
        }) if is_paste_key(&key, physical_key, modifiers) => Some(Message::PasteShortcut),
        _ => None,
    }
}

fn is_paste_key(
    key: &keyboard::Key,
    physical_key: keyboard::key::Physical,
    modifiers: keyboard::Modifiers,
) -> bool {
    modifiers.command()
        && (physical_key == keyboard::key::Code::KeyV
            || matches!(key.as_ref(), keyboard::Key::Character(value) if value.eq_ignore_ascii_case("v") || value == "м" || value == "М"))
}

fn window_event(event: iced::Event, _status: event::Status, _id: window::Id) -> Option<Message> {
    match event {
        iced::Event::Window(window::Event::Focused) => Some(Message::WindowFocused),
        iced::Event::Window(window::Event::Unfocused) => Some(Message::WindowUnfocused),
        iced::Event::Window(window::Event::Closed) => Some(Message::WindowUnfocused),
        _ => None,
    }
}
