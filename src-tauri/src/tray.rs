//! Tray icon and its menu.
//!
//! The app keeps the single `llama-server` child (ADR-001), so a window that
//! only hides leaves the engine, the loaded model and the Local API in place
//! (ADR-018). Quit is the one item that ends the process: the engine dies with
//! the job object, exactly as closing the window did before.

use tauri::menu::{MenuBuilder, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager};

use crate::{AppState, engine};

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open NanoMind", true, None::<&str>)?;
    let start = MenuItem::with_id(app, "start", "Start engine", true, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", "Stop engine", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit NanoMind", true, None::<&str>)?;

    let menu = MenuBuilder::new(app)
        .item(&open)
        .separator()
        .item(&start)
        .item(&stop)
        .separator()
        .item(&quit)
        .build()?;

    let mut tray = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .tooltip("NanoMind")
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_window(app),
            "start" => start_engine(app),
            "stop" => stop_engine(app),
            "quit" => app.exit(0),
            _ => {}
        });

    // The window icon is already compiled into the binary, so the tray does not
    // need a second copy of it.
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }

    tray.build(app)?;
    Ok(())
}

fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// The load can take a while, so it runs on the async runtime instead of
/// blocking the menu thread. A failure is recorded where the header shows it.
fn start_engine(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = handle.state::<AppState>();
        // The Local API's keys are chosen here, as at every other start.
        let keys = match crate::local_api_keys(&state) {
            Ok(keys) => keys,
            Err(error) => {
                if let Ok(mut engine) = state.engine.lock() {
                    engine.note_error(format!("Tray start failed: {error}"));
                }
                return;
            }
        };
        if let Err(error) = engine::start(&state.engine, keys).await
            && let Ok(mut engine) = state.engine.lock()
        {
            engine.note_error(format!("Tray start failed: {error}"));
        }
    });
}

fn stop_engine(app: &AppHandle) {
    if let Ok(mut engine) = app.state::<AppState>().engine.lock() {
        engine.stop();
    }
}
