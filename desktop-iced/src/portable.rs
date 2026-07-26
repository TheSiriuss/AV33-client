fn portable_self_check() -> Result<String, String> {
    let backend =
        materialize_embedded_runtime()?.ok_or_else(|| "embedded backend is missing".to_string())?;
    let core = std::env::var_os("AV33_SING_BOX")
        .map(PathBuf::from)
        .ok_or_else(|| "embedded sing-box is missing".to_string())?;
    let core_output = Command::new(&core)
        .arg("version")
        .output()
        .map_err(|err| format!("run embedded sing-box: {err}"))?;
    if !core_output.status.success() {
        return Err("embedded sing-box version check failed".to_string());
    }
    let core_version = String::from_utf8_lossy(&core_output.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if !core_version.starts_with("sing-box version ") {
        return Err(format!("unexpected sing-box output: {core_version}"));
    }
    let xray = std::env::var_os("AV33_XRAY")
        .map(PathBuf::from)
        .ok_or_else(|| "embedded Xray is missing".to_string())?;
    let xray_output = Command::new(&xray)
        .arg("version")
        .output()
        .map_err(|err| format!("run embedded Xray: {err}"))?;
    let xray_version = String::from_utf8_lossy(&xray_output.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if !xray_output.status.success() || !xray_version.starts_with("Xray ") {
        return Err("embedded Xray version check failed".to_string());
    }
    let wintun = xray
        .parent()
        .map(|dir| dir.join("wintun.dll"))
        .ok_or_else(|| "embedded Xray runtime has no parent directory".to_string())?;
    let wintun_size = fs::metadata(&wintun)
        .map_err(|err| format!("embedded Wintun is missing: {err}"))?
        .len();
    if wintun_size < 100_000 {
        return Err(format!("embedded Wintun is invalid: {wintun_size} bytes"));
    }
    verify_windows_dll_loadable(&wintun)?;

    let listen = reserve_local_listen()?;
    let mut command = Command::new(&backend);
    command
        .args(["--listen", &listen, "--no-open"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    let mut child = command
        .spawn()
        .map_err(|err| format!("start embedded backend: {err}"))?;
    let started = Instant::now();
    let mut backend_ok = false;
    while started.elapsed() < Duration::from_secs(8) {
        if let Ok(mut stream) = TcpStream::connect(&listen) {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            let _ = stream.write_all(
                b"GET /api/client/status HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
            );
            let mut response = String::new();
            if stream.read_to_string(&mut response).is_ok() && response.starts_with("HTTP/1.1 200")
            {
                backend_ok = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    if !backend_ok {
        return Err("embedded backend did not pass its HTTP health check".to_string());
    }
    Ok(format!(
        "AV33 single-file portable runtime ok: backend HTTP 200; {core_version}; {xray_version}; Wintun {wintun_size} bytes"
    ))
}

#[cfg(windows)]
fn verify_windows_dll_loadable(path: &Path) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(file_name: *const u16) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let module = unsafe { LoadLibraryW(wide.as_ptr()) };
    if module.is_null() {
        return Err(format!(
            "embedded Wintun cannot be loaded: {}",
            std::io::Error::last_os_error()
        ));
    }
    unsafe {
        FreeLibrary(module);
    }
    Ok(())
}

#[cfg(not(windows))]
fn verify_windows_dll_loadable(_path: &Path) -> Result<(), String> {
    Ok(())
}

fn configure_portable_environment() {
    if HAS_EMBEDDED_RUNTIME {
        configure_single_file_environment();
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(root) = exe.parent() else {
        return;
    };
    let enabled = std::env::var("AV33_PORTABLE")
        .ok()
        .is_some_and(|value| value == "1")
        || root.join("portable.flag").is_file();
    if !enabled {
        return;
    }

    let data = root.join("data");
    if fs::create_dir_all(&data).is_err() {
        return;
    }
    std::env::set_var("AV33_PORTABLE_DIR", root);
    std::env::set_var("AV33_LOCAL_STATE", data.join("servers.json"));
    std::env::set_var("LOCALAPPDATA", &data);
}

fn configure_single_file_environment() {
    let base = std::env::temp_dir();
    std::env::set_var("AV33_HOST_TEMP", &base);
    let original_localappdata = std::env::var_os("LOCALAPPDATA");
    if let Some(state) = single_file_legacy_state_dir(original_localappdata.as_deref()) {
        std::env::set_var("AV33_LEGACY_STATE_DIR", state);
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let legacy = PathBuf::from(local).join("AV33").join("iced");
        let _ = fs::remove_dir_all(legacy);
    }
    let root = base.join(format!("av33-single-file-{}", std::process::id()));
    let temp = root.join("temp");
    let state = root.join("state");
    let logs = root.join("logs");
    let _ = fs::create_dir_all(&temp);
    let _ = fs::create_dir_all(&state);
    let _ = fs::create_dir_all(&logs);
    std::env::set_var("AV33_EPHEMERAL_ROOT", &root);
    std::env::set_var("LOCALAPPDATA", &root);
    std::env::set_var("APPDATA", &root);
    std::env::set_var("TEMP", &temp);
    std::env::set_var("TMP", &temp);
    std::env::set_var("AV33_LOCAL_STATE", state.join("servers.json"));
    std::env::set_var("AV33_LOG_DIR", &logs);
}

fn single_file_legacy_state_dir(
    original_localappdata: Option<&std::ffi::OsStr>,
) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let file_name = exe.file_name()?.to_string_lossy();
    if let Some(parent) = exe.parent() {
        let adjacent = parent.join(format!(".{file_name}.state"));
        if adjacent.is_dir() {
            return Some(adjacent);
        }
    }
    let base = original_localappdata
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let fallback = base
        .join("AV33")
        .join("portable")
        .join(stable_current_exe_id());
    fallback.is_dir().then_some(fallback)
}

fn stable_current_exe_id() -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    if let Ok(exe) = std::env::current_exe() {
        exe.display().to_string().hash(&mut hasher);
    }
    std::env::var("COMPUTERNAME")
        .unwrap_or_default()
        .hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn cleanup_ephemeral_runtime() {
    if !HAS_EMBEDDED_RUNTIME {
        return;
    }
    if let Some(root) = std::env::var_os("AV33_EPHEMERAL_ROOT") {
        let _ = fs::remove_dir_all(root);
    }
}

fn install_crash_hook() {
    panic::set_hook(Box::new(|info| {
        let _ = fs::create_dir_all(state_dir());
        let path = state_dir().join("crash.log");
        if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "AV33 desktop panic");
            let _ = writeln!(file, "time: {:?}", std::time::SystemTime::now());
            let _ = writeln!(file, "panic: {info}");
            let _ = writeln!(file, "backtrace:\n{}", Backtrace::force_capture());
            let _ = writeln!(file, "----");
        }
    }));
}

#[cfg(windows)]
fn ensure_windows_elevated() {
    if std::env::var("AV33_SKIP_ELEVATE").ok().as_deref() == Some("1") || is_elevated_windows() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let script = format!(
        "Start-Process -FilePath '{}' -Verb RunAs",
        exe.display().to_string().replace('\'', "''")
    );
    let mut command = Command::new("powershell.exe");
    command
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.creation_flags(CREATE_NO_WINDOW);
    let _ = command.status();
    std::process::exit(0);
}

#[cfg(windows)]
fn is_elevated_windows() -> bool {
    let mut command = Command::new("net.exe");
    command
        .arg("session")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.creation_flags(CREATE_NO_WINDOW);
    command
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(not(windows))]
fn ensure_windows_elevated() {}

#[cfg(windows)]
fn shutdown_stale_av33_runtime() {
    let current_pid = std::process::id();
    let script = format!(
        r#"
$current = {current_pid}
$targets = Get-CimInstance Win32_Process | Where-Object {{
  ($_.Name -ieq 'av33-app.exe') -or
  (($_.Name -ieq 'av33-desktop-windows-amd64.exe' -or $_.Name -ieq 'av33-iced.exe') -and $_.ProcessId -ne $current) -or
  ($_.Name -ieq 'sing-box.exe' -and $_.CommandLine -like '*av33-client-*')
}}
foreach ($p in $targets) {{
  try {{ Stop-Process -Id $p.ProcessId -Force -ErrorAction Stop }} catch {{ }}
}}
"#
    );
    let mut command = Command::new("powershell.exe");
    command
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.creation_flags(CREATE_NO_WINDOW);
    let _ = command.status();
}

#[cfg(not(windows))]
fn shutdown_stale_av33_runtime() {}

fn cleanup_stale_dist_artifacts() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let stale = name.starts_with("av33-desktop-windows-amd64.running-")
            || name == "av33-app.exe~"
            || name == "replace-desktop-exe.ps1";
        if stale {
            let _ = fs::remove_file(path);
        }
    }
}

fn load_portable_key() -> Option<String> {
    if !HAS_EMBEDDED_RUNTIME {
        return None;
    }
    load_portable_state()
        .and_then(|state| {
            state
                .session
                .map(|session| session.key)
                .filter(|key| !key.trim().is_empty())
                .or_else(|| (!state.key.trim().is_empty()).then_some(state.key))
        })
        .or_else(load_legacy_portable_key_sidecar)
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|path| read_footer_payload(&path, PORTABLE_KEY_MAGIC, 256))
                .and_then(|payload| String::from_utf8(payload).ok())
                .map(|key| key.trim().to_string())
                .filter(|key| !key.is_empty())
        })
}

fn portable_state_update_path() -> Option<PathBuf> {
    let base = std::env::var_os("AV33_HOST_TEMP")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    Some(base.join(format!(
        "av33-portable-state-{}.tmp",
        stable_current_exe_id()
    )))
}

fn legacy_portable_key_sidecar_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let (Some(parent), Some(file_name)) = (exe.parent(), exe.file_name()) {
            paths.push(parent.join(format!(".{}.key", file_name.to_string_lossy())));
        }
    }
    paths.push(state_dir().join("portable-key.txt"));
    paths
}

fn load_legacy_portable_key_sidecar() -> Option<String> {
    legacy_portable_key_sidecar_paths()
        .into_iter()
        .find_map(|path| fs::read_to_string(path).ok())
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty())
}

fn read_footer_payload(path: &Path, magic: &[u8], max_size: usize) -> Option<Vec<u8>> {
    let mut file = fs::File::open(path).ok()?;
    let file_len = file.metadata().ok()?.len();
    let footer_len = magic.len() as u64 + 4;
    if file_len < footer_len {
        return None;
    }
    file.seek(SeekFrom::End(-(magic.len() as i64))).ok()?;
    let mut found_magic = vec![0_u8; magic.len()];
    file.read_exact(&mut found_magic).ok()?;
    if found_magic != magic {
        return None;
    }
    file.seek(SeekFrom::Start(file_len - footer_len)).ok()?;
    let mut length = [0_u8; 4];
    file.read_exact(&mut length).ok()?;
    let length = u32::from_le_bytes(length) as usize;
    if length == 0 || length > max_size || length as u64 > file_len - footer_len {
        return None;
    }
    file.seek(SeekFrom::Start(file_len - footer_len - length as u64))
        .ok()?;
    let mut payload = vec![0_u8; length];
    file.read_exact(&mut payload).ok()?;
    Some(payload)
}

fn footer_base_len(
    file: &mut fs::File,
    current_len: u64,
    magic: &[u8],
    max_size: usize,
) -> Option<u64> {
    let footer_len = magic.len() as u64 + 4;
    if current_len < footer_len {
        return None;
    }
    file.seek(SeekFrom::Start(current_len - magic.len() as u64))
        .ok()?;
    let mut found_magic = vec![0_u8; magic.len()];
    file.read_exact(&mut found_magic).ok()?;
    if found_magic != magic {
        return None;
    }
    file.seek(SeekFrom::Start(current_len - footer_len)).ok()?;
    let mut length = [0_u8; 4];
    file.read_exact(&mut length).ok()?;
    let length = u32::from_le_bytes(length) as usize;
    if length > max_size || length as u64 > current_len - footer_len {
        return None;
    }
    Some(current_len - footer_len - length as u64)
}

fn portable_executable_base_len(file: &mut fs::File) -> Result<u64, String> {
    let mut length = file
        .metadata()
        .map_err(|err| format!("read portable EXE size: {err}"))?
        .len();
    if let Some(base) = footer_base_len(file, length, PORTABLE_STATE_MAGIC, MAX_PORTABLE_STATE_SIZE)
    {
        length = base;
    }
    if let Some(base) = footer_base_len(file, length, PORTABLE_KEY_MAGIC, 256) {
        length = base;
    }
    Ok(length)
}

fn load_portable_state() -> Option<PortableState> {
    if !HAS_EMBEDDED_RUNTIME {
        return None;
    }
    let pending = portable_state_update_path()
        .and_then(|path| read_footer_payload(&path, PORTABLE_STATE_MAGIC, MAX_PORTABLE_STATE_SIZE));
    let current = || {
        std::env::current_exe().ok().and_then(|path| {
            read_footer_payload(&path, PORTABLE_STATE_MAGIC, MAX_PORTABLE_STATE_SIZE)
        })
    };
    pending
        .or_else(current)
        .and_then(|payload| serde_json::from_slice(&payload).ok())
}

fn is_complete_invite_key(value: &str) -> bool {
    let mut parts = value.trim().split('-');
    parts.next() == Some("AV33")
        && (0..6).all(|_| {
            parts.next().is_some_and(|part| {
                part.len() == 4
                    && part
                        .chars()
                        .all(|character| character.is_ascii_alphanumeric())
            })
        })
        && parts.next().is_none()
}

fn embedded_key_from_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.len() < PORTABLE_KEY_MAGIC.len() + 4 || !bytes.ends_with(PORTABLE_KEY_MAGIC) {
        return None;
    }
    let length_offset = bytes.len() - PORTABLE_KEY_MAGIC.len() - 4;
    let length =
        u32::from_le_bytes(bytes[length_offset..length_offset + 4].try_into().ok()?) as usize;
    if length == 0 || length > 256 || length > length_offset {
        return None;
    }
    let key = std::str::from_utf8(&bytes[length_offset - length..length_offset])
        .ok()?
        .trim()
        .to_string();
    (!key.is_empty()).then_some(key)
}

fn embedded_portable_state_from_bytes(bytes: &[u8]) -> Option<PortableState> {
    if bytes.len() < PORTABLE_STATE_MAGIC.len() + 4 || !bytes.ends_with(PORTABLE_STATE_MAGIC) {
        return None;
    }
    let length_offset = bytes.len() - PORTABLE_STATE_MAGIC.len() - 4;
    let length =
        u32::from_le_bytes(bytes[length_offset..length_offset + 4].try_into().ok()?) as usize;
    if length == 0 || length > MAX_PORTABLE_STATE_SIZE || length > length_offset {
        return None;
    }
    serde_json::from_slice(&bytes[length_offset - length..length_offset]).ok()
}

fn strip_embedded_footer(bytes: &mut Vec<u8>, magic: &[u8], max_size: usize) -> Result<(), String> {
    if !bytes.ends_with(magic) || bytes.len() < magic.len() + 4 {
        return Ok(());
    }
    let length_offset = bytes.len() - magic.len() - 4;
    let length = u32::from_le_bytes(
        bytes[length_offset..length_offset + 4]
            .try_into()
            .map_err(|_| "invalid portable footer".to_string())?,
    ) as usize;
    if length > max_size || length > length_offset {
        return Err("invalid portable footer length".to_string());
    }
    bytes.truncate(length_offset - length);
    Ok(())
}

fn replace_embedded_portable_state(
    bytes: &mut Vec<u8>,
    state: &PortableState,
) -> Result<(), String> {
    strip_embedded_footer(bytes, PORTABLE_STATE_MAGIC, MAX_PORTABLE_STATE_SIZE)?;
    strip_embedded_footer(bytes, PORTABLE_KEY_MAGIC, 256)?;
    if state.is_empty() {
        return Ok(());
    }
    let payload =
        serde_json::to_vec(state).map_err(|err| format!("encode portable state: {err}"))?;
    if payload.len() > MAX_PORTABLE_STATE_SIZE {
        return Err("portable state is too large".to_string());
    }
    bytes.extend_from_slice(&payload);
    bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    bytes.extend_from_slice(PORTABLE_STATE_MAGIC);
    Ok(())
}

fn replace_embedded_key(bytes: &mut Vec<u8>, key: &str) -> Result<(), String> {
    if bytes.ends_with(PORTABLE_KEY_MAGIC) && bytes.len() >= PORTABLE_KEY_MAGIC.len() + 4 {
        let length_offset = bytes.len() - PORTABLE_KEY_MAGIC.len() - 4;
        let length = u32::from_le_bytes(
            bytes[length_offset..length_offset + 4]
                .try_into()
                .map_err(|_| "invalid portable key footer".to_string())?,
        ) as usize;
        if length <= 256 && length <= length_offset {
            bytes.truncate(length_offset - length);
        }
    }

    let key = key.trim();
    if key.is_empty() {
        return Ok(());
    }
    if key.len() > 256 {
        return Err("invite key is too long to store in portable EXE".to_string());
    }
    bytes.extend_from_slice(key.as_bytes());
    bytes.extend_from_slice(&(key.len() as u32).to_le_bytes());
    bytes.extend_from_slice(PORTABLE_KEY_MAGIC);
    Ok(())
}

#[cfg(windows)]
fn schedule_portable_state_update(state: &PortableState) -> Result<(), String> {
    if !HAS_EMBEDDED_RUNTIME {
        return Ok(());
    }
    let target = std::env::current_exe().map_err(|err| err.to_string())?;
    let update = portable_state_update_path()
        .ok_or_else(|| "portable state path is unavailable".to_string())?;
    if !update.is_file() {
        fs::copy(&target, &update).map_err(|err| format!("stage portable EXE: {err}"))?;
    }

    let payload =
        serde_json::to_vec(state).map_err(|err| format!("encode portable state: {err}"))?;
    if payload.len() > MAX_PORTABLE_STATE_SIZE {
        return Err("portable state is too large".to_string());
    }
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&update)
        .map_err(|err| format!("open staged portable EXE: {err}"))?;
    let base_len = portable_executable_base_len(&mut file)?;
    file.set_len(base_len)
        .map_err(|err| format!("truncate staged portable EXE: {err}"))?;
    file.seek(SeekFrom::End(0))
        .map_err(|err| format!("seek staged portable EXE: {err}"))?;
    if !state.is_empty() {
        file.write_all(&payload)
            .and_then(|_| file.write_all(&(payload.len() as u32).to_le_bytes()))
            .and_then(|_| file.write_all(PORTABLE_STATE_MAGIC))
            .map_err(|err| format!("write portable state footer: {err}"))?;
    }
    file.sync_all()
        .map_err(|err| format!("sync portable state footer: {err}"))?;

    if PORTABLE_STATE_WRITER_STARTED.swap(true, Ordering::AcqRel) {
        return Ok(());
    }

    let target_ps = target.display().to_string().replace('\'', "''");
    let update_ps = update.display().to_string().replace('\'', "''");
    let process_id = std::process::id();
    let target_dir_ps = target
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .display()
        .to_string()
        .replace('\'', "''");
    let file_name_ps = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("AV33.exe")
        .replace('\'', "''");
    let legacy_state_ps = target
        .with_file_name(format!(".{}.state", file_name_ps))
        .display()
        .to_string()
        .replace('\'', "''");
    let legacy_key_ps = target
        .with_file_name(format!(".{}.key", file_name_ps))
        .display()
        .to_string()
        .replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference='SilentlyContinue'; while (Get-Process -Id {process_id} -ErrorAction SilentlyContinue) {{ Start-Sleep -Milliseconds 300 }}; for ($i=0; $i -lt 120; $i++) {{ try {{ Move-Item -LiteralPath '{update_ps}' -Destination '{target_ps}' -Force -ErrorAction Stop; break }} catch {{ Start-Sleep -Milliseconds 250 }} }}; if (-not (Test-Path -LiteralPath '{update_ps}')) {{ Remove-Item -LiteralPath '{legacy_state_ps}' -Recurse -Force; Remove-Item -LiteralPath '{legacy_key_ps}' -Force; Get-ChildItem -LiteralPath '{target_dir_ps}' -Filter '.{file_name_ps}.key-update-*.tmp' -Force | Remove-Item -Force }}"
    );
    let mut command = Command::new("powershell.exe");
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.creation_flags(CREATE_NO_WINDOW);
    if let Err(err) = command.spawn() {
        PORTABLE_STATE_WRITER_STARTED.store(false, Ordering::Release);
        return Err(format!("start portable state writer: {err}"));
    }
    Ok(())
}

#[cfg(not(windows))]
fn schedule_portable_state_update(_state: &PortableState) -> Result<(), String> {
    Ok(())
}

fn schedule_portable_key_update(key: &str) -> Result<(), String> {
    if !HAS_EMBEDDED_RUNTIME {
        return Ok(());
    }
    let key = key.trim().to_string();
    let mut state = load_portable_state().unwrap_or_default();
    state.version = 2;
    state.key = key.clone();
    if key.is_empty() {
        state.session = None;
    } else if let Some(session) = state.session.as_mut() {
        session.key = key;
    }
    schedule_portable_state_update(&state)
}
