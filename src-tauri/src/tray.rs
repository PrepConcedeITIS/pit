//! System tray icon, menu and tooltip. Closing the window hides it to the
//! tray (default setting); playback keeps running because the engine is an
//! mpv subprocess owned by the Rust core.

use std::sync::Arc;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

pub fn setup_tray(app: &AppHandle, language: Option<&str>) -> tauri::Result<()> {
    let name = crate::display_name(language);
    let play_pause = MenuItem::with_id(app, "play_pause", "Play / Pause", true, None::<&str>)?;
    let previous = MenuItem::with_id(app, "previous", "Previous", true, None::<&str>)?;
    let next = MenuItem::with_id(app, "next", "Next", true, None::<&str>)?;
    let like = MenuItem::with_id(app, "like", "Like", true, None::<&str>)?;
    let dislike = MenuItem::with_id(app, "dislike", "Dislike", true, None::<&str>)?;
    let show_text = format!("Show {name}");
    let show = MenuItem::with_id(app, "show", &show_text, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let sep3 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[
            &play_pause,
            &previous,
            &next,
            &sep1,
            &like,
            &dislike,
            &sep2,
            &show,
            &quit,
            &sep3,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .tooltip(name)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            on_menu_event(app, event.id().as_ref());
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn quit_app(app: &AppHandle) {
    let state = app.state::<Arc<AppState>>().inner().clone();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        state.shutdown().await;
        handle.exit(0);
    });
}

pub fn on_menu_event(app: &AppHandle, id: &str) {
    let state = app.state::<Arc<AppState>>().inner().clone();
    match id {
        "show" => show_main_window(app),
        "quit" => quit_app(app),
        "play_pause" => {
            tauri::async_runtime::spawn(async move {
                let playing = state.player_snapshot().is_playing;
                let _ = state.set_playing(!playing).await;
            });
        }
        "next" => {
            tauri::async_runtime::spawn(async move {
                let _ = state.skip().await;
            });
        }
        "previous" => {
            tauri::async_runtime::spawn(async move {
                let _ = state.previous().await;
            });
        }
        "like" => {
            tauri::async_runtime::spawn(async move {
                let _ = state.rate("like").await;
            });
        }
        "dislike" => {
            tauri::async_runtime::spawn(async move {
                let _ = state.rate("dislike").await;
            });
        }
        _ => {}
    }
}

pub fn update_tooltip(app: &AppHandle, text: &str) {
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(text));
    }
}
