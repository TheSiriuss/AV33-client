#![cfg_attr(windows, windows_subsystem = "windows")]

use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::graphics::{color as graphics_color, mesh as graphics_mesh};
use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::Renderer as _;
use iced::advanced::{layout, renderer, Clipboard, Layout, Shell, Widget};
use iced::alignment;
use iced::event;
use iced::keyboard;
use iced::mouse;
use iced::widget::{
    button, canvas, checkbox, column, container, pick_list, row, scrollable, shader, stack, text,
    text_input,
};
use iced::window;
use iced::{
    Alignment, Background, Border, Color, Element, Length, Pixels, Point, Rectangle, Renderer,
    Size, Subscription, Task, Theme, Vector,
};
use iced_core::text::{LineHeight, Shaping};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::backtrace::Backtrace;
use std::fmt;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::panic;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tiny_skia::{Path as TinyPath, PathBuilder as TinyPathBuilder, PathSegment};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

const LOCAL_API: &str = "http://127.0.0.1:4937";
const INDEX_HTML: &str = include_str!("../../internal/appserver/static/index.html");
const EMBEDDED_BACKEND: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/av33-embedded-backend.exe"));
const EMBEDDED_CORE: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/av33-embedded-sing-box.exe"));
const EMBEDDED_XRAY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/av33-embedded-xray.exe"));
const EMBEDDED_WINTUN: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/av33-embedded-wintun.dll"));
const HAS_EMBEDDED_RUNTIME: bool = option_env!("AV33_EMBEDDED_RUNTIME").is_some();
const MAP_WIDTH: f32 = 1000.0;
const MAP_VISIBLE_HEIGHT: f32 = 430.0;
const MAP_PROJECTED_HEIGHT: f32 = 500.0;
const LONGSHIP_SVG: &str = include_str!("../assets/nautical/longship.svg");
const SEA_SERPENT_SVG: &str = include_str!("../assets/nautical/sea-serpent.svg");
const KRAKEN_SVG: &str = include_str!("../assets/nautical/kraken.svg");
const WHALE_SVG: &str = include_str!("../assets/nautical/whale.svg");
const COMPASS_ROSE_SVG: &str = include_str!("../assets/nautical/compass-rose.svg");
const ORNATE_CORNER_SVG: &str = include_str!("../assets/nautical/ornate-corner.svg");
const WAVE_CLUSTER_SVG: &str = include_str!("../assets/nautical/wave-cluster.svg");
const KNARR_SVG: &str = include_str!("../assets/nautical/knarr.svg");
const DRAKKAR_SVG: &str = include_str!("../assets/nautical/drakkar.svg");
const MERCHANT_COG_SVG: &str = include_str!("../assets/nautical/merchant-cog.svg");
const NAUTICAL_SVGS: [&str; 10] = [
    LONGSHIP_SVG,
    SEA_SERPENT_SVG,
    KRAKEN_SVG,
    WHALE_SVG,
    COMPASS_ROSE_SVG,
    ORNATE_CORNER_SVG,
    WAVE_CLUSTER_SVG,
    KNARR_SVG,
    DRAKKAR_SVG,
    MERCHANT_COG_SVG,
];
const NAUTICAL_SIZES: [(f32, f32); 10] = [
    (330.0, 320.0),
    (336.0, 286.0),
    (361.0, 306.0),
    (334.0, 282.0),
    (293.0, 302.0),
    (279.0, 288.0),
    (160.0, 54.0),
    (320.0, 220.0),
    (360.0, 240.0),
    (340.0, 240.0),
];
const INVITE_INPUT_ID: &str = "invite-key-input";
const PORTABLE_KEY_MAGIC: &[u8; 16] = b"AV33KEYSTOREv1!!";
const PORTABLE_STATE_MAGIC: &[u8; 16] = b"AV33STATEv2!!!!!";
const MAX_PORTABLE_STATE_SIZE: usize = 4 * 1024 * 1024;
static PORTABLE_STATE_WRITER_STARTED: AtomicBool = AtomicBool::new(false);
const DRAWER_HIT_WIDTH: f32 = 350.0;

fn main() -> iced::Result {
    let portable_check = std::env::args().any(|arg| arg == "--portable-check");
    if portable_check {
        configure_portable_environment();
        match portable_self_check() {
            Ok(message) => println!("{message}"),
            Err(err) => {
                eprintln!("AV33 portable check failed: {err}");
                std::process::exit(1);
            }
        }
        cleanup_ephemeral_runtime();
        return Ok(());
    }
    if std::env::args().any(|arg| arg == "--ui-preview") {
        let preview = iced::application("AV33 UI Preview", update, view)
            .theme(|state: &Av33| state.theme.clone())
            .subscription(subscription)
            .window_size((1160.0, 760.0));
        let preview = if std::env::var_os("AV33_PREVIEW_OFFSCREEN").is_some() {
            preview.position(window::Position::Specific(Point::new(-3000.0, -3000.0)))
        } else {
            preview
        };
        return preview.run_with(|| (Av33::preview(), Task::none()));
    }
    ensure_windows_elevated();
    configure_portable_environment();
    install_crash_hook();
    shutdown_stale_av33_runtime();
    cleanup_stale_dist_artifacts();
    iced::application("AV33", update, view)
        .theme(|state: &Av33| state.theme.clone())
        .subscription(subscription)
        .window_size((1160.0, 760.0))
        .run_with(|| {
            let state = Av33::new();
            let task = Task::batch(vec![
                Task::perform(start_backend(), Message::BackendReady),
                Task::perform(load_session(), Message::SessionLoaded),
                Task::perform(
                    async {
                        tokio::time::sleep(Duration::from_millis(180)).await;
                    },
                    |_| Message::FocusInvite,
                ),
            ]);
            (state, task)
        })
}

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

fn update(state: &mut Av33, message: Message) -> Task<Message> {
    match message {
        Message::BackendReady(result) => {
            match result {
                Ok(info) => {
                    state.backend_state = info.message;
                    state.backend_pid = info.pid;
                    state.backend_url = info.url;
                    state.backend_ready = true;
                }
                Err(err) => {
                    state.backend_state = err;
                    state.backend_ready = false;
                }
            }
            if state.session_loaded && state.join.is_none() && !state.invite_key.trim().is_empty() {
                return update(state, Message::Unlock);
            }
            Task::batch(vec![
                Task::perform(api_status(state.backend_url.clone()), Message::StatusLoaded),
                ping_task(state),
            ])
        }
        Message::SessionLoaded(saved) => {
            state.session_loaded = true;
            if let Some(saved) = saved {
                if state.invite_key.trim().is_empty() {
                    state.invite_key = saved.key.clone();
                }
                if !saved.selected_server_id.is_empty() {
                    state.selected_server_id =
                        normalize_server_id(&resolve_saved_server_id(&saved.selected_server_id));
                }
                state.joins = saved
                    .joins
                    .into_iter()
                    .map(|mut stored| {
                        stored.server_id =
                            normalize_server_id(&resolve_saved_server_id(&stored.server_id));
                        stored.join.client_server_id =
                            normalize_server_id(&stored.join.client_server_id);
                        stored.selected_protocol_id =
                            resolve_saved_protocol_id(&stored.join, stored.selected_protocol_id);
                        stored
                    })
                    .collect();
                if state.joins.is_empty() {
                    if let Some(mut join) = saved.join {
                        let server_id = normalize_server_id(&resolve_saved_server_id(
                            &saved.selected_server_id,
                        ));
                        join.client_server_id = server_id.clone();
                        let selected_protocol_id =
                            resolve_saved_protocol_id(&join, saved.selected_protocol_id.clone());
                        state.joins.push(SavedJoin {
                            server_id,
                            join,
                            selected_protocol_id,
                        });
                    }
                }
                state.selected_protocol_id = saved.selected_protocol_id;
                state.split_mode = match saved.split_mode.as_str() {
                    "include" => SplitMode::Include,
                    "exclude" => SplitMode::Exclude,
                    _ => SplitMode::All,
                };
                state.split_processes = saved.split_processes.join("\n");
                state.split_paths = saved.split_paths.join("\n");
                state.join = state.join_for_selected();
                if let Some(join) = state.join.clone() {
                    state.selected_protocol_id =
                        resolve_saved_protocol_id(&join, state.selected_protocol_id.take());
                }
                if state.selected_protocol_id.is_none() {
                    state.selected_protocol_id = state
                        .stored_join_for_selected()
                        .and_then(|stored| stored.selected_protocol_id.clone())
                        .or_else(|| {
                            state
                                .join
                                .as_ref()
                                .and_then(|join| join.profiles.iter().map(profile_id_of).next())
                        });
                }
                merge_servers(state);
                if state.join.is_some() {
                    state.log_text = "Saved key restored. Profiles loaded.".to_string();
                    return ping_task(state);
                }
                if state.backend_ready && !state.invite_key.trim().is_empty() {
                    return update(state, Message::Unlock);
                }
            }
            Task::none()
        }
        Message::InviteChanged(value) => {
            if state.invite_key != value {
                state.join = None;
                state.joins.clear();
                state.selected_protocol_id = None;
                state.server_join_busy = false;
                state.server_join_pending = 0;
                let _ = fs::remove_file(session_path());
            }
            state.invite_key = value;
            if is_complete_invite_key(&state.invite_key) {
                let key = state.invite_key.trim().to_string();
                Task::perform(
                    async move {
                        tokio::time::sleep(Duration::from_millis(350)).await;
                        key
                    },
                    Message::PersistInvite,
                )
            } else {
                Task::none()
            }
        }
        Message::PersistInvite(key) => {
            if state.invite_key.trim() != key {
                return Task::none();
            }
            Task::perform(
                async move {
                    let _ = tokio::task::spawn_blocking(move || schedule_portable_key_update(&key))
                        .await;
                },
                |_| Message::Noop,
            )
        }
        Message::PasteShortcut => {
            if state.join.is_none() {
                iced::clipboard::read().map(Message::PasteInvite)
            } else {
                Task::none()
            }
        }
        Message::PasteInvite(value) => {
            if let Some(value) = value {
                state.invite_key = value
                    .chars()
                    .filter(|character| !character.is_control())
                    .collect::<String>()
                    .trim()
                    .to_string();
            }
            let mut tasks = vec![
                text_input::focus(INVITE_INPUT_ID),
                text_input::move_cursor_to_end(INVITE_INPUT_ID),
            ];
            if is_complete_invite_key(&state.invite_key) {
                let key = state.invite_key.trim().to_string();
                tasks.push(Task::perform(async move { key }, Message::PersistInvite));
            }
            Task::batch(tasks)
        }
        Message::FocusInvite => {
            if state.join.is_none() {
                text_input::focus(INVITE_INPUT_ID)
            } else {
                Task::none()
            }
        }
        Message::CopyInvite => iced::clipboard::write(state.invite_key.trim().to_string()),
        Message::Unlock => {
            let Some(server) = state.selected_server().cloned() else {
                state.log_text = "No server selected.".to_string();
                return Task::none();
            };
            if state.invite_key.trim().is_empty() {
                state.log_text = "Paste an invite key first.".to_string();
                return Task::none();
            }
            if let Err(err) = schedule_portable_key_update(state.invite_key.trim()) {
                state.log_text = format!("Could not store key inside portable EXE: {err}");
            }
            state.busy = true;
            state.log_text = format!("Checking key on {}...", server.name);
            Task::perform(
                api_join(
                    state.backend_url.clone(),
                    server,
                    state.invite_key.trim().to_string(),
                    state.device_id.clone(),
                ),
                Message::UnlockFinished,
            )
        }
        Message::UnlockFinished(result) => {
            state.busy = false;
            match result {
                Ok(mut join) => {
                    state.diagnostics = None;
                    join.client_server_id = state.selected_server_id.clone();
                    if let Some(server) = state.selected_server() {
                        join.client_server_host = server.host.clone();
                    }
                    let remembered = state.selected_protocol_id.clone().or_else(|| {
                        state
                            .stored_join_for_selected()
                            .and_then(|stored| stored.selected_protocol_id.clone())
                    });
                    let remembered_enabled = remembered.as_ref().is_some_and(|id| {
                        join.profiles.iter().any(|profile| {
                            profile_id_of(profile) == *id
                                && profile
                                    .get("enabled")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(true)
                        })
                    });
                    state.selected_protocol_id = if remembered_enabled {
                        remembered
                    } else {
                        join.profiles
                            .iter()
                            .find(|profile| {
                                profile
                                    .get("enabled")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(true)
                            })
                            .map(profile_id_of)
                    };
                    state.join = Some(join.clone());
                    let selected_server_id = state.selected_server_id.clone();
                    state.store_join_for_server(&selected_server_id, &join);
                    merge_servers(state);
                    let _ = save_session(SavedSession {
                        key: state.invite_key.trim().to_string(),
                        join: None,
                        joins: state.joins.clone(),
                        selected_server_id: state.selected_server_id.clone(),
                        selected_protocol_id: state.selected_protocol_id.clone(),
                        split_mode: state.split_mode.as_str().to_string(),
                        split_processes: split_lines(&state.split_processes),
                        split_paths: split_lines(&state.split_paths),
                    });
                    state.log_text = "Key accepted. Profiles loaded.".to_string();
                    let mut tasks = vec![ping_task(state)];
                    state.server_join_pending = 0;
                    for server in state
                        .servers
                        .iter()
                        .filter(|server| server.id != selected_server_id)
                        .cloned()
                    {
                        state.server_join_pending += 1;
                        tasks.push(join_task_for_server(state, server));
                    }
                    state.server_join_busy = state.server_join_pending > 0;
                    Task::batch(tasks)
                }
                Err(err) => {
                    state.log_text = err.to_string();
                    if err.message.contains("HTTP 403") {
                        let _ = schedule_portable_key_update("");
                        state.clear_saved_access();
                        state.log_text =
                            "Invite rejected by server. Saved key was cleared.".to_string();
                        return text_input::focus(INVITE_INPUT_ID);
                    }
                    Task::none()
                }
            }
        }
        Message::ProtocolPicked(name) => {
            state.selected_protocol_id = state.selected_protocol_from_name(&name);
            state.update_stored_protocol_for_selected();
            if state.join.is_some() {
                let _ = save_session(SavedSession {
                    key: state.invite_key.trim().to_string(),
                    join: None,
                    joins: state.joins.clone(),
                    selected_server_id: state.selected_server_id.clone(),
                    selected_protocol_id: state.selected_protocol_id.clone(),
                    split_mode: state.split_mode.as_str().to_string(),
                    split_processes: split_lines(&state.split_processes),
                    split_paths: split_lines(&state.split_paths),
                });
            }
            Task::none()
        }
        Message::ServerPicked(id) => {
            if state.selected_server_id != id {
                if state.status.running {
                    state.log_text = "Disconnect before switching server.".to_string();
                    return Task::none();
                }
                state.selected_server_id = id;
                state.diagnostics = None;
                state.status = ClientStatus::default();
                let selected_join = state.join_for_selected();
                if let Some(join) = selected_join {
                    state.join = Some(join.clone());
                    state.selected_protocol_id = state
                        .stored_join_for_selected()
                        .and_then(|stored| stored.selected_protocol_id.clone())
                        .or_else(|| join.profiles.iter().map(profile_id_of).next());
                    state.server_join_busy = false;
                    state.server_join_pending = 0;
                } else if !state.invite_key.trim().is_empty() {
                    let Some(server) = state.selected_server().cloned() else {
                        return Task::none();
                    };
                    state.server_join_pending = 1;
                    state.server_join_busy = true;
                    state.log_text = format!("Loading {} profiles...", server.name);
                    let _ = save_session(SavedSession {
                        key: state.invite_key.trim().to_string(),
                        join: None,
                        joins: state.joins.clone(),
                        selected_server_id: state.selected_server_id.clone(),
                        selected_protocol_id: state.selected_protocol_id.clone(),
                        split_mode: state.split_mode.as_str().to_string(),
                        split_processes: split_lines(&state.split_processes),
                        split_paths: split_lines(&state.split_paths),
                    });
                    return join_task_for_server(state, server);
                }
                let _ = save_session(SavedSession {
                    key: state.invite_key.trim().to_string(),
                    join: None,
                    joins: state.joins.clone(),
                    selected_server_id: state.selected_server_id.clone(),
                    selected_protocol_id: state.selected_protocol_id.clone(),
                    split_mode: state.split_mode.as_str().to_string(),
                    split_processes: split_lines(&state.split_processes),
                    split_paths: split_lines(&state.split_paths),
                });
                return ping_task(state);
            }
            Task::none()
        }
        Message::RefreshMetrics => ping_task(state),
        Message::Connect => {
            if state.status.running {
                return Task::none();
            }
            let Some(profile) = state.selected_profile() else {
                state.log_text = "Unlock a key and select a protocol first.".to_string();
                return Task::none();
            };
            if profile_uses_legacy_vless_port(&profile) {
                state.log_text = "Refreshing VLESS profile before connecting...".to_string();
                return update(state, Message::Unlock);
            }
            let agent_url = state
                .selected_server()
                .map(|server| server.agent_url.clone())
                .unwrap_or_default();
            let device_id = state
                .join
                .as_ref()
                .map(|join| join.device.id.clone())
                .unwrap_or_default();
            let access_token = state
                .join
                .as_ref()
                .map(|join| join.device.access_token.clone())
                .unwrap_or_default();
            state.busy = true;
            state.cancel_connect = false;
            state.log_text = format!("Starting VPN: {}...", profile_name_of(&profile));
            let bypass_hosts = state
                .servers
                .iter()
                .map(|server| server.host.clone())
                .collect();
            Task::perform(
                api_connect(
                    state.backend_url.clone(),
                    agent_url,
                    profile,
                    device_id,
                    access_token,
                    state.split_payload(),
                    bypass_hosts,
                ),
                Message::Connected,
            )
        }
        Message::Connected(result) => {
            if state.cancel_connect {
                state.busy = false;
                state.cancel_connect = false;
                state.log_text = "Connection attempt canceled.".to_string();
                return Task::perform(api_stop(state.backend_url.clone()), Message::Stopped);
            }
            state.busy = false;
            match result {
                Ok(status) => {
                    state.status = status;
                    state.log_text = if let Some(note) = state
                        .status
                        .probe
                        .as_ref()
                        .and_then(|probe| probe.effective_note.as_ref())
                        .filter(|note| !note.trim().is_empty())
                    {
                        note.clone()
                    } else if state.status.running {
                        "Connected. System VPN mode is active.".to_string()
                    } else {
                        "VPN process did not stay running.".to_string()
                    };
                }
                Err(err) => state.log_text = err.to_string(),
            }
            Task::batch(vec![
                Task::perform(api_status(state.backend_url.clone()), Message::StatusLoaded),
                Task::perform(api_logs(state.backend_url.clone()), Message::LogsLoaded),
                ping_task(state),
            ])
        }
        Message::ServerJoinFinished(server_id, result) => {
            state.server_join_pending = state.server_join_pending.saturating_sub(1);
            state.server_join_busy = state.server_join_pending > 0;
            match result {
                Ok(mut join) => {
                    join.client_server_id = server_id.clone();
                    if let Some(server) = state.servers.iter().find(|server| server.id == server_id)
                    {
                        join.client_server_host = server.host.clone();
                    }
                    state.store_join_for_server(&server_id, &join);
                    let _ = state.save_current_session();
                    if state.selected_server_id == server_id {
                        let remembered = state.selected_protocol_id.clone();
                        state.join = Some(join.clone());
                        state.selected_protocol_id = remembered
                            .filter(|id| {
                                join.profiles
                                    .iter()
                                    .any(|profile| profile_id_of(profile) == *id)
                            })
                            .or_else(|| join.profiles.iter().map(profile_id_of).next());
                    }
                    state.log_text = format!("{} profiles loaded.", server_id);
                }
                Err(err) => {
                    if state.selected_server_id == server_id {
                        state.log_text = format!("Could not load {}: {err}", server_id);
                    }
                }
            }
            Task::none()
        }
        Message::Stop => {
            state.cancel_connect = state.busy;
            state.busy = true;
            state.log_text = "Disconnecting...".to_string();
            Task::perform(api_stop(state.backend_url.clone()), Message::Stopped)
        }
        Message::Stopped(result) => {
            state.busy = false;
            match result {
                Ok(status) => {
                    state.status = status;
                    state.log_text = "Disconnected.".to_string();
                }
                Err(err) => state.log_text = err.to_string(),
            }
            Task::perform(api_logs(state.backend_url.clone()), Message::LogsLoaded)
        }
        Message::StatusLoaded(result) => {
            if let Ok(status) = result {
                state.status = status;
            }
            Task::none()
        }
        Message::LogsLoaded(result) => {
            if let Ok(logs) = result {
                let paths = [logs.event_log, logs.log_path]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("\n");
                let lines = logs.lines.join("\n");
                state.log_text = [paths, lines]
                    .into_iter()
                    .filter(|part| !part.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n");
            }
            Task::none()
        }
        Message::Diagnostics => {
            if state.diagnostics_busy {
                return Task::none();
            }
            state.diagnostics_busy = true;
            state.log_text = "Running proxy, system, DNS and IP diagnostics...".to_string();
            Task::perform(
                api_diagnostics(state.backend_url.clone()),
                Message::DiagnosticsFinished,
            )
        }
        Message::DiagnosticsFinished(result) => {
            state.diagnostics_busy = false;
            match result {
                Ok(report) => {
                    state.diagnostics = Some(report.clone());
                    state.log_text = diagnostics_summary(&report);
                }
                Err(err) => state.log_text = format!("Diagnostics failed: {err}"),
            }
            Task::none()
        }
        Message::SplitModePicked(mode) => {
            state.split_mode = mode;
            if mode != SplitMode::All && !split_supported_on_current_platform() {
                state.log_text = format!(
                    "Application split tunneling is unavailable on {}. The mode will be rejected before start.",
                    platform_name()
                );
            }
            let _ = state.save_current_session();
            if mode != SplitMode::All && cfg!(windows) {
                return update(state, Message::OpenAppPicker);
            }
            Task::none()
        }
        Message::OpenAppPicker => {
            state.app_picker_open = true;
            if !state.desktop_apps.is_empty() || state.apps_loading {
                return Task::none();
            }
            state.apps_loading = true;
            Task::perform(discover_desktop_apps(), Message::AppsLoaded)
        }
        Message::CloseAppPicker => {
            state.app_picker_open = false;
            Task::none()
        }
        Message::AppSearchChanged(value) => {
            state.app_search = value;
            Task::none()
        }
        Message::AppsLoaded(result) => {
            state.apps_loading = false;
            match result {
                Ok(apps) => state.desktop_apps = apps,
                Err(err) => state.log_text = format!("Could not load installed apps: {err}"),
            }
            Task::none()
        }
        Message::AppToggled(path) => {
            let mut paths = split_lines(&state.split_paths);
            if let Some(index) = paths
                .iter()
                .position(|saved| saved.eq_ignore_ascii_case(&path))
            {
                paths.remove(index);
            } else {
                paths.push(path);
            }
            state.split_paths = paths.join("\n");
            let _ = state.save_current_session();
            Task::none()
        }
        Message::CopySelectedProfile => {
            if let Some(profile) = state.selected_profile() {
                if let Some(uri) = profile_uri_of(&profile) {
                    return iced::clipboard::write(uri);
                }
            }
            state.log_text = "Select a protocol with a shareable profile URL first.".to_string();
            Task::none()
        }
        Message::BackupSession => {
            let timestamp = time_stamp_for_filename();
            let path = state_dir().join(format!("session-backup-{timestamp}.json"));
            let result = fs::create_dir_all(state_dir())
                .and_then(|_| {
                    serde_json::to_vec_pretty(&SavedSession {
                        key: state.invite_key.trim().to_string(),
                        join: None,
                        joins: state.joins.clone(),
                        selected_server_id: state.selected_server_id.clone(),
                        selected_protocol_id: state.selected_protocol_id.clone(),
                        split_mode: state.split_mode.as_str().to_string(),
                        split_processes: split_lines(&state.split_processes),
                        split_paths: split_lines(&state.split_paths),
                    })
                    .map_err(std::io::Error::other)
                })
                .and_then(|data| fs::write(&path, data));
            match result {
                Ok(()) => {
                    state.log_text = format!("Portable state backup created: {}", path.display());
                    return iced::clipboard::write(path.display().to_string());
                }
                Err(err) => state.log_text = format!("Could not create backup: {err}"),
            }
            Task::none()
        }
        Message::RefreshLogs => {
            Task::perform(api_logs(state.backend_url.clone()), Message::LogsLoaded)
        }
        Message::CopyLogs => iced::clipboard::write(state.log_text.clone()),
        Message::ThemePicked(theme) => {
            state.theme_choice = theme;
            state.theme = theme.theme();
            let _ = save_theme(theme);
            Task::none()
        }
        Message::WindowFocused => {
            state.window_active = true;
            if state.join.is_none() {
                Task::batch(vec![text_input::focus(INVITE_INPUT_ID), ping_task(state)])
            } else {
                ping_task(state)
            }
        }
        Message::WindowUnfocused => {
            state.window_active = false;
            Task::none()
        }
        Message::StatusTick => {
            Task::perform(api_status(state.backend_url.clone()), Message::StatusLoaded)
        }
        Message::PingTick => {
            if state.window_active {
                ping_task(state)
            } else {
                Task::none()
            }
        }
        Message::PingFinished(id, result) => {
            if let Some(server) = state.selected_server_mut(&id) {
                match result {
                    Ok(ms) => {
                        server.ping_ms = Some(ms);
                        server.up = Some(true);
                        server.error.clear();
                        server.probe_failures = 0;
                    }
                    Err(err) => {
                        server.probe_failures = server.probe_failures.saturating_add(1);
                        server.error = err;
                        if server.probe_failures >= 2 {
                            server.ping_ms = None;
                            server.up = Some(false);
                        }
                    }
                }
            }
            Task::none()
        }
        Message::ToggleDrawer => {
            state.drawer_open = !state.drawer_open;
            state.map_hover = None;
            state.map_drag = None;
            Task::none()
        }
        Message::CloseDrawer => {
            state.drawer_open = false;
            state.map_hover = None;
            state.map_drag = None;
            Task::none()
        }
        Message::MapPressed(point) => {
            state.map_zoom_target = state.map_zoom;
            state.map_drag = Some(MapDrag {
                start: point,
                pan_x: state.map_pan_x,
                pan_y: state.map_pan_y,
            });
            Task::none()
        }
        Message::MapMoved(point) => {
            if let Some(drag) = state.map_drag {
                state.map_pan_x = drag.pan_x + point.x - drag.start.x;
                state.map_pan_y = drag.pan_y + point.y - drag.start.y;
            }
            Task::none()
        }
        Message::MapReleased => {
            state.map_drag = None;
            Task::none()
        }
        Message::MapScrolled {
            delta,
            cursor,
            viewport,
        } => {
            state.map_hover = None;
            let exponent = match delta {
                mouse::ScrollDelta::Lines { y, .. } => y * 0.16,
                mouse::ScrollDelta::Pixels { y, .. } => y * 0.0025,
            };
            state.map_zoom_target =
                (state.map_zoom_target * exponent.clamp(-0.65, 0.65).exp()).clamp(0.75, 4.25);
            state.map_zoom_anchor = cursor;
            state.map_zoom_viewport = viewport;
            Task::none()
        }
        Message::MapZoomTick => {
            let difference = state.map_zoom_target - state.map_zoom;
            let next_zoom = if difference.abs() <= 0.001 {
                state.map_zoom_target
            } else {
                state.map_zoom + difference * 0.34
            };
            let (zoom, pan_x, pan_y) = zoom_toward_cursor_to(
                state.map_zoom,
                next_zoom,
                state.map_pan_x,
                state.map_pan_y,
                state.map_zoom_anchor,
                state.map_zoom_viewport,
            );
            state.map_zoom = zoom;
            state.map_pan_x = pan_x;
            state.map_pan_y = pan_y;
            Task::none()
        }
        Message::MapStressTick => {
            state.map_zoom += 0.035;
            if state.map_zoom > 4.25 {
                state.map_zoom = 0.75;
            }
            state.map_zoom_target = state.map_zoom;
            state.map_hover = None;
            Task::none()
        }
        Message::MapHover(id) => {
            if state.map_hover == id {
                return Task::none();
            }
            state.map_hover = id;
            Task::none()
        }
        Message::Noop => Task::none(),
    }
}

fn view(state: &Av33) -> Element<'_, Message> {
    let mut base = stack![
        map_stage(state),
        container(right_rail(state))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(alignment::Horizontal::Right)
            .align_y(alignment::Vertical::Top),
    ]
    .height(Length::Fill);

    if state.drawer_open {
        base = base.push(
            container(drawer_layer(state))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(alignment::Horizontal::Left)
                .align_y(alignment::Vertical::Top),
        );
    }
    if state.app_picker_open {
        base = base.push(app_picker_layer(state));
    }
    base.into()
}

fn map_stage(state: &Av33) -> Element<'_, Message> {
    let backdrop: Element<'_, Message> = shader::Shader::new(MapBackdrop {
        zoom: state.map_zoom,
        pan_x: state.map_pan_x,
        pan_y: state.map_pan_y,
        light: matches!(state.theme_choice, AppTheme::Light),
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into();
    let map: Element<'_, Message> = Element::new(VectorMap::from_state(state));

    let menu_seal = container(
        button(text("≡").size(25))
            .width(42)
            .height(42)
            .style(atlas_menu_button_style)
            .on_press(Message::ToggleDrawer),
    )
    .padding(2)
    .style(atlas_menu_frame_style);
    let menu = container(menu_seal)
        .padding(18)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(alignment::Horizontal::Left)
        .align_y(alignment::Vertical::Top);

    let brand_label = container(
        column![
            text("AV33").size(30),
            text(state.connection_label().to_uppercase()).size(12),
        ]
        .spacing(2),
    )
    .padding([7, 11])
    .style(map_brand_style);
    let brand = container(brand_label)
        .padding(18)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(alignment::Horizontal::Left)
        .align_y(alignment::Vertical::Bottom);

    let mut layers = stack![backdrop, map, menu, brand];
    if state.join.is_none() {
        layers = layers.push(key_layer(state));
    }

    container(layers)
        .width(Length::Fill)
        .height(Length::Fill)
        .clip(true)
        .style(stage_style)
        .into()
}

fn key_layer(state: &Av33) -> Element<'_, Message> {
    let panel = column![
        text("INVITE KEY").size(12),
        row![
            text_input("AV33-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX", &state.invite_key)
                .id(INVITE_INPUT_ID)
                .on_input(Message::InviteChanged)
                .on_paste(Message::InviteChanged)
                .padding(12)
                .size(16),
            guarded_button(
                "Copy",
                !state.invite_key.trim().is_empty(),
                Message::CopyInvite
            )
            .width(Length::Fixed(82.0)),
            guarded_button("Unlock", !state.busy, Message::Unlock).width(Length::Fixed(112.0)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        text("Enter a key to load available VPN locations.").size(12),
    ]
    .spacing(8);

    container(
        container(panel)
            .padding(14)
            .width(Length::Fixed(610.0))
            .style(panel_style),
    )
    .padding(86)
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(alignment::Horizontal::Center)
    .align_y(alignment::Vertical::Top)
    .into()
}

fn drawer_layer(state: &Av33) -> Element<'_, Message> {
    let log_text = last_event_text(&state.log_text);
    let protocol_count = state
        .join
        .as_ref()
        .map(|join| join.profiles.len())
        .unwrap_or(0);
    let selected = state
        .selected_server()
        .map(|server| {
            server
                .ping_ms
                .map(|ping| format!("{} · {ping} ms", server.name))
                .unwrap_or_else(|| server.name.clone())
        })
        .unwrap_or_else(|| "No server".to_string());
    let split_fields: Element<'_, Message> = if state.split_mode == SplitMode::All {
        text("Full tunnel · no application filter").size(10).into()
    } else {
        let selected = split_lines(&state.split_paths);
        let summary = if selected.is_empty() {
            "No applications selected".to_string()
        } else {
            format!(
                "{} application{} selected",
                selected.len(),
                if selected.len() == 1 { "" } else { "s" }
            )
        };
        row![
            text(summary).size(10),
            iced::widget::horizontal_space(),
            button(text("Choose apps").size(11))
                .style(secondary_button_style)
                .on_press(Message::OpenAppPicker),
        ]
        .align_y(Alignment::Center)
        .into()
    };

    let drawer = column![
        row![
            column![text("AV33").size(23), text("CONTROL").size(11),].spacing(0),
            iced::widget::horizontal_space(),
            button(text("x").size(15))
                .style(icon_button_style)
                .on_press(Message::CloseDrawer),
        ]
        .align_y(Alignment::Center),
        row![
            container(
                column![
                    text("PROTOCOL").size(10),
                    pick_list(
                        state.protocol_names(),
                        state.selected_protocol_name(),
                        Message::ProtocolPicked
                    )
                    .style(select_style)
                    .placeholder("No protocols"),
                    text(format!("{protocol_count} available")).size(10),
                ]
                .spacing(3),
            )
            .width(Length::Fill),
            container(
                column![
                    text("THEME").size(10),
                    pick_list(
                        AppTheme::ALL,
                        Some(state.theme_choice),
                        Message::ThemePicked
                    )
                    .style(select_style),
                ]
                .spacing(3),
            )
            .width(Length::Fixed(96.0)),
        ]
        .spacing(8),
        row![
            guarded_button(
                "Copy profile URL",
                state
                    .selected_profile()
                    .and_then(|profile| profile_uri_of(&profile))
                    .is_some(),
                Message::CopySelectedProfile,
            )
            .width(Length::Fill),
            guarded_button("Backup state", true, Message::BackupSession).width(Length::Fill),
        ]
        .spacing(8),
        container(
            column![
                row![
                    text("SPLIT TUNNEL").size(10),
                    iced::widget::horizontal_space(),
                    pick_list(
                        SplitMode::ALL,
                        Some(state.split_mode),
                        Message::SplitModePicked,
                    )
                    .style(select_style),
                ]
                .align_y(Alignment::Center),
                text(format!(
                    "{} · {}",
                    state.split_mode.description(),
                    platform_name()
                ))
                .size(10),
                split_fields,
            ]
            .spacing(4),
        )
        .padding(8)
        .style(subtle_panel_style),
        row![
            info_block(
                "VPN",
                if state.status.running {
                    display_protocol_id(state.status.protocol_id.as_deref().unwrap_or(""))
                } else {
                    "Disconnected".to_string()
                },
            ),
            info_block("ACCESS", state.access_left()),
        ]
        .spacing(8),
        info_block("SELECTED", selected),
        diagnostics_panel(state),
        container(
            row![
                column![
                    text("INVITE KEY").size(10),
                    text(if state.invite_key.trim().is_empty() {
                        "No key".to_string()
                    } else {
                        state.invite_key.clone()
                    })
                    .size(11),
                ]
                .spacing(2),
                iced::widget::horizontal_space(),
                guarded_button(
                    "Copy",
                    !state.invite_key.trim().is_empty(),
                    Message::CopyInvite
                )
                .width(Length::Fixed(66.0)),
            ]
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(8)
        .style(subtle_panel_style),
        container(
            column![
                row![
                    text("LAST EVENT").size(11),
                    iced::widget::horizontal_space(),
                    button(text("Refresh").size(12))
                        .style(secondary_button_style)
                        .on_press(Message::RefreshLogs),
                    button(text("Copy").size(12))
                        .style(secondary_button_style)
                        .on_press(Message::CopyLogs),
                ]
                .align_y(Alignment::Center),
                text(if log_text.is_empty() {
                    "No recent events".to_string()
                } else {
                    compact_log_text(&state.log_text)
                })
                .size(10),
            ]
            .spacing(4),
        )
        .height(Length::Fixed(92.0))
        .width(Length::Fill)
        .padding(8)
        .style(subtle_panel_style),
    ]
    .spacing(5)
    .padding(10);

    container(drawer)
        .width(Length::Fixed(330.0))
        .height(Length::Fill)
        .padding(10)
        .style(panel_style)
        .into()
}

fn app_picker_layer(state: &Av33) -> Element<'_, Message> {
    let selected = split_lines(&state.split_paths);
    let query = state.app_search.trim().to_lowercase();
    let filtered = state
        .desktop_apps
        .iter()
        .filter(|app| {
            query.is_empty()
                || app.name.to_lowercase().contains(&query)
                || app.path.to_lowercase().contains(&query)
        })
        .take(200);

    let mut apps = column![].spacing(3);
    for app in filtered {
        let path = app.path.clone();
        let checked = selected
            .iter()
            .any(|saved| saved.eq_ignore_ascii_case(&path));
        apps = apps.push(
            container(
                column![
                    checkbox(app.name.clone(), checked)
                        .on_toggle(move |_| Message::AppToggled(path.clone()))
                        .size(16)
                        .text_size(13),
                    text(app.path.clone()).size(9),
                ]
                .spacing(2),
            )
            .width(Length::Fill)
            .padding([7, 9])
            .style(subtle_panel_style),
        );
    }

    let status = if state.apps_loading {
        "Finding installed applications...".to_string()
    } else if state.desktop_apps.is_empty() {
        "No desktop applications found".to_string()
    } else {
        format!(
            "{} found · {} selected",
            state.desktop_apps.len(),
            selected.len()
        )
    };
    let panel = column![
        row![
            column![
                text("Choose applications").size(19),
                text(state.split_mode.description()).size(11)
            ]
            .spacing(2),
            iced::widget::horizontal_space(),
            button(text("x").size(14))
                .style(icon_button_style)
                .on_press(Message::CloseAppPicker),
        ]
        .align_y(Alignment::Center),
        text_input("Search applications", &state.app_search)
            .on_input(Message::AppSearchChanged)
            .padding(9)
            .size(13),
        text(status).size(10),
        scrollable(apps).height(Length::Fill),
        row![
            text("Changes apply on the next VPN connection.").size(10),
            iced::widget::horizontal_space(),
            button(text("Done").size(12))
                .style(primary_button_style)
                .on_press(Message::CloseAppPicker),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(10);

    container(
        container(panel)
            .width(Length::Fixed(560.0))
            .height(Length::Fixed(600.0))
            .padding(16)
            .style(panel_style),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(alignment::Horizontal::Center)
    .align_y(alignment::Vertical::Center)
    .into()
}

async fn discover_desktop_apps() -> Result<Vec<DesktopApp>, String> {
    #[cfg(windows)]
    {
        let script = r#"
[Console]::OutputEncoding = [Text.UTF8Encoding]::new()
$items = New-Object System.Collections.Generic.List[object]
$shell = New-Object -ComObject WScript.Shell
$roots = @(
  (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'),
  (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs')
)
foreach ($root in $roots) {
  if (-not (Test-Path -LiteralPath $root)) { continue }
  Get-ChildItem -LiteralPath $root -Filter *.lnk -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
    try {
      $shortcut = $shell.CreateShortcut($_.FullName)
      $target = [Environment]::ExpandEnvironmentVariables($shortcut.TargetPath)
      if ($target -and [IO.Path]::GetExtension($target) -ieq '.exe' -and (Test-Path -LiteralPath $target)) {
        $items.Add([pscustomobject]@{ name = $_.BaseName; path = [IO.Path]::GetFullPath($target) })
      }
    } catch {}
  }
}
Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | Where-Object { $_.ExecutablePath } | ForEach-Object {
  try {
    $name = [IO.Path]::GetFileNameWithoutExtension($_.Name)
    $items.Add([pscustomobject]@{ name = $name; path = [IO.Path]::GetFullPath($_.ExecutablePath) })
  } catch {}
}
$unique = @($items | Sort-Object name,path | Group-Object { $_.path.ToLowerInvariant() } | ForEach-Object { $_.Group[0] })
ConvertTo-Json -InputObject $unique -Compress
"#;
        let mut command = Command::new("powershell.exe");
        command
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .stdout(Stdio::piped());
        command.creation_flags(CREATE_NO_WINDOW);
        let output = command
            .output()
            .map_err(|err| format!("start application discovery: {err}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        let mut apps: Vec<DesktopApp> = serde_json::from_slice(&output.stdout)
            .map_err(|err| format!("read application list: {err}"))?;
        apps.retain(|app| !app.name.trim().is_empty() && !app.path.trim().is_empty());
        apps.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
        apps.dedup_by(|left, right| left.path.eq_ignore_ascii_case(&right.path));
        Ok(apps)
    }
    #[cfg(not(windows))]
    {
        Err("application discovery is currently available on Windows".to_string())
    }
}

fn right_rail(state: &Av33) -> Element<'_, Message> {
    let servers = state.servers.iter().fold(
        column![row![
            text("SERVERS").size(12),
            iced::widget::horizontal_space(),
            button("Refresh")
                .style(secondary_button_style)
                .on_press(Message::RefreshMetrics)
        ]
        .align_y(Alignment::Center)]
        .spacing(12),
        |list, server| list.push(server_button(server, &state.selected_server_id)),
    );

    let actions = container(
        column![
            guarded_button(
                "Connect",
                !state.busy && !state.server_join_busy && !state.status.running,
                Message::Connect
            )
            .width(Length::Fill),
            guarded_button(
                "Disconnect",
                state.busy || state.status.running,
                Message::Stop
            )
            .width(Length::Fill),
        ]
        .spacing(10),
    )
    .padding(12)
    .style(subtle_panel_style);

    let rail = column![
        container(servers).height(Length::Fill),
        actions,
        metrics_panel(state),
    ]
    .spacing(18)
    .padding(16);

    container(rail)
        .width(Length::Fixed(274.0))
        .height(Length::Fill)
        .style(right_rail_style)
        .into()
}

fn metrics_panel(state: &Av33) -> Element<'_, Message> {
    let selected = state.selected_server();
    let probe = state.status.probe.as_ref();
    let content = column![
        row![
            text(
                selected
                    .map(|server| format!("PROBE - {}", server.name))
                    .unwrap_or_else(|| "NO SERVER".to_string())
            )
            .size(12),
            iced::widget::horizontal_space(),
            guarded_button(
                if state.diagnostics_busy {
                    "..."
                } else {
                    "Test"
                },
                !state.diagnostics_busy,
                Message::Diagnostics,
            )
            .width(Length::Fixed(62.0)),
        ]
        .align_y(Alignment::Center),
        text(
            selected
                .and_then(|server| server.ping_ms)
                .map(|ping| format!("{ping} ms"))
                .unwrap_or_else(|| "Checking".to_string())
        )
        .size(30),
        text(
            selected
                .map(server_state_text)
                .unwrap_or_else(|| "Checking".to_string())
        )
        .size(12),
        text(format!("Limit: {}", state.speed_limit())).size(12),
        text(if state.status.running {
            format!(
                "Tunnel: {}",
                display_protocol_id(state.status.protocol_id.as_deref().unwrap_or("unknown"))
            )
        } else {
            "Tunnel: disconnected".to_string()
        })
        .size(11),
        text(format!(
            "Proxy {} · System {} · DNS {}",
            probe
                .map(|value| if value.proxy_ok { "OK" } else { "FAIL" })
                .unwrap_or("-"),
            probe
                .map(|value| if value.system_ok { "OK" } else { "FAIL" })
                .unwrap_or("-"),
            probe
                .map(|value| if value.system_dns_ok { "OK" } else { "FAIL" })
                .unwrap_or("-"),
        ))
        .size(11),
        text(backend_status_text(state)).size(10),
    ]
    .spacing(6);

    container(content)
        .padding(14)
        .width(Length::Fill)
        .style(panel_style)
        .into()
}

fn diagnostics_panel(state: &Av33) -> Element<'_, Message> {
    let status = state
        .diagnostics
        .as_ref()
        .map(diagnostics_summary)
        .unwrap_or_else(|| "Not run yet".to_string());
    container(
        column![
            row![
                text("DIAGNOSTICS").size(11),
                iced::widget::horizontal_space(),
                guarded_button(
                    if state.diagnostics_busy {
                        "Running..."
                    } else {
                        "Run"
                    },
                    !state.diagnostics_busy,
                    Message::Diagnostics,
                )
                .width(Length::Fixed(82.0)),
            ]
            .align_y(Alignment::Center),
            text(status).size(11),
        ]
        .spacing(7),
    )
    .width(Length::Fill)
    .padding(10)
    .style(subtle_panel_style)
    .into()
}

fn last_event_text(log_text: &str) -> String {
    let clean = log_text
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| {
            !line.is_empty()
                && !line.starts_with("C:\\")
                && !line.contains("\\AppData\\Local\\AV33\\logs\\")
        })
        .unwrap_or("No recent events");
    if clean.chars().count() > 210 {
        clean.chars().take(207).collect::<String>() + "..."
    } else {
        clean.to_string()
    }
}

fn compact_log_text(log_text: &str) -> String {
    let mut lines = log_text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .rev()
        .take(5)
        .map(str::to_string)
        .collect::<Vec<_>>();
    lines.reverse();
    let value = lines.join("\n");
    if value.chars().count() > 620 {
        value.chars().take(617).collect::<String>() + "..."
    } else if value.is_empty() {
        "No recent events".to_string()
    } else {
        value
    }
}

fn guarded_button(
    label: &str,
    enabled: bool,
    message: Message,
) -> iced::widget::Button<'_, Message> {
    let widget = button(text(label).size(16)).style(primary_button_style);
    if enabled {
        widget.on_press(message)
    } else {
        widget
    }
}

fn info_block(label: &'static str, value: String) -> Element<'static, Message> {
    container(column![text(label).size(11), text(value).size(14)].spacing(3))
        .padding(8)
        .width(Length::Fill)
        .style(subtle_panel_style)
        .into()
}

fn server_button<'a>(server: &'a ServerItem, selected_id: &'a str) -> Element<'a, Message> {
    let selected = server.id == selected_id;
    let status = match server.up {
        Some(true) => "up",
        Some(false) => "down",
        None => "checking",
    };
    let dot = match server.up {
        Some(true) => "●",
        Some(false) => "●",
        None => "●",
    };
    let dot_color = match server.up {
        Some(true) => Color::from_rgb8(46, 154, 105),
        Some(false) => Color::from_rgb8(191, 65, 72),
        None => Color::from_rgb8(197, 184, 151),
    };
    button(
        row![
            text(dot).size(20).color(dot_color),
            column![
                text(&server.name).size(17),
                text(format!("{}, {} - {}", server.city, server.country, status)).size(13),
                text(match server.ping_ms {
                    Some(ms) => format!("Latency: {ms} ms"),
                    None if !server.error.is_empty() => human_server_error(&server.error),
                    None => "Latency: checking".to_string(),
                })
                .size(11),
            ]
            .spacing(4)
            .align_x(Alignment::Center),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(12)
    .on_press(Message::ServerPicked(server.id.clone()))
    .style(move |theme, _status| {
        let light = matches!(theme, Theme::Light);
        if selected {
            iced::widget::button::Style {
                background: Some(Background::Color(if light {
                    Color::from_rgb8(230, 210, 166)
                } else {
                    Color::from_rgb8(50, 64, 56)
                })),
                text_color: if light {
                    Color::from_rgb8(49, 42, 31)
                } else {
                    Color::from_rgb8(245, 234, 208)
                },
                border: Border {
                    color: Color::from_rgb8(185, 132, 64),
                    width: 1.0,
                    radius: 7.0.into(),
                },
                ..Default::default()
            }
        } else {
            iced::widget::button::Style {
                background: Some(Background::Color(if light {
                    Color::from_rgb8(242, 230, 197)
                } else {
                    Color::from_rgb8(31, 43, 39)
                })),
                text_color: if light {
                    Color::from_rgb8(49, 42, 31)
                } else {
                    Color::from_rgb8(245, 234, 208)
                },
                border: Border {
                    color: Color::from_rgb8(116, 103, 75),
                    width: 1.0,
                    radius: 7.0.into(),
                },
                ..Default::default()
            }
        }
    })
    .into()
}

fn server_state_text(server: &ServerItem) -> String {
    match server.up {
        Some(true) => "Server reachable".to_string(),
        Some(false) => {
            if server.error.is_empty() {
                "Server unavailable".to_string()
            } else {
                human_server_error(&server.error)
            }
        }
        None => "Checking".to_string(),
    }
}

fn human_server_error(error: &str) -> String {
    let lower = error.to_lowercase();
    if lower.contains("/api/server/metrics") || lower.contains("127.0.0.1") {
        return "Checking server status".to_string();
    }
    if lower.contains("timed out") || lower.contains("deadline") || lower.contains("timeout") {
        return "Agent unavailable".to_string();
    }
    if lower.contains("connection refused")
        || lower.contains("actively refused")
        || lower.contains("no connection could be made")
    {
        return "Agent offline".to_string();
    }
    if lower.contains("no route") || lower.contains("network is unreachable") {
        return "Network unreachable".to_string();
    }
    if error.chars().count() > 48 {
        "Server probe failed".to_string()
    } else {
        error.to_string()
    }
}

fn backend_status_text(state: &Av33) -> String {
    if state.backend_ready {
        "Local service ready".to_string()
    } else if state.backend_state.to_lowercase().contains("127.0.0.1") {
        "Local service starting".to_string()
    } else {
        human_server_error(&state.backend_state)
    }
}

fn stage_style(theme: &Theme) -> iced::widget::container::Style {
    let light = matches!(theme, Theme::Light);
    iced::widget::container::Style {
        text_color: Some(Color::from_rgb8(49, 42, 31)),
        background: Some(Background::Color(if light {
            Color::from_rgb8(236, 217, 170)
        } else {
            Color::from_rgb8(222, 198, 143)
        })),
        ..Default::default()
    }
}

fn map_brand_style(theme: &Theme) -> iced::widget::container::Style {
    let light = matches!(theme, Theme::Light);
    iced::widget::container::Style {
        text_color: Some(Color::from_rgb8(49, 42, 31)),
        background: Some(Background::Color(if light {
            Color::from_rgb8(236, 217, 170)
        } else {
            Color::from_rgb8(222, 198, 143)
        })),
        border: Border {
            color: Color::from_rgba8(68, 57, 40, 0.72),
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

fn panel_style(theme: &Theme) -> iced::widget::container::Style {
    let light = matches!(theme, Theme::Light);
    iced::widget::container::Style {
        text_color: Some(if light {
            Color::from_rgb8(49, 42, 31)
        } else {
            Color::from_rgb8(245, 234, 208)
        }),
        background: Some(Background::Color(if light {
            Color::from_rgb8(244, 233, 202)
        } else {
            Color::from_rgb8(38, 50, 45)
        })),
        border: Border {
            color: if light {
                Color::from_rgb8(132, 106, 66)
            } else {
                Color::from_rgba8(152, 129, 83, 0.82)
            },
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

fn right_rail_style(theme: &Theme) -> iced::widget::container::Style {
    let light = matches!(theme, Theme::Light);
    iced::widget::container::Style {
        text_color: Some(if light {
            Color::from_rgb8(49, 42, 31)
        } else {
            Color::from_rgb8(245, 234, 208)
        }),
        background: Some(Background::Color(if light {
            Color::from_rgba8(239, 225, 188, 0.98)
        } else {
            Color::from_rgba8(27, 39, 35, 0.98)
        })),
        border: Border {
            color: if light {
                Color::from_rgb8(128, 103, 66)
            } else {
                Color::from_rgba8(145, 120, 77, 0.68)
            },
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

fn subtle_panel_style(theme: &Theme) -> iced::widget::container::Style {
    let light = matches!(theme, Theme::Light);
    iced::widget::container::Style {
        text_color: Some(if light {
            Color::from_rgb8(55, 46, 33)
        } else {
            Color::from_rgb8(245, 234, 208)
        }),
        background: Some(Background::Color(if light {
            Color::from_rgb8(232, 216, 176)
        } else {
            Color::from_rgb8(46, 60, 53)
        })),
        border: Border {
            color: if light {
                Color::from_rgb8(132, 106, 66)
            } else {
                Color::from_rgba8(151, 126, 81, 0.62)
            },
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

fn select_style(
    theme: &Theme,
    status: iced::widget::pick_list::Status,
) -> iced::widget::pick_list::Style {
    let light = matches!(theme, Theme::Light);
    let border_color = match status {
        iced::widget::pick_list::Status::Hovered | iced::widget::pick_list::Status::Opened => {
            Color::from_rgb8(185, 132, 64)
        }
        iced::widget::pick_list::Status::Active => Color::from_rgb8(126, 112, 80),
    };
    iced::widget::pick_list::Style {
        text_color: if light {
            Color::from_rgb8(49, 42, 31)
        } else {
            Color::from_rgb8(245, 234, 208)
        },
        placeholder_color: if light {
            Color::from_rgb8(105, 91, 65)
        } else {
            Color::from_rgb8(201, 187, 154)
        },
        handle_color: if light {
            Color::from_rgb8(62, 52, 37)
        } else {
            Color::from_rgb8(239, 220, 179)
        },
        background: Background::Color(if light {
            Color::from_rgb8(244, 233, 202)
        } else {
            Color::from_rgb8(31, 43, 39)
        }),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 7.0.into(),
        },
    }
}

fn primary_button_style(
    theme: &Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let light = matches!(theme, Theme::Light);
    let bg = match status {
        iced::widget::button::Status::Hovered => Color::from_rgb8(213, 164, 92),
        iced::widget::button::Status::Pressed => Color::from_rgb8(164, 105, 50),
        iced::widget::button::Status::Disabled => Color::from_rgb8(119, 116, 99),
        iced::widget::button::Status::Active => Color::from_rgb8(185, 132, 64),
    };
    iced::widget::button::Style {
        background: Some(Background::Color(bg)),
        text_color: Color::from_rgb8(38, 31, 22),
        border: Border {
            color: if light {
                Color::from_rgb8(132, 82, 37)
            } else {
                Color::from_rgb8(231, 198, 135)
            },
            width: 1.0,
            radius: 7.0.into(),
        },
        ..Default::default()
    }
}

fn secondary_button_style(
    theme: &Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let light = matches!(theme, Theme::Light);
    let bg = match status {
        iced::widget::button::Status::Hovered => Color::from_rgb8(61, 78, 68),
        iced::widget::button::Status::Pressed => Color::from_rgb8(36, 49, 44),
        iced::widget::button::Status::Disabled => Color::from_rgb8(71, 80, 74),
        iced::widget::button::Status::Active => Color::from_rgb8(40, 55, 49),
    };
    iced::widget::button::Style {
        background: Some(Background::Color(if light {
            match status {
                iced::widget::button::Status::Hovered => Color::from_rgb8(230, 216, 179),
                iced::widget::button::Status::Pressed => Color::from_rgb8(211, 191, 147),
                iced::widget::button::Status::Disabled => Color::from_rgb8(226, 219, 199),
                iced::widget::button::Status::Active => Color::from_rgb8(242, 230, 197),
            }
        } else {
            bg
        })),
        text_color: if light {
            Color::from_rgb8(49, 42, 31)
        } else {
            Color::from_rgb8(245, 234, 208)
        },
        border: Border {
            color: if light {
                Color::from_rgb8(132, 106, 66)
            } else {
                Color::from_rgb8(151, 126, 81)
            },
            width: 1.0,
            radius: 7.0.into(),
        },
        ..Default::default()
    }
}

fn atlas_menu_frame_style(_theme: &Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(Background::Color(Color::from_rgb8(222, 198, 143))),
        border: Border {
            color: Color::from_rgba8(68, 57, 40, 0.88),
            width: 1.2,
            radius: 3.0.into(),
        },
        ..Default::default()
    }
}

fn atlas_menu_button_style(
    _theme: &Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let (background, text_color, border_color) = match status {
        iced::widget::button::Status::Hovered => (
            Color::from_rgb8(47, 69, 60),
            Color::from_rgb8(255, 237, 190),
            Color::from_rgb8(196, 145, 71),
        ),
        iced::widget::button::Status::Pressed => (
            Color::from_rgb8(28, 45, 40),
            Color::from_rgb8(224, 199, 145),
            Color::from_rgb8(126, 94, 54),
        ),
        iced::widget::button::Status::Disabled => (
            Color::from_rgb8(83, 91, 76),
            Color::from_rgb8(198, 183, 145),
            Color::from_rgb8(126, 112, 79),
        ),
        iced::widget::button::Status::Active => (
            Color::from_rgb8(27, 56, 56),
            Color::from_rgb8(245, 226, 181),
            Color::from_rgb8(159, 121, 66),
        ),
    };
    iced::widget::button::Style {
        background: Some(Background::Color(background)),
        text_color,
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 2.0.into(),
        },
        ..Default::default()
    }
}

fn icon_button_style(
    theme: &Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let light = matches!(theme, Theme::Light);
    let bg = match status {
        iced::widget::button::Status::Hovered => Color::from_rgb8(43, 83, 87),
        iced::widget::button::Status::Pressed => Color::from_rgb8(27, 61, 67),
        iced::widget::button::Status::Disabled => Color::from_rgb8(66, 84, 82),
        iced::widget::button::Status::Active => Color::from_rgb8(24, 56, 64),
    };
    iced::widget::button::Style {
        background: Some(Background::Color(if light {
            match status {
                iced::widget::button::Status::Hovered => Color::from_rgb8(216, 229, 218),
                iced::widget::button::Status::Pressed => Color::from_rgb8(199, 215, 204),
                iced::widget::button::Status::Disabled => Color::from_rgb8(224, 229, 222),
                iced::widget::button::Status::Active => Color::from_rgb8(239, 241, 232),
            }
        } else {
            bg
        })),
        text_color: if light {
            Color::from_rgb8(23, 52, 58)
        } else {
            Color::from_rgb8(244, 233, 212)
        },
        border: Border {
            color: if light {
                Color::from_rgb8(112, 143, 134)
            } else {
                Color::from_rgb8(112, 148, 136)
            },
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

fn join_task_for_server(state: &Av33, server: ServerItem) -> Task<Message> {
    let id = server.id.clone();
    Task::perform(
        api_join(
            state.backend_url.clone(),
            server,
            state.invite_key.trim().to_string(),
            state.device_id.clone(),
        ),
        move |result| Message::ServerJoinFinished(id.clone(), result),
    )
}

fn ping_task(state: &Av33) -> Task<Message> {
    if state.servers.is_empty() {
        return Task::none();
    }
    Task::batch(state.servers.iter().cloned().map(|server| {
        let id = server.id.clone();
        Task::perform(real_ping_server(server), move |result| {
            Message::PingFinished(id.clone(), result)
        })
    }))
}

async fn real_ping_server(server: ServerItem) -> Result<i64, String> {
    health_ping_server(server).await
}

async fn health_ping_server(server: ServerItem) -> Result<i64, String> {
    let url = if server.agent_url.trim().is_empty() {
        format!("http://{}:4833/health", strip_host_port(&server.host))
    } else {
        format!("{}/health", server.agent_url.trim_end_matches('/'))
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|err| err.to_string())?;
    let started = std::time::Instant::now();
    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|err| format!("health ping failed: {err}"))?;
    if !response.status().is_success() {
        return Err(format!("health ping HTTP {}", response.status()));
    }
    Ok(started.elapsed().as_millis().max(1) as i64)
}

fn strip_host_port(host: &str) -> String {
    let host = host.trim();
    if host.starts_with('[') {
        return host
            .trim_start_matches('[')
            .split(']')
            .next()
            .unwrap_or(host)
            .to_string();
    }
    host.split(':').next().unwrap_or(host).to_string()
}

#[derive(Clone)]
struct CountryPath {
    name: String,
    path: TinyPath,
    bounds: tiny_skia::Rect,
    rings: CountryRings,
}

#[derive(Clone)]
struct NauticalGlyph {
    paths: Vec<NauticalPath>,
    width: f32,
}

#[derive(Clone)]
struct NauticalPath {
    path: TinyPath,
    fill_opacity: Option<f32>,
    stroke_opacity: Option<f32>,
    stroke_width: f32,
    even_odd: bool,
}

#[derive(Clone, Copy)]
struct NauticalPlacement {
    glyph: usize,
    x: f32,
    y: f32,
    width: f32,
    opacity: f32,
}

const fn atlas_x(longitude: f32) -> f32 {
    (longitude + 180.0) / 360.0 * MAP_WIDTH
}

const fn atlas_y(latitude: f32) -> f32 {
    (90.0 - latitude) / 180.0 * MAP_PROJECTED_HEIGHT
}

const NAUTICAL_PLACEMENTS: &[NauticalPlacement] = &[
    // North Atlantic merchant route.
    NauticalPlacement {
        glyph: 0,
        x: atlas_x(-48.0),
        y: atlas_y(28.0),
        width: 64.0,
        opacity: 0.70,
    },
    // Indian Ocean merchant route.
    NauticalPlacement {
        glyph: 9,
        x: atlas_x(74.0),
        y: atlas_y(-27.0),
        width: 78.0,
        opacity: 0.66,
    },
    // North Sea cargo route.
    NauticalPlacement {
        glyph: 7,
        x: atlas_x(-145.0),
        y: atlas_y(45.0),
        width: 54.0,
        opacity: 0.66,
    },
    // Central Pacific warship route.
    NauticalPlacement {
        glyph: 8,
        x: atlas_x(-126.0),
        y: atlas_y(-5.0),
        width: 124.0,
        opacity: 0.72,
    },
    // Open North Pacific.
    NauticalPlacement {
        glyph: 1,
        x: atlas_x(-165.0),
        y: atlas_y(-20.0),
        width: 75.0,
        opacity: 0.62,
    },
    // South Atlantic, clear of the coasts.
    NauticalPlacement {
        glyph: 2,
        x: atlas_x(-18.0),
        y: atlas_y(-34.0),
        width: 70.0,
        opacity: 0.58,
    },
    // South Pacific.
    NauticalPlacement {
        glyph: 3,
        x: atlas_x(-132.0),
        y: atlas_y(-36.0),
        width: 72.0,
        opacity: 0.60,
    },
    // Indian Ocean chart ornament.
    NauticalPlacement {
        glyph: 4,
        x: atlas_x(92.0),
        y: atlas_y(-38.0),
        width: 64.0,
        opacity: 0.58,
    },
    // Dense but quiet wave fields, each kept in open water.
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-170.0),
        y: atlas_y(48.0),
        width: 36.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-145.0),
        y: atlas_y(8.0),
        width: 44.0,
        opacity: 0.22,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-118.0),
        y: atlas_y(-13.0),
        width: 34.0,
        opacity: 0.17,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-157.0),
        y: atlas_y(-30.0),
        width: 48.0,
        opacity: 0.21,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-116.0),
        y: atlas_y(-47.0),
        width: 39.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-71.0),
        y: atlas_y(55.0),
        width: 33.0,
        opacity: 0.17,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-25.0),
        y: atlas_y(29.0),
        width: 45.0,
        opacity: 0.22,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-52.0),
        y: atlas_y(8.0),
        width: 31.0,
        opacity: 0.16,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-34.0),
        y: atlas_y(-16.0),
        width: 42.0,
        opacity: 0.20,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-13.0),
        y: atlas_y(-51.0),
        width: 37.0,
        opacity: 0.17,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(43.0),
        y: atlas_y(8.0),
        width: 30.0,
        opacity: 0.16,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(69.0),
        y: atlas_y(-8.0),
        width: 45.0,
        opacity: 0.21,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(101.0),
        y: atlas_y(-29.0),
        width: 33.0,
        opacity: 0.17,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(126.0),
        y: atlas_y(-43.0),
        width: 48.0,
        opacity: 0.20,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(158.0),
        y: atlas_y(39.0),
        width: 36.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(154.0),
        y: atlas_y(-12.0),
        width: 41.0,
        opacity: 0.20,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-151.0),
        y: atlas_y(-54.0),
        width: 34.0,
        opacity: 0.15,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-69.0),
        y: atlas_y(-55.0),
        width: 43.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(24.0),
        y: atlas_y(-54.0),
        width: 36.0,
        opacity: 0.16,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(139.0),
        y: atlas_y(-54.0),
        width: 44.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-138.0),
        y: atlas_y(38.0),
        width: 35.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-176.0),
        y: atlas_y(-18.0),
        width: 28.0,
        opacity: 0.15,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-92.0),
        y: atlas_y(-33.0),
        width: 38.0,
        opacity: 0.19,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-48.0),
        y: atlas_y(45.0),
        width: 29.0,
        opacity: 0.15,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-8.0),
        y: atlas_y(3.0),
        width: 27.0,
        opacity: 0.14,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(52.0),
        y: atlas_y(-24.0),
        width: 39.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(62.0),
        y: atlas_y(14.0),
        width: 31.0,
        opacity: 0.16,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(89.0),
        y: atlas_y(8.0),
        width: 34.0,
        opacity: 0.17,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(110.0),
        y: atlas_y(-18.0),
        width: 36.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(176.0),
        y: atlas_y(18.0),
        width: 30.0,
        opacity: 0.16,
    },
];

const NAUTICAL_FEATURE_COUNT: usize = 8;

fn ocean_wave_placements() -> Vec<NauticalPlacement> {
    let mut placements = Vec::with_capacity(286);
    for row in 0..13_u32 {
        for column in 0..22_u32 {
            let seed = row * 37 + column * 19;
            placements.push(NauticalPlacement {
                glyph: 6,
                x: 18.0 + column as f32 * 45.5 + (seed % 11) as f32 - 5.0,
                y: 28.0 + row as f32 * 31.0 + ((seed / 3) % 9) as f32 - 4.0,
                width: 25.0 + (seed % 12) as f32,
                opacity: 0.14 + (seed % 6) as f32 * 0.016,
            });
        }
    }
    placements
}

type CountryRings = Vec<Vec<(f32, f32)>>;

fn nautical_placement_bounds(placement: &NauticalPlacement) -> Option<(f32, f32, f32, f32)> {
    let (source_width, source_height) = *NAUTICAL_SIZES.get(placement.glyph)?;
    let scale = placement.width / source_width.max(1.0);
    let height = source_height * scale;
    Some((
        placement.x - placement.width / 2.0,
        placement.y - height / 2.0,
        placement.x + placement.width / 2.0,
        placement.y + height / 2.0,
    ))
}

fn nautical_placement_is_open_water(
    placement: &NauticalPlacement,
    countries: &[CountryPath],
) -> bool {
    let Some((left, top, right, bottom)) = nautical_placement_bounds(placement) else {
        return false;
    };
    let margin = 3.0;
    let left = left - margin;
    let top = top - margin;
    let right = right + margin;
    let bottom = bottom + margin;

    for country in countries {
        let bounds = country.bounds;
        if bounds.right() < left
            || bounds.left() > right
            || bounds.bottom() < top
            || bounds.top() > bottom
        {
            continue;
        }

        if country
            .rings
            .iter()
            .flatten()
            .any(|&(x, y)| x >= left && x <= right && y >= top && y <= bottom)
        {
            return false;
        }

        for sample_y in 0..=8 {
            let y = top + (bottom - top) * sample_y as f32 / 8.0;
            for sample_x in 0..=12 {
                let x = left + (right - left) * sample_x as f32 / 12.0;
                if point_in_country(country, x, y) {
                    return false;
                }
            }
        }
    }
    true
}

fn map_rect_for(bounds: Rectangle, zoom: f32, pan_x: f32, pan_y: f32) -> Rectangle {
    let max_width = (bounds.width - 132.0).max(320.0);
    let max_height = (bounds.height - 190.0).max(220.0);
    let aspect = MAP_WIDTH / MAP_VISIBLE_HEIGHT;
    let mut width = max_width;
    let mut height = width / aspect;
    if height > max_height {
        height = max_height;
        width = height * aspect;
    }
    width *= zoom;
    height *= zoom;
    Rectangle {
        x: (bounds.width - width) / 2.0 + pan_x,
        y: (bounds.height - height) / 2.0 + pan_y + 4.0,
        width,
        height,
    }
}

#[cfg(test)]
fn zoom_toward_cursor(
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    amount: f32,
    cursor: Point,
    viewport: Size,
) -> (f32, f32, f32) {
    let next_zoom = (zoom + amount).clamp(0.75, 4.25);
    zoom_toward_cursor_to(zoom, next_zoom, pan_x, pan_y, cursor, viewport)
}

fn zoom_toward_cursor_to(
    zoom: f32,
    next_zoom: f32,
    pan_x: f32,
    pan_y: f32,
    cursor: Point,
    viewport: Size,
) -> (f32, f32, f32) {
    if (next_zoom - zoom).abs() < f32::EPSILON {
        return (zoom, pan_x, pan_y);
    }

    let bounds = Rectangle::with_size(viewport);
    let before = map_rect_for(bounds, zoom, pan_x, pan_y);
    let anchor_x = (cursor.x - before.x) / before.width;
    let anchor_y = (cursor.y - before.y) / before.height;
    let centered_after = map_rect_for(bounds, next_zoom, 0.0, 0.0);
    let next_pan_x = cursor.x - centered_after.x - anchor_x * centered_after.width;
    let next_pan_y = cursor.y - centered_after.y - anchor_y * centered_after.height;
    (next_zoom, next_pan_x, next_pan_y)
}

fn wrapped_map_rects_for(bounds: Rectangle, zoom: f32, pan_x: f32, pan_y: f32) -> Vec<Rectangle> {
    let base = map_rect_for(bounds, zoom, pan_x, pan_y);
    if base.width <= 0.0 {
        return vec![base];
    }
    let first = ((-base.x) / base.width).floor() as i32;
    let last = ((bounds.width - base.x) / base.width).ceil() as i32;
    (first..=last)
        .map(|offset| Rectangle {
            x: base.x + offset as f32 * base.width,
            ..base
        })
        .filter(|rect| rect.x < bounds.width && rect.x + rect.width > 0.0)
        .take(3)
        .collect()
}

#[derive(Debug, Clone, Copy)]
struct MapBackdrop {
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    light: bool,
}

impl shader::Program<Message> for MapBackdrop {
    type State = ();
    type Primitive = MapPrimitive;

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: mouse::Cursor,
        bounds: Rectangle,
    ) -> Self::Primitive {
        let local = Rectangle::with_size(bounds.size());
        let rects = wrapped_map_rects_for(local, self.zoom, self.pan_x, self.pan_y);
        let mut transforms = [[0.0; 4]; 3];
        for (target, rect) in transforms.iter_mut().zip(rects.iter()) {
            *target = [
                rect.width / MAP_WIDTH,
                bounds.x + rect.x,
                bounds.y + rect.y,
                0.0,
            ];
        }
        MapPrimitive {
            light: self.light,
            transforms,
            instances: rects.len() as u32,
        }
    }
}

#[derive(Debug)]
struct MapPrimitive {
    light: bool,
    transforms: [[f32; 4]; 3],
    instances: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MapUniforms {
    viewport: [f32; 2],
    _padding: [f32; 2],
    transforms: [[f32; 4]; 3],
}

#[derive(Debug)]
struct MapPipeline {
    pipeline: shader::wgpu::RenderPipeline,
    bind_group: shader::wgpu::BindGroup,
    uniform_buffer: shader::wgpu::Buffer,
    vertex_buffer: shader::wgpu::Buffer,
    index_buffer: shader::wgpu::Buffer,
    index_count: u32,
    light: bool,
}

impl MapPipeline {
    fn new(
        device: &shader::wgpu::Device,
        format: shader::wgpu::TextureFormat,
        light: bool,
    ) -> Self {
        use shader::wgpu::util::DeviceExt as _;

        let bind_group_layout =
            device.create_bind_group_layout(&shader::wgpu::BindGroupLayoutDescriptor {
                label: Some("av33.map.bind-group-layout"),
                entries: &[shader::wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: shader::wgpu::ShaderStages::VERTEX,
                    ty: shader::wgpu::BindingType::Buffer {
                        ty: shader::wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
        let uniform_buffer = device.create_buffer(&shader::wgpu::BufferDescriptor {
            label: Some("av33.map.uniforms"),
            size: std::mem::size_of::<MapUniforms>() as u64,
            usage: shader::wgpu::BufferUsages::UNIFORM | shader::wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&shader::wgpu::BindGroupDescriptor {
            label: Some("av33.map.bind-group"),
            layout: &bind_group_layout,
            entries: &[shader::wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });
        let shader = device.create_shader_module(shader::wgpu::ShaderModuleDescriptor {
            label: Some("av33.map.shader"),
            source: shader::wgpu::ShaderSource::Wgsl(MAP_SHADER.into()),
        });
        let pipeline_layout =
            device.create_pipeline_layout(&shader::wgpu::PipelineLayoutDescriptor {
                label: Some("av33.map.pipeline-layout"),
                bind_group_layouts: &[&bind_group_layout],
                push_constant_ranges: &[],
            });
        let pipeline = device.create_render_pipeline(&shader::wgpu::RenderPipelineDescriptor {
            label: Some("av33.map.pipeline"),
            layout: Some(&pipeline_layout),
            vertex: shader::wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[shader::wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<graphics_mesh::SolidVertex2D>() as u64,
                    step_mode: shader::wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        shader::wgpu::VertexAttribute {
                            format: shader::wgpu::VertexFormat::Float32x2,
                            offset: 0,
                            shader_location: 0,
                        },
                        shader::wgpu::VertexAttribute {
                            format: shader::wgpu::VertexFormat::Float32x4,
                            offset: 8,
                            shader_location: 1,
                        },
                    ],
                }],
            },
            fragment: Some(shader::wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(shader::wgpu::ColorTargetState {
                    format,
                    blend: Some(shader::wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: shader::wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: shader::wgpu::PrimitiveState {
                topology: shader::wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: shader::wgpu::MultisampleState::default(),
            multiview: None,
        });
        let geometry = map_cpu_geometry(light);
        let vertex_buffer = device.create_buffer_init(&shader::wgpu::util::BufferInitDescriptor {
            label: Some("av33.map.vertices"),
            contents: bytemuck::cast_slice(&geometry.vertices),
            usage: shader::wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&shader::wgpu::util::BufferInitDescriptor {
            label: Some("av33.map.indices"),
            contents: bytemuck::cast_slice(&geometry.indices),
            usage: shader::wgpu::BufferUsages::INDEX,
        });
        Self {
            pipeline,
            bind_group,
            uniform_buffer,
            vertex_buffer,
            index_buffer,
            index_count: geometry.indices.len() as u32,
            light,
        }
    }

    fn set_geometry(&mut self, device: &shader::wgpu::Device, light: bool) {
        use shader::wgpu::util::DeviceExt as _;

        let geometry = map_cpu_geometry(light);
        self.vertex_buffer = device.create_buffer_init(&shader::wgpu::util::BufferInitDescriptor {
            label: Some("av33.map.vertices"),
            contents: bytemuck::cast_slice(&geometry.vertices),
            usage: shader::wgpu::BufferUsages::VERTEX,
        });
        self.index_buffer = device.create_buffer_init(&shader::wgpu::util::BufferInitDescriptor {
            label: Some("av33.map.indices"),
            contents: bytemuck::cast_slice(&geometry.indices),
            usage: shader::wgpu::BufferUsages::INDEX,
        });
        self.index_count = geometry.indices.len() as u32;
        self.light = light;
    }
}

impl shader::Primitive for MapPrimitive {
    fn prepare(
        &self,
        device: &shader::wgpu::Device,
        queue: &shader::wgpu::Queue,
        format: shader::wgpu::TextureFormat,
        storage: &mut shader::Storage,
        _bounds: &Rectangle,
        viewport: &shader::Viewport,
    ) {
        if !storage.has::<MapPipeline>() {
            storage.store(MapPipeline::new(device, format, self.light));
        }
        let pipeline = storage
            .get_mut::<MapPipeline>()
            .expect("map pipeline must exist");
        if pipeline.light != self.light {
            pipeline.set_geometry(device, self.light);
        }
        let viewport = viewport.logical_size();
        let uniforms = MapUniforms {
            viewport: [viewport.width, viewport.height],
            _padding: [0.0; 2],
            transforms: self.transforms,
        };
        queue.write_buffer(&pipeline.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
    }

    fn render(
        &self,
        encoder: &mut shader::wgpu::CommandEncoder,
        storage: &shader::Storage,
        target: &shader::wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        if self.instances == 0 || clip_bounds.width == 0 || clip_bounds.height == 0 {
            return;
        }
        let Some(pipeline) = storage.get::<MapPipeline>() else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&shader::wgpu::RenderPassDescriptor {
            label: Some("av33.map.render-pass"),
            color_attachments: &[Some(shader::wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: shader::wgpu::Operations {
                    load: shader::wgpu::LoadOp::Load,
                    store: shader::wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_scissor_rect(
            clip_bounds.x,
            clip_bounds.y,
            clip_bounds.width,
            clip_bounds.height,
        );
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &pipeline.bind_group, &[]);
        pass.set_vertex_buffer(0, pipeline.vertex_buffer.slice(..));
        pass.set_index_buffer(
            pipeline.index_buffer.slice(..),
            shader::wgpu::IndexFormat::Uint32,
        );
        pass.draw_indexed(0..pipeline.index_count, 0, 0..self.instances);
    }
}

const MAP_SHADER: &str = r#"
struct Uniforms {
    viewport: vec2<f32>,
    padding: vec2<f32>,
    transforms: array<vec4<f32>, 3>,
};

@group(0) @binding(0)
var<uniform> uniforms: Uniforms;

struct VertexInput {
    @location(0) position: vec2<f32>,
    @location(1) color: vec4<f32>,
    @builtin(instance_index) instance: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    let transform = uniforms.transforms[input.instance];
    let pixel = input.position * transform.x + transform.yz;
    var output: VertexOutput;
    output.position = vec4<f32>(
        pixel.x / uniforms.viewport.x * 2.0 - 1.0,
        1.0 - pixel.y / uniforms.viewport.y * 2.0,
        0.0,
        1.0
    );
    output.color = input.color;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return input.color;
}
"#;

#[derive(Debug)]
struct MapCpuGeometry {
    vertices: Vec<graphics_mesh::SolidVertex2D>,
    indices: Vec<u32>,
}

fn map_cpu_geometry(light: bool) -> &'static MapCpuGeometry {
    static LIGHT: OnceLock<MapCpuGeometry> = OnceLock::new();
    static DARK: OnceLock<MapCpuGeometry> = OnceLock::new();
    let slot = if light { &LIGHT } else { &DARK };
    slot.get_or_init(|| build_map_cpu_geometry(light))
}

struct SolidVertexBuilder(graphics_color::Packed);

impl lyon::tessellation::FillVertexConstructor<graphics_mesh::SolidVertex2D>
    for SolidVertexBuilder
{
    fn new_vertex(
        &mut self,
        vertex: lyon::tessellation::FillVertex<'_>,
    ) -> graphics_mesh::SolidVertex2D {
        let position = vertex.position();
        graphics_mesh::SolidVertex2D {
            position: [position.x, position.y],
            color: self.0,
        }
    }
}

impl lyon::tessellation::StrokeVertexConstructor<graphics_mesh::SolidVertex2D>
    for SolidVertexBuilder
{
    fn new_vertex(
        &mut self,
        vertex: lyon::tessellation::StrokeVertex<'_, '_>,
    ) -> graphics_mesh::SolidVertex2D {
        let position = vertex.position();
        graphics_mesh::SolidVertex2D {
            position: [position.x, position.y],
            color: self.0,
        }
    }
}

fn tessellate_nautical_placement(
    placement: &NauticalPlacement,
    glyphs: &[NauticalGlyph],
    fills: &mut lyon::tessellation::FillTessellator,
    strokes: &mut lyon::tessellation::StrokeTessellator,
    buffers: &mut lyon::tessellation::VertexBuffers<graphics_mesh::SolidVertex2D, u32>,
    ink: Color,
) {
    use lyon::tessellation::{BuffersBuilder, FillOptions, FillRule, StrokeOptions};

    let Some(glyph) = glyphs.get(placement.glyph) else {
        return;
    };
    let Some((source_width, source_height)) = NAUTICAL_SIZES.get(placement.glyph) else {
        return;
    };
    let scale = placement.width / source_width.max(1.0);
    let ink = if matches!(placement.glyph, 0 | 7 | 8 | 9) {
        Color::from_rgb8(92, 74, 48)
    } else {
        ink
    };
    let height = source_height * scale;
    let x = placement.x - placement.width / 2.0;
    let y = placement.y - height / 2.0;
    for source in &glyph.paths {
        let path = lyon_path_from_tiny_scaled(&source.path, x, y, scale, scale);
        if let Some(opacity) = source.fill_opacity {
            let color = Color {
                a: placement.opacity * opacity,
                ..ink
            };
            fills
                .tessellate_path(
                    &path,
                    &FillOptions::default().with_fill_rule(if source.even_odd {
                        FillRule::EvenOdd
                    } else {
                        FillRule::NonZero
                    }),
                    &mut BuffersBuilder::new(
                        buffers,
                        SolidVertexBuilder(graphics_color::pack(color)),
                    ),
                )
                .expect("nautical fill must tessellate");
        }
        if let Some(opacity) = source.stroke_opacity {
            let color = Color {
                a: placement.opacity * opacity,
                ..ink
            };
            strokes
                .tessellate_path(
                    &path,
                    &StrokeOptions::default().with_line_width(source.stroke_width * scale),
                    &mut BuffersBuilder::new(
                        buffers,
                        SolidVertexBuilder(graphics_color::pack(color)),
                    ),
                )
                .expect("nautical stroke must tessellate");
        }
    }
}

fn build_map_cpu_geometry(light: bool) -> MapCpuGeometry {
    use lyon::tessellation::{
        BuffersBuilder, FillOptions, FillRule, FillTessellator, StrokeOptions, StrokeTessellator,
        VertexBuffers,
    };

    let (land, border, fiber, ink) = if light {
        (
            Color::from_rgb8(205, 180, 119),
            Color::from_rgb8(68, 57, 40),
            Color::from_rgba8(72, 56, 31, 0.11),
            Color::from_rgb8(45, 42, 34),
        )
    } else {
        (
            Color::from_rgb8(190, 161, 98),
            Color::from_rgb8(55, 47, 35),
            Color::from_rgba8(72, 56, 31, 0.11),
            Color::from_rgb8(45, 42, 34),
        )
    };
    let countries = extract_country_paths(INDEX_HTML);
    let glyphs = load_nautical_glyphs();
    let mut buffers: VertexBuffers<graphics_mesh::SolidVertex2D, u32> = VertexBuffers::new();
    let mut fills = FillTessellator::new();
    let mut strokes = StrokeTessellator::new();

    // Waves cover the chart uniformly, then opaque land masks them out.
    for placement in ocean_wave_placements() {
        tessellate_nautical_placement(
            &placement,
            &glyphs,
            &mut fills,
            &mut strokes,
            &mut buffers,
            ink,
        );
    }

    for country in &countries {
        let path = lyon_path_from_tiny_scaled(&country.path, 0.0, 0.0, 1.0, 1.0);
        fills
            .tessellate_path(
                &path,
                &FillOptions::default().with_fill_rule(FillRule::EvenOdd),
                &mut BuffersBuilder::new(
                    &mut buffers,
                    SolidVertexBuilder(graphics_color::pack(land)),
                ),
            )
            .expect("country fill must tessellate");
    }

    for index in 0..190_u32 {
        let x = ((index * 73 + 19) % 997) as f32;
        let y = ((index * 47 + 31) % 421) as f32;
        let length = 3.0 + ((index * 17) % 9) as f32;
        let dy = (index % 3) as f32 - 1.0;
        let mut builder = lyon::path::Path::builder();
        builder.begin(lyon::math::point(x, y));
        builder.line_to(lyon::math::point(x + length, y + dy));
        builder.end(false);
        strokes
            .tessellate_path(
                &builder.build(),
                &StrokeOptions::default().with_line_width(0.42),
                &mut BuffersBuilder::new(
                    &mut buffers,
                    SolidVertexBuilder(graphics_color::pack(fiber)),
                ),
            )
            .expect("paper fiber must tessellate");
    }

    for country in &countries {
        let path = lyon_path_from_tiny_scaled(&country.path, 0.0, 0.0, 1.0, 1.0);
        strokes
            .tessellate_path(
                &path,
                &StrokeOptions::default().with_line_width(0.58),
                &mut BuffersBuilder::new(
                    &mut buffers,
                    SolidVertexBuilder(graphics_color::pack(border)),
                ),
            )
            .expect("country border must tessellate");
    }

    for placement in NAUTICAL_PLACEMENTS.iter().take(NAUTICAL_FEATURE_COUNT) {
        if nautical_placement_is_open_water(placement, &countries) {
            tessellate_nautical_placement(
                placement,
                &glyphs,
                &mut fills,
                &mut strokes,
                &mut buffers,
                ink,
            );
        }
    }

    MapCpuGeometry {
        vertices: buffers.vertices,
        indices: buffers.indices,
    }
}

fn lyon_path_from_tiny_scaled(
    source: &TinyPath,
    x: f32,
    y: f32,
    scale_x: f32,
    scale_y: f32,
) -> lyon::path::Path {
    let point = |source: tiny_skia::Point| {
        lyon::math::point(x + source.x * scale_x, y + source.y * scale_y)
    };
    let mut builder = lyon::path::Path::builder().with_svg();
    for segment in source.segments() {
        match segment {
            PathSegment::MoveTo(source) => {
                builder.move_to(point(source));
            }
            PathSegment::LineTo(source) => {
                builder.line_to(point(source));
            }
            PathSegment::QuadTo(control, source) => {
                builder.quadratic_bezier_to(point(control), point(source));
            }
            PathSegment::CubicTo(control_a, control_b, source) => {
                builder.cubic_bezier_to(point(control_a), point(control_b), point(source));
            }
            PathSegment::Close => {
                builder.close();
            }
        }
    }
    builder.build()
}

#[derive(Clone)]
struct VectorMap {
    servers: Vec<ServerItem>,
    selected_id: String,
    hover_id: Option<String>,
    drawer_open: bool,
    dragging: bool,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    country_paths: Arc<Vec<CountryPath>>,
    nautical_glyphs: Arc<Vec<NauticalGlyph>>,
}

impl VectorMap {
    fn from_state(state: &Av33) -> Self {
        Self {
            servers: state.servers.clone(),
            selected_id: state.selected_server_id.clone(),
            hover_id: state.map_hover.clone(),
            drawer_open: state.drawer_open,
            dragging: state.map_drag.is_some(),
            zoom: state.map_zoom,
            pan_x: state.map_pan_x,
            pan_y: state.map_pan_y,
            country_paths: state.country_paths.clone(),
            nautical_glyphs: state.nautical_glyphs.clone(),
        }
    }

    fn wrapped_map_rects(&self, bounds: Rectangle) -> Vec<Rectangle> {
        wrapped_map_rects_for(bounds, self.zoom, self.pan_x, self.pan_y)
    }

    fn server_point(&self, server: &ServerItem, rect: Rectangle) -> Point {
        let x = (((server.lon.clamp(-180.0, 180.0) + 180.0) / 360.0) as f32) * rect.width + rect.x;
        let y = (((90.0 - server.lat.clamp(-90.0, 90.0)) / 180.0) as f32)
            * (MAP_PROJECTED_HEIGHT / MAP_WIDTH)
            * rect.width
            + rect.y;
        Point::new(x, y.min(rect.y + rect.height))
    }

    fn hit_server(&self, position: Point, bounds: Rectangle) -> Option<String> {
        self.wrapped_map_rects(bounds).iter().find_map(|rect| {
            self.servers.iter().find_map(|server| {
                let point = self.server_point(server, *rect);
                let dx = point.x - position.x;
                let dy = point.y - position.y;
                if (dx * dx + dy * dy).sqrt() <= 16.0 {
                    Some(server.id.clone())
                } else {
                    None
                }
            })
        })
    }

    fn country_at(&self, position: Point, bounds: Rectangle) -> Option<String> {
        self.wrapped_map_rects(bounds).iter().find_map(|rect| {
            if position.x < rect.x
                || position.y < rect.y
                || position.x > rect.x + rect.width
                || position.y > rect.y + rect.height
            {
                return None;
            }
            let svg_x = (position.x - rect.x) / rect.width * MAP_WIDTH;
            let svg_y = (position.y - rect.y) / rect.height * MAP_VISIBLE_HEIGHT;
            self.country_paths
                .iter()
                .filter(|country| {
                    rect_contains(country.bounds, svg_x, svg_y)
                        && point_in_country(country, svg_x, svg_y)
                })
                .min_by(|a, b| {
                    let area_a = a.bounds.width() * a.bounds.height();
                    let area_b = b.bounds.width() * b.bounds.height();
                    area_a
                        .partial_cmp(&area_b)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|country| country.name.clone())
        })
    }

    fn hovered_country(&self) -> Option<&CountryPath> {
        let name = self.hover_id.as_deref()?;
        if self.servers.iter().any(|server| server.id == name) {
            return None;
        }
        self.country_paths
            .iter()
            .find(|country| country.name == name)
    }
}

#[derive(Default)]
struct VectorMapState {
    chrome: canvas::Cache<Renderer>,
}

impl Widget<Message, Theme, Renderer> for VectorMap {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<VectorMapState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(VectorMapState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fill)
    }

    fn on_event(
        &mut self,
        _tree: &mut Tree,
        event: iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) -> event::Status {
        let bounds = layout.bounds();
        let Some(position) = cursor.position_in(bounds) else {
            if self.hover_id.is_some() {
                shell.publish(Message::MapHover(None));
            }
            return event::Status::Ignored;
        };

        // The drawer is an opaque overlay over the left side of the map. Keep
        // the map interactive everywhere else, but do not let hover/drag/zoom
        // events leak through the panel itself.
        if self.drawer_open && position.x <= DRAWER_HIT_WIDTH {
            if self.hover_id.is_some() {
                shell.publish(Message::MapHover(None));
            }
            return event::Status::Captured;
        }

        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(id) = self.hit_server(position, bounds) {
                    shell.publish(Message::ServerPicked(id));
                } else {
                    shell.publish(Message::MapPressed(position));
                }
                event::Status::Captured
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                shell.publish(Message::MapReleased);
                event::Status::Captured
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if self.dragging {
                    shell.publish(Message::MapMoved(position));
                    event::Status::Captured
                } else {
                    let hover = self
                        .hit_server(position, bounds)
                        .or_else(|| self.country_at(position, bounds));
                    if hover != self.hover_id {
                        shell.publish(Message::MapHover(hover));
                    }
                    event::Status::Ignored
                }
            }
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                shell.publish(Message::MapScrolled {
                    delta,
                    cursor: position,
                    viewport: bounds.size(),
                });
                event::Status::Captured
            }
            _ => event::Status::Ignored,
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if bounds.width < 1.0 || bounds.height < 1.0 {
            return;
        }

        let state = tree.state.downcast_ref::<VectorMapState>();
        let map_rects = self.wrapped_map_rects(bounds);
        let hovered_country = self.hovered_country();
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let chrome = state.chrome.draw(renderer, bounds.size(), |frame| {
            draw_atlas_frame(frame, bounds.size(), &self.nautical_glyphs);
        });

        let cursor_position = cursor.position_in(bounds);
        let mut server_tooltip: Option<(f32, Point, String)> = None;
        for map_rect in &map_rects {
            if let Some(country) = hovered_country {
                draw_country_highlight(&mut frame, country, *map_rect);
            }
            for server in &self.servers {
                let point = self.server_point(server, *map_rect);
                if point.x < -24.0
                    || point.x > bounds.width + 24.0
                    || point.y < -24.0
                    || point.y > bounds.height + 24.0
                {
                    continue;
                }
                let hovered = self.hover_id.as_deref() == Some(server.id.as_str());
                draw_server_marker(
                    &mut frame,
                    point,
                    server.id == self.selected_id,
                    hovered,
                    server.up,
                );
                if hovered {
                    let distance = cursor_position
                        .map(|cursor| {
                            let dx = point.x - cursor.x;
                            let dy = point.y - cursor.y;
                            (dx * dx + dy * dy).sqrt()
                        })
                        .unwrap_or(f32::MAX);
                    if server_tooltip
                        .as_ref()
                        .is_none_or(|(best, _, _)| distance < *best)
                    {
                        server_tooltip = Some((
                            distance,
                            Point::new(point.x + 13.0, point.y + 13.0),
                            format!("{} - {}, {}", server.name, server.city, server.country),
                        ));
                    }
                }
            }
        }

        if let Some((_, position, label)) = server_tooltip {
            draw_tooltip(&mut frame, position, &label);
        } else if let (Some(label), Some(cursor_position)) =
            (self.hover_id.as_deref(), cursor_position)
        {
            if !self.servers.iter().any(|server| server.id == label) {
                draw_tooltip(
                    &mut frame,
                    Point::new(cursor_position.x + 13.0, cursor_position.y + 13.0),
                    &country_display_name(label),
                );
            }
        }

        let interactive = frame.into_geometry();
        renderer.with_layer(bounds, |renderer| {
            renderer.with_translation(Vector::new(bounds.x, bounds.y), |renderer| {
                renderer.draw_geometry(interactive);
            });
        });
        renderer.with_layer(bounds, |renderer| {
            renderer.with_translation(Vector::new(bounds.x, bounds.y), |renderer| {
                renderer.draw_geometry(chrome);
            });
        });
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        mouse::Interaction::default()
    }
}

fn canvas_path_from_tiny_scaled(
    path: &TinyPath,
    x: f32,
    y: f32,
    scale_x: f32,
    scale_y: f32,
) -> canvas::Path {
    let point =
        |source: tiny_skia::Point| Point::new(x + source.x * scale_x, y + source.y * scale_y);
    canvas::Path::new(|builder| {
        for segment in path.segments() {
            match segment {
                PathSegment::MoveTo(source) => builder.move_to(point(source)),
                PathSegment::LineTo(source) => builder.line_to(point(source)),
                PathSegment::QuadTo(control, source) => {
                    builder.quadratic_curve_to(point(control), point(source))
                }
                PathSegment::CubicTo(control_a, control_b, point) => builder.bezier_curve_to(
                    Point::new(x + control_a.x * scale_x, y + control_a.y * scale_y),
                    Point::new(x + control_b.x * scale_x, y + control_b.y * scale_y),
                    Point::new(x + point.x * scale_x, y + point.y * scale_y),
                ),
                PathSegment::Close => builder.close(),
            }
        }
    })
}

fn draw_country_highlight(
    frame: &mut canvas::Frame<Renderer>,
    country: &CountryPath,
    map_rect: Rectangle,
) {
    let path = canvas_path_from_tiny_scaled(
        &country.path,
        map_rect.x,
        map_rect.y,
        map_rect.width / MAP_WIDTH,
        map_rect.height / MAP_VISIBLE_HEIGHT,
    );
    frame.fill(
        &path,
        canvas::Fill {
            style: canvas::Style::Solid(Color::from_rgba8(163, 70, 42, 0.28)),
            rule: canvas::fill::Rule::EvenOdd,
        },
    );
    frame.stroke(
        &path,
        canvas::Stroke::default()
            .with_width(1.35)
            .with_color(Color::from_rgb8(142, 58, 35)),
    );
}

fn draw_server_marker(
    frame: &mut canvas::Frame<Renderer>,
    point: Point,
    selected: bool,
    hovered: bool,
    up: Option<bool>,
) {
    let active = selected || hovered;
    let color = if up == Some(false) {
        Color::from_rgb8(191, 65, 72)
    } else {
        Color::from_rgb8(46, 154, 105)
    };
    let halo = canvas::Path::circle(point, if active { 14.0 } else { 10.0 });
    frame.fill(&halo, Color { a: 0.22, ..color });

    let ring = canvas::Path::circle(point, if active { 6.2 } else { 4.8 });
    frame.fill(&ring, color);
    frame.stroke(
        &ring,
        canvas::Stroke::default()
            .with_width(if active { 1.7 } else { 1.1 })
            .with_color(Color::from_rgb8(255, 248, 231)),
    );

    let dot = canvas::Path::circle(point, if active { 3.0 } else { 2.3 });
    frame.fill(&dot, Color::from_rgb8(255, 248, 231));
}

fn draw_atlas_frame(frame: &mut canvas::Frame<Renderer>, size: Size, glyphs: &[NauticalGlyph]) {
    if size.width < 180.0 || size.height < 160.0 {
        return;
    }
    let ink = Color::from_rgba8(54, 45, 31, 0.74);
    for (inset, width) in [(7.0, 1.45), (11.0, 0.62)] {
        let border = canvas::Path::rectangle(
            Point::new(inset, inset),
            Size::new(size.width - inset * 2.0, size.height - inset * 2.0),
        );
        frame.stroke(
            &border,
            canvas::Stroke::default().with_width(width).with_color(ink),
        );
    }

    let Some(corner) = glyphs.get(5) else {
        return;
    };
    let width = (size.width.min(size.height) * 0.14).clamp(55.0, 88.0);
    let scale = width / corner.width.max(1.0);
    let margin = 9.0;
    let placements = [
        (margin, margin, scale, scale),
        (size.width - margin, margin, -scale, scale),
        (margin, size.height - margin, scale, -scale),
        (size.width - margin, size.height - margin, -scale, -scale),
    ];
    for (x, y, scale_x, scale_y) in placements {
        for source in &corner.paths {
            let path = canvas_path_from_tiny_scaled(&source.path, x, y, scale_x, scale_y);
            frame.fill(
                &path,
                canvas::Fill {
                    style: canvas::Style::Solid(ink),
                    rule: canvas::fill::Rule::EvenOdd,
                },
            );
        }
    }
}

fn country_display_name(name: &str) -> String {
    match name {
        "Canada" => "Canada (51-й штат США)".to_string(),
        "Taiwan" => "Taiwan (China)".to_string(),
        other => other.to_string(),
    }
}

fn draw_tooltip(frame: &mut canvas::Frame<Renderer>, position: Point, label: &str) {
    let width = (label.len() as f32 * 7.2).clamp(140.0, 290.0);
    let rect = canvas::Path::rectangle(position, Size::new(width, 32.0));
    frame.fill(&rect, Color::from_rgba8(29, 40, 36, 0.97));
    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_width(1.0)
            .with_color(Color::from_rgb8(185, 132, 64)),
    );
    frame.fill_text(canvas::Text {
        content: label.to_string(),
        position: Point::new(position.x + 10.0, position.y + 8.0),
        color: Color::from_rgb8(245, 234, 208),
        size: Pixels(13.0),
        line_height: LineHeight::Relative(1.1),
        font: iced::Font::default(),
        horizontal_alignment: alignment::Horizontal::Left,
        vertical_alignment: alignment::Vertical::Top,
        shaping: Shaping::Basic,
    });
}

fn extract_country_paths(html: &str) -> Vec<CountryPath> {
    let Some(start) = html.find("<svg class=\"world-map\"") else {
        return Vec::new();
    };
    let Some(end) = html[start..].find("</svg>") else {
        return Vec::new();
    };
    let svg = &html[start..start + end + "</svg>".len()];
    let mut countries = Vec::new();
    let mut rest = svg;
    while let Some(path_start_rel) = rest.find("<path") {
        rest = &rest[path_start_rel..];
        let Some(path_end_rel) = rest.find('>') else {
            break;
        };
        let tag = &rest[..path_end_rel + 1];
        let label = attr_value(tag, "aria-label");
        let data = attr_value(tag, "d");
        if let (Some(name), Some(data)) = (label, data) {
            if name != "Antarctica" {
                if let Some((path, rings)) = parse_svg_path(&data) {
                    countries.push(CountryPath {
                        name,
                        bounds: path.bounds(),
                        path,
                        rings,
                    });
                }
            }
        }
        rest = &rest[path_end_rel + 1..];
    }
    countries
}

fn load_nautical_glyphs() -> Vec<NauticalGlyph> {
    NAUTICAL_SVGS
        .into_iter()
        .zip(NAUTICAL_SIZES)
        .map(|(source, (width, _height))| NauticalGlyph {
            paths: extract_nautical_paths(source),
            width,
        })
        .collect()
}

fn extract_nautical_paths(svg: &str) -> Vec<NauticalPath> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default())
        .expect("embedded nautical SVG must parse");
    let mut paths = Vec::new();
    collect_nautical_paths(tree.root(), &mut paths);
    paths
}

fn collect_nautical_paths(group: &usvg::Group, output: &mut Vec<NauticalPath>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => collect_nautical_paths(group, output),
            usvg::Node::Path(path) => {
                if !path.is_visible() {
                    continue;
                }
                let Some(data) = path.data().clone().transform(path.abs_transform()) else {
                    continue;
                };
                let fill_opacity = path.fill().map(|fill| fill.opacity().get());
                let stroke_opacity = path.stroke().map(|stroke| stroke.opacity().get());
                let stroke_width = path
                    .stroke()
                    .map(|stroke| stroke.width().get())
                    .unwrap_or_default();
                let even_odd = path
                    .fill()
                    .is_some_and(|fill| fill.rule() == usvg::FillRule::EvenOdd);
                output.push(NauticalPath {
                    path: data,
                    fill_opacity,
                    stroke_opacity,
                    stroke_width,
                    even_odd,
                });
            }
            _ => {}
        }
    }
}

fn attr_value(tag: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = tag[start..].find('"')?;
    Some(tag[start..start + end].to_string())
}

fn parse_svg_path(data: &str) -> Option<(TinyPath, CountryRings)> {
    let mut builder = TinyPathBuilder::new();
    let mut rings = Vec::new();
    let mut ring: Vec<(f32, f32)> = Vec::new();
    let mut current = (0.0_f32, 0.0_f32);
    let mut start = (0.0_f32, 0.0_f32);
    for segment in svgtypes::SimplifyingPathParser::from(data) {
        match segment.ok()? {
            svgtypes::SimplePathSegment::MoveTo { x, y } => {
                finish_ring(&mut rings, &mut ring);
                current = (x as f32, y as f32);
                start = current;
                ring.push(current);
                builder.move_to(current.0, current.1);
            }
            svgtypes::SimplePathSegment::LineTo { x, y } => {
                current = (x as f32, y as f32);
                ring.push(current);
                builder.line_to(current.0, current.1);
            }
            svgtypes::SimplePathSegment::Quadratic { x1, y1, x, y } => {
                let control = (x1 as f32, y1 as f32);
                let end = (x as f32, y as f32);
                for step in 1..=8 {
                    let t = step as f32 / 8.0;
                    ring.push(quad_point(current, control, end, t));
                }
                builder.quad_to(control.0, control.1, end.0, end.1);
                current = end;
            }
            svgtypes::SimplePathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                let control_a = (x1 as f32, y1 as f32);
                let control_b = (x2 as f32, y2 as f32);
                let end = (x as f32, y as f32);
                for step in 1..=12 {
                    let t = step as f32 / 12.0;
                    ring.push(cubic_point(current, control_a, control_b, end, t));
                }
                builder.cubic_to(
                    control_a.0,
                    control_a.1,
                    control_b.0,
                    control_b.1,
                    end.0,
                    end.1,
                );
                current = end;
            }
            svgtypes::SimplePathSegment::ClosePath => {
                builder.close();
                if !same_point(current, start) {
                    ring.push(start);
                }
                finish_ring(&mut rings, &mut ring);
                current = start;
            }
        }
    }
    finish_ring(&mut rings, &mut ring);
    builder.finish().map(|path| (path, rings))
}

fn finish_ring(rings: &mut Vec<Vec<(f32, f32)>>, ring: &mut Vec<(f32, f32)>) {
    if ring.len() > 2 {
        rings.push(std::mem::take(ring));
    } else {
        ring.clear();
    }
}

fn same_point(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
}

fn quad_point(start: (f32, f32), control: (f32, f32), end: (f32, f32), t: f32) -> (f32, f32) {
    let mt = 1.0 - t;
    (
        mt * mt * start.0 + 2.0 * mt * t * control.0 + t * t * end.0,
        mt * mt * start.1 + 2.0 * mt * t * control.1 + t * t * end.1,
    )
}

fn cubic_point(
    start: (f32, f32),
    control_a: (f32, f32),
    control_b: (f32, f32),
    end: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let mt = 1.0 - t;
    (
        mt * mt * mt * start.0
            + 3.0 * mt * mt * t * control_a.0
            + 3.0 * mt * t * t * control_b.0
            + t * t * t * end.0,
        mt * mt * mt * start.1
            + 3.0 * mt * mt * t * control_a.1
            + 3.0 * mt * t * t * control_b.1
            + t * t * t * end.1,
    )
}

fn point_in_country(country: &CountryPath, x: f32, y: f32) -> bool {
    let mut inside = false;
    for ring in &country.rings {
        if point_in_ring(ring, x, y) {
            inside = !inside;
        }
    }
    inside
}

fn point_in_ring(ring: &[(f32, f32)], x: f32, y: f32) -> bool {
    if ring.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut previous = ring[ring.len() - 1];
    for &current in ring {
        let crosses = (current.1 > y) != (previous.1 > y);
        if crosses {
            let intersection_x =
                (previous.0 - current.0) * (y - current.1) / (previous.1 - current.1) + current.0;
            if x < intersection_x {
                inside = !inside;
            }
        }
        previous = current;
    }
    inside
}

fn rect_contains(rect: tiny_skia::Rect, x: f32, y: f32) -> bool {
    x >= rect.left() && x <= rect.right() && y >= rect.top() && y <= rect.bottom()
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn empty_invite_accepts_first_clipboard_value() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            let _ = update(
                &mut state,
                Message::PasteInvite(Some("\r\nAV33-TEST-TEST-TEST-TEST-TEST-TEST\n".to_string())),
            );
            assert_eq!(state.invite_key, "AV33-TEST-TEST-TEST-TEST-TEST-TEST");
        });
    }

    #[test]
    fn technical_probe_errors_are_hidden_from_user_status() {
        assert_eq!(
            human_server_error("error sending request for url (http://127.0.0.1:4937/api/server/metrics?host=87.58.213.64&agent_url=http%3A%2F%2F87.58.213.64%3A4833)"),
            "Checking server status"
        );
        assert_eq!(
            human_server_error(
                "context deadline exceeded (Client.Timeout exceeded while awaiting headers)"
            ),
            "Agent unavailable"
        );
    }

    #[test]
    fn background_ping_result_updates_unselected_server() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.selected_server_id = "av33-primary".to_string();
            let _ = update(
                &mut state,
                Message::PingFinished("av33-helsinki".to_string(), Ok(42)),
            );

            let helsinki = state
                .servers
                .iter()
                .find(|server| server.id == "av33-helsinki")
                .expect("default Helsinki server");
            assert_eq!(helsinki.ping_ms, Some(42));
            assert_eq!(helsinki.up, Some(true));
        });
    }

    #[test]
    fn server_requires_two_consecutive_probe_failures_before_marking_down() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.servers[0].up = Some(true);
            state.servers[0].ping_ms = Some(50);
            let id = state.servers[0].id.clone();
            let _ = update(
                &mut state,
                Message::PingFinished(id.clone(), Err("timeout".into())),
            );
            assert_eq!(state.servers[0].up, Some(true));
            assert_eq!(state.servers[0].ping_ms, Some(50));
            let _ = update(&mut state, Message::PingFinished(id, Err("timeout".into())));
            assert_eq!(state.servers[0].up, Some(false));
            assert_eq!(state.servers[0].ping_ms, None);
        });
    }

    #[test]
    fn selecting_server_preserves_all_ping_results() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.servers[0].ping_ms = Some(38);
            state.servers[1].ping_ms = Some(29);

            let _ = update(
                &mut state,
                Message::ServerPicked("av33-helsinki".to_string()),
            );

            assert_eq!(state.servers[0].ping_ms, Some(38));
            assert_eq!(state.servers[1].ping_ms, Some(29));
        });
    }

    #[test]
    fn legacy_vless_443_profile_is_detected_before_connect() {
        let profile = json!({
            "id": "vless-reality",
            "uri": "vless://uuid@example.com:443?security=reality&type=tcp"
        });
        assert!(profile_uses_legacy_vless_port(&profile));

        let current = json!({
            "id": "vless-reality",
            "uri": "vless://uuid@example.com:2053?security=reality&type=tcp"
        });
        assert!(!profile_uses_legacy_vless_port(&current));
    }

    #[test]
    fn point_in_country_uses_actual_path_not_only_bounds() {
        let (path, rings) =
            parse_svg_path("M 0 0 L 10 0 L 0 10 Z").expect("triangle path should parse");
        let country = CountryPath {
            name: "Triangle".to_string(),
            bounds: path.bounds(),
            path,
            rings,
        };

        assert!(rect_contains(country.bounds, 8.0, 8.0));
        assert!(!point_in_country(&country, 8.0, 8.0));
        assert!(point_in_country(&country, 2.0, 2.0));
    }

    #[test]
    fn country_aliases_are_kept_as_text_only() {
        assert_eq!(country_display_name("Canada"), "Canada (51-й штат США)");
        assert_eq!(country_display_name("Taiwan"), "Taiwan (China)");
    }

    #[test]
    fn nautical_svg_assets_parse_into_canvas_paths() {
        let glyphs = load_nautical_glyphs();
        assert_eq!(glyphs.len(), NAUTICAL_SVGS.len());
        assert!(glyphs.iter().all(|glyph| !glyph.paths.is_empty()));
        assert!(NAUTICAL_PLACEMENTS
            .iter()
            .all(|placement| placement.glyph < glyphs.len()));
        let waves = ocean_wave_placements();
        assert!(
            waves.len() >= 250 && waves.iter().all(|placement| placement.glyph == 6),
            "the sea chart should have a uniform wave field"
        );
        assert!(
            [0, 7, 8, 9].into_iter().all(|glyph| {
                NAUTICAL_PLACEMENTS[..NAUTICAL_FEATURE_COUNT]
                    .iter()
                    .any(|placement| placement.glyph == glyph)
            }),
            "every ship silhouette should appear on the chart"
        );
        assert!(glyphs
            .iter()
            .flat_map(|glyph| glyph.paths.iter())
            .all(|path| { path.path.bounds().width() > 0.0 || path.path.bounds().height() > 0.0 }));
        assert!(
            glyphs[8].paths.len() >= 30,
            "the drakkar must remain a detailed engraved vector"
        );
        assert!(
            glyphs[7].paths.len() >= 30 && glyphs[9].paths.len() >= 30,
            "the knarr and merchant cog must remain detailed engraved vectors"
        );
        let countries = extract_country_paths(INDEX_HTML);
        let land_overlaps = NAUTICAL_PLACEMENTS[..NAUTICAL_FEATURE_COUNT]
            .iter()
            .enumerate()
            .filter_map(|(index, placement)| {
                (!nautical_placement_is_open_water(placement, &countries)).then_some(index)
            })
            .collect::<Vec<_>>();
        assert!(
            land_overlaps.is_empty(),
            "large nautical ornaments must stay completely in open water: {land_overlaps:?}"
        );
    }

    #[test]
    fn wrapped_map_covers_viewport_after_large_horizontal_pan() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.map_pan_x = 12_345.0;
            let map = VectorMap::from_state(&state);
            let bounds = Rectangle::with_size(Size::new(1160.0, 760.0));
            let rects = map.wrapped_map_rects(bounds);
            assert!(rects.iter().any(|rect| rect.x <= 0.0));
            assert!(rects.iter().any(|rect| rect.x + rect.width >= bounds.width));
            assert!(
                rects.len() <= 3,
                "only wrapped copies intersecting the viewport should be drawn"
            );
        });
    }

    #[test]
    fn saved_server_and_protocol_choices_are_sha256_hashed() {
        let session = SavedSession {
            key: String::new(),
            join: None,
            joins: vec![SavedJoin {
                server_id: "av33-primary".to_string(),
                join: test_join("av33-primary", 0),
                selected_protocol_id: Some("hysteria2".to_string()),
            }],
            selected_server_id: "av33-primary".to_string(),
            selected_protocol_id: Some("hysteria2".to_string()),
            split_mode: "all".to_string(),
            split_processes: Vec::new(),
            split_paths: Vec::new(),
        };
        let value = serde_json::to_value(session).expect("session should serialize");
        assert_eq!(value["selected_server_id"], choice_hash("av33-primary"));
        assert_eq!(value["selected_protocol_id"], choice_hash("hysteria2"));
        assert_eq!(value["joins"][0]["server_id"], choice_hash("av33-primary"));
    }

    #[test]
    fn server_joins_are_stored_per_real_server_profile() {
        let mut state = Av33::new();
        state.selected_protocol_id = Some("hysteria2".to_string());
        let join = test_join("av33-primary", 0);
        state.store_join_for_server("av33-primary", &join);
        state.store_join_for_server("av33-helsinki", &join);
        assert_eq!(state.joins.len(), state.servers.len());
        assert!(state
            .joins
            .iter()
            .any(|join| join.server_id == "av33-primary"));
        assert!(state
            .joins
            .iter()
            .any(|join| join.server_id == "av33-helsinki"));
    }

    #[test]
    fn ctrl_v_is_recognized_before_the_input_contains_text() {
        let key = keyboard::Key::Character("v".into());
        let physical = keyboard::key::Physical::Code(keyboard::key::Code::KeyV);
        assert!(is_paste_key(&key, physical, keyboard::Modifiers::COMMAND));
        assert!(!is_paste_key(&key, physical, keyboard::Modifiers::empty()));
    }

    #[test]
    fn ctrl_russian_m_uses_the_physical_v_key_for_paste() {
        let key = keyboard::Key::Character("м".into());
        let physical = keyboard::key::Physical::Code(keyboard::key::Code::KeyV);
        assert!(is_paste_key(&key, physical, keyboard::Modifiers::COMMAND));
    }

    #[test]
    fn portable_key_footer_round_trips_and_replaces_without_sidecar_state() {
        let mut executable = b"MZ-fake-portable-executable".to_vec();
        replace_embedded_key(&mut executable, "AV33-FIRST").expect("store first key");
        assert_eq!(
            embedded_key_from_bytes(&executable).as_deref(),
            Some("AV33-FIRST")
        );
        replace_embedded_key(&mut executable, "AV33-SECOND").expect("replace key");
        assert_eq!(
            embedded_key_from_bytes(&executable).as_deref(),
            Some("AV33-SECOND")
        );
        replace_embedded_key(&mut executable, "").expect("clear key");
        assert_eq!(executable, b"MZ-fake-portable-executable");
    }

    #[test]
    fn complete_invite_is_detected_for_automatic_exe_persistence() {
        assert!(is_complete_invite_key("AV33-TEST-TEST-TEST-TEST-TEST-TEST"));
        assert!(!is_complete_invite_key("AV33-TEST-TEST"));
    }

    #[test]
    fn zoom_keeps_the_same_map_point_under_the_cursor() {
        let viewport = Size::new(886.0, 760.0);
        let cursor = Point::new(233.0, 318.0);
        let before = map_rect_for(Rectangle::with_size(viewport), 1.0, 0.0, 0.0);
        let map_x = (cursor.x - before.x) / before.width;
        let map_y = (cursor.y - before.y) / before.height;
        let (zoom, pan_x, pan_y) = zoom_toward_cursor(1.0, 0.0, 0.0, 0.5, cursor, viewport);
        let after = map_rect_for(Rectangle::with_size(viewport), zoom, pan_x, pan_y);
        let projected = Point::new(
            after.x + map_x * after.width,
            after.y + map_y * after.height,
        );
        assert!((projected.x - cursor.x).abs() < 0.001);
        assert!((projected.y - cursor.y).abs() < 0.001);
    }

    #[test]
    fn zoom_animation_converges_without_moving_its_map_anchor() {
        let viewport = Size::new(886.0, 760.0);
        let cursor = Point::new(640.0, 280.0);
        let before = map_rect_for(Rectangle::with_size(viewport), 1.0, 0.0, 0.0);
        let map_x = (cursor.x - before.x) / before.width;
        let map_y = (cursor.y - before.y) / before.height;
        let (zoom, pan_x, pan_y) = zoom_toward_cursor_to(1.0, 1.34, 0.0, 0.0, cursor, viewport);
        let after = map_rect_for(Rectangle::with_size(viewport), zoom, pan_x, pan_y);
        assert!((after.x + map_x * after.width - cursor.x).abs() < 0.001);
        assert!((after.y + map_y * after.height - cursor.y).abs() < 0.001);
    }

    #[test]
    fn opening_drawer_clears_map_hover_and_marks_overlay_region() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.map_hover = Some("United Kingdom".to_string());
            let _ = update(&mut state, Message::ToggleDrawer);
            assert!(state.drawer_open);
            assert!(state.map_hover.is_none());
            assert!(VectorMap::from_state(&state).drawer_open);

            let _ = update(&mut state, Message::CloseDrawer);
            assert!(!state.drawer_open);
            assert!(!VectorMap::from_state(&state).drawer_open);
        });
    }

    #[test]
    fn extracted_countries_have_hit_test_rings_and_skip_antarctica() {
        let countries = extract_country_paths(INDEX_HTML);
        assert!(
            countries.iter().all(|country| country.name != "Antarctica"),
            "Antarctica should stay hidden from the desktop map"
        );
        assert!(
            countries.iter().any(|country| !country.rings.is_empty()),
            "country hover needs polygon rings for accurate hit testing"
        );
    }

    #[test]
    fn protocol_choice_is_remembered_per_server() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.invite_key = "AV33-TEST-TEST-TEST-TEST-TEST-TEST".to_string();
            state.joins = vec![
                SavedJoin {
                    server_id: "av33-primary".to_string(),
                    join: test_join("av33-primary", 100),
                    selected_protocol_id: Some("vless-reality".to_string()),
                },
                SavedJoin {
                    server_id: "av33-helsinki".to_string(),
                    join: test_join("av33-helsinki", 100),
                    selected_protocol_id: Some("hysteria2".to_string()),
                },
            ];
            state.selected_server_id = "av33-primary".to_string();
            state.join = state.join_for_selected();
            state.selected_protocol_id = Some("vless-reality".to_string());

            let _ = update(
                &mut state,
                Message::ProtocolPicked("Shadowsocks 2022".to_string()),
            );
            assert_eq!(
                state
                    .stored_join_for_selected()
                    .and_then(|stored| stored.selected_protocol_id.as_deref()),
                Some("shadowsocks-2022")
            );

            let _ = update(
                &mut state,
                Message::ServerPicked("av33-helsinki".to_string()),
            );
            assert_eq!(state.selected_protocol_id.as_deref(), Some("hysteria2"));

            let _ = update(
                &mut state,
                Message::ServerPicked("av33-primary".to_string()),
            );
            assert_eq!(
                state.selected_protocol_id.as_deref(),
                Some("shadowsocks-2022")
            );
        });
    }

    #[test]
    fn speed_limit_label_comes_from_current_invite() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.join = Some(test_join("av33-primary", 100));
            assert_eq!(state.speed_limit(), "100 Mbps");

            state.join = Some(test_join("av33-primary", 0));
            assert_eq!(state.speed_limit(), "Unlimited");
        });
    }

    #[test]
    fn app_picker_selection_drives_split_tunnel_paths() {
        let mut state = Av33::new();
        state.split_mode = SplitMode::Include;
        let path = r"C:\Program Files\AV33 Test\av33-split-probe.exe".to_string();
        let _ = update(&mut state, Message::AppToggled(path.clone()));
        assert_eq!(split_lines(&state.split_paths), vec![path.clone()]);
        assert_eq!(state.split_payload()["process_paths"][0], path);
        let _ = update(&mut state, Message::AppToggled(path));
        assert!(split_lines(&state.split_paths).is_empty());
    }

    #[test]
    fn cached_access_restores_profiles_without_live_unlock() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            let cached = test_join("av33-amsterdam", 0);
            let _ = update(
                &mut state,
                Message::SessionLoaded(Some(SavedSession {
                    key: "AV33-TEST-TEST-TEST-TEST-TEST-TEST".to_string(),
                    join: Some(cached.clone()),
                    joins: vec![SavedJoin {
                        server_id: "av33-amsterdam".to_string(),
                        join: cached,
                        selected_protocol_id: Some("hysteria2".to_string()),
                    }],
                    selected_server_id: "av33-amsterdam".to_string(),
                    selected_protocol_id: Some("hysteria2".to_string()),
                    split_mode: "all".to_string(),
                    split_processes: Vec::new(),
                    split_paths: Vec::new(),
                })),
            );

            assert_eq!(state.selected_server_id, "av33-helsinki");
            assert!(state.join.is_some());
            assert_eq!(state.joins.len(), 1);
            assert_eq!(state.selected_protocol_id.as_deref(), Some("hysteria2"));
            assert_eq!(state.log_text, "Saved key restored. Profiles loaded.");
        });
    }

    #[test]
    fn portable_state_footer_stores_session_and_settings_without_sidecar() {
        let session = SavedSession {
            key: "AV33-TEST-TEST-TEST-TEST-TEST-TEST".to_string(),
            join: Some(test_join("av33-primary", 0)),
            joins: Vec::new(),
            selected_server_id: "av33-primary".to_string(),
            selected_protocol_id: Some("vless-reality".to_string()),
            split_mode: "exclude".to_string(),
            split_processes: Vec::new(),
            split_paths: vec![r"C:\Program Files\Browser\browser.exe".to_string()],
        };
        let state = PortableState {
            version: 2,
            key: session.key.clone(),
            session: Some(session),
            theme: "dark".to_string(),
        };
        let mut executable = b"MZ-fake-portable-executable".to_vec();
        replace_embedded_portable_state(&mut executable, &state).expect("store portable state");
        let restored =
            embedded_portable_state_from_bytes(&executable).expect("read portable state");
        assert_eq!(restored.version, 2);
        assert_eq!(restored.key, state.key);
        assert_eq!(restored.theme, "dark");
        assert_eq!(
            restored
                .session
                .as_ref()
                .map(|session| session.split_mode.as_str()),
            Some("exclude")
        );
        assert!(embedded_key_from_bytes(&executable).is_none());
    }

    #[test]
    fn legacy_remote_catalog_cannot_restore_amsterdam() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            let mut joined = test_join("av33-primary", 0);
            joined.servers.push(ServerItem {
                id: "av33-amsterdam".to_string(),
                name: "AV33 Amsterdam".to_string(),
                host: "45.88.14.42".to_string(),
                agent_url: "http://45.88.14.42:4833".to_string(),
                city: "Amsterdam".to_string(),
                country: "Netherlands".to_string(),
                lat: 52.3676,
                lon: 4.9041,
                up: None,
                ping_ms: None,
                error: String::new(),
                probe_failures: 0,
            });
            state.join = Some(joined);
            merge_servers(&mut state);

            assert_eq!(state.servers.len(), 2);
            assert!(state
                .servers
                .iter()
                .any(|server| server.id == "av33-helsinki"));
            assert!(!state
                .servers
                .iter()
                .any(|server| server.id == "av33-amsterdam"));
        });
    }

    #[test]
    fn changing_key_clears_old_profiles() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.invite_key = "AV33-OLD".to_string();
            state.join = Some(test_join("av33-primary", 0));
            state.joins.push(SavedJoin {
                server_id: "av33-primary".to_string(),
                join: test_join("av33-primary", 0),
                selected_protocol_id: Some("vless-reality".to_string()),
            });

            let _ = update(&mut state, Message::InviteChanged("AV33-NEW".to_string()));

            assert!(state.join.is_none());
            assert!(state.joins.is_empty());
            assert!(state.selected_protocol_id.is_none());
        });
    }

    fn with_temp_localappdata(test: impl FnOnce()) {
        let _guard = ENV_LOCK.lock().expect("env test lock");
        let old = std::env::var_os("LOCALAPPDATA");
        let old_persistent = std::env::var_os("AV33_PERSISTENT_STATE_DIR");
        let old_portable = std::env::var_os("AV33_PORTABLE_DIR");
        let dir = std::env::temp_dir().join(format!(
            "av33-iced-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        std::env::set_var("LOCALAPPDATA", &dir);
        std::env::remove_var("AV33_PERSISTENT_STATE_DIR");
        std::env::remove_var("AV33_PORTABLE_DIR");
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(test));
        if let Some(old) = old {
            std::env::set_var("LOCALAPPDATA", old);
        } else {
            std::env::remove_var("LOCALAPPDATA");
        }
        if let Some(old) = old_persistent {
            std::env::set_var("AV33_PERSISTENT_STATE_DIR", old);
        } else {
            std::env::remove_var("AV33_PERSISTENT_STATE_DIR");
        }
        if let Some(old) = old_portable {
            std::env::set_var("AV33_PORTABLE_DIR", old);
        } else {
            std::env::remove_var("AV33_PORTABLE_DIR");
        }
        let _ = fs::remove_dir_all(dir);
        if let Err(payload) = result {
            std::panic::resume_unwind(payload);
        }
    }

    fn test_join(server_id: &str, speed_limit_mbps: i64) -> JoinData {
        JoinData {
            device: PublicDevice {
                id: "dev_test".to_string(),
                access_token: "token_test".to_string(),
            },
            invite: PublicInvite {
                speed_limit_mbps: Some(speed_limit_mbps),
                ..PublicInvite::default()
            },
            servers: Vec::new(),
            profiles: vec![
                json!({"id":"vless-reality","name":"VLESS REALITY","enabled":true}),
                json!({"id":"hysteria2","name":"Hysteria2","enabled":true}),
                json!({"id":"shadowsocks-2022","name":"Shadowsocks 2022","enabled":true}),
            ],
            client_server_id: server_id.to_string(),
            client_server_host: "203.0.113.10".to_string(),
        }
    }
}
