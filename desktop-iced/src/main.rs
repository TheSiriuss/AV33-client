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

// The native client stays in one crate module while large implementation areas
// live in focused source units. This keeps cross-cutting UI types private without
// turning every field into public API.
include!("portable.rs");
include!("app_state.rs");
include!("app_update.rs");
include!("app_view.rs");
include!("atlas_data.rs");
include!("atlas_render.rs");
include!("atlas_widget.rs");
include!("backend.rs");
include!("tests.rs");
