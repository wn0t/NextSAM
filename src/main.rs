#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accounts;
mod card_farm;
mod farm_manager;
mod settings;
mod state;
mod steam_api;
mod steam_auth;
mod steam_env;
mod vdf;
mod worker;

use std::sync::Arc;

use serde::Deserialize;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::WindowExtWindows;
use tao::window::WindowBuilder;
use wry::http::{Response, StatusCode};
use wry::{WebContext, WebViewBuilder};

use crate::settings::data_dir;
use crate::state::AppState;

const HTML_INDEX: &str = include_str!("../ui/index.html");
const CSS_STYLE: &str = include_str!("../ui/style.css");
const JS_APP: &str = include_str!("../ui/app.js");
const PNG_LOGO: &[u8] = include_bytes!("../assets/NextSAM-mark.png");

#[derive(Debug)]
enum UserEvent {
    EvalScript(String),
    WindowCommand(String),
}

#[derive(Debug, Deserialize)]
struct IpcMessage {
    id: Option<u64>,
    method: String,
    #[serde(default)]
    params: serde_json::Value,
}

fn apply_windows11_rounded_corners(hwnd: isize) {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    // DWMWA_WINDOW_CORNER_PREFERENCE = 33, DWMWCP_ROUND = 2
    let preference: u32 = 2;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd as *mut _,
            33,
            &preference as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

fn main() {
    // 1. ULTRA-FAST WORKER / CLI FAST-PATH
    // Exits before starting Tokio, tao, or WebView2 (<15ms startup, ~2-4MB RAM per farm worker!).
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = worker::try_run_cli_or_worker(&args) {
        std::process::exit(code);
    }

    // 2. Async Tokio runtime for background Steam Web, Farming, SafeMode & Workers
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Falha ao iniciar runtime Tokio");

    let app_state = AppState::new();

    // 3. Native frameless Windows window with DWM rounded corners
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("NextSAM")
        .with_inner_size(LogicalSize::new(1460.0, 860.0))
        .with_min_inner_size(LogicalSize::new(1100.0, 680.0))
        .with_decorations(false)
        .with_visible(true)
        .build(&event_loop)
        .expect("Falha ao criar janela do NextSAM");

    apply_windows11_rounded_corners(window.hwnd());

    // Event sink: Rust backend -> WebView2 JS (`window.__nextsamEvent(name, payload)`)
    let sink_proxy = proxy.clone();
    app_state.set_sink(Arc::new(move |event, payload| {
        let ev_json = serde_json::to_string(event).unwrap_or_else(|_| "\"\"".into());
        let data_json = serde_json::to_string(&payload).unwrap_or_else(|_| "null".into());
        let script = format!("window.__nextsamEvent && window.__nextsamEvent({ev_json}, {data_json});");
        let _ = sink_proxy.send_event(UserEvent::EvalScript(script));
    }));

    // Dedicated WebView2 user-data folder in %LocalAppData%\NextSAM\webview2
    let mut web_context = WebContext::new(Some(data_dir().join("webview2")));

    let ipc_state = Arc::clone(&app_state);
    let ipc_rt = rt.handle().clone();
    let ipc_proxy = proxy.clone();

    let webview = WebViewBuilder::with_web_context(&mut web_context)
        .with_custom_protocol("nextsam".into(), |_id, request| {
            let path = request.uri().path();
            let (status, mime, body): (StatusCode, &str, Vec<u8>) = match path {
                "/" | "/index.html" => (StatusCode::OK, "text/html; charset=utf-8", HTML_INDEX.as_bytes().to_vec()),
                "/style.css" => (StatusCode::OK, "text/css; charset=utf-8", CSS_STYLE.as_bytes().to_vec()),
                "/app.js" => (StatusCode::OK, "application/javascript; charset=utf-8", JS_APP.as_bytes().to_vec()),
                "/logo.png" => (StatusCode::OK, "image/png", PNG_LOGO.to_vec()),
                _ => (StatusCode::NOT_FOUND, "text/plain", b"Not Found".to_vec()),
            };
            Response::builder()
                .status(status)
                .header("Content-Type", mime)
                .body(body.into())
                .unwrap()
        })
        .with_ipc_handler(move |req| {
            let body = req.body();
            let Ok(msg) = serde_json::from_str::<IpcMessage>(body) else {
                return;
            };

            // Fast-path native window chrome controls
            if msg.method.starts_with("window:") {
                let _ = ipc_proxy.send_event(UserEvent::WindowCommand(msg.method));
                return;
            }

            let state = Arc::clone(&ipc_state);
            let proxy = ipc_proxy.clone();
            ipc_rt.spawn(async move {
                let result = state.handle_rpc(&msg.method, msg.params).await;
                if let Some(req_id) = msg.id {
                    let response = match result {
                        Ok(data) => serde_json::json!({ "id": req_id, "ok": true, "data": data }),
                        Err(err) => serde_json::json!({ "id": req_id, "ok": false, "error": err }),
                    };
                    let json_str = serde_json::to_string(&response).unwrap_or_else(|_| "{}".into());
                    let script = format!("window.__nextsamResolve && window.__nextsamResolve({json_str});");
                    let _ = proxy.send_event(UserEvent::EvalScript(script));
                }
            });
        })
        .with_url("http://nextsam.localhost/")
        .with_devtools(cfg!(debug_assertions))
        .build(&window)
        .expect("Falha ao inicializar Edge WebView2");

    let shutdown_state = Arc::clone(&app_state);

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::UserEvent(UserEvent::EvalScript(script)) => {
                let _ = webview.evaluate_script(&script);
            }
            Event::UserEvent(UserEvent::WindowCommand(cmd)) => match cmd.as_str() {
                "window:minimize" => window.set_minimized(true),
                "window:maximize" => {
                    window.set_maximized(!window.is_maximized());
                }
                "window:close" => {
                    shutdown_state.stop_all_farms();
                    *control_flow = ControlFlow::Exit;
                }
                "window:drag" => {
                    let _ = window.drag_window();
                }
                _ => {}
            },
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                shutdown_state.stop_all_farms();
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}
