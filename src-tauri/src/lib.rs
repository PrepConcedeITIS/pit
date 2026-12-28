//! The Pit («Яма») desktop client — Rust core (Tauri v2).
//!
//! Wiring only: config dir, settings, secret store, mpv resolution, the
//! audio engine, the shared `AppState`, the tray, media keys and the command
//! table. All behaviour lives in the modules; see `desktop-app/PLAN.md` and
//! `desktop-app/STATUS.md`.

mod api;
mod auth;
mod commands;
mod control;
mod engine;
mod logging;
mod media_keys;
mod notify;
mod session;
mod settings;
mod state;
mod telemetry;
mod tray;
mod window_state;

use std::sync::Arc;

use tauri::{AppHandle, Manager, WindowEvent};

use crate::auth::SecretStore;
use crate::engine::resolve::resolve_mpv;
use crate::engine::mpv::MpvEngine;
use crate::engine::{AudioEngine, NullEngine};
use crate::media_keys::MediaControl;
use crate::settings::CloseBehavior;
use crate::state::{media_callback, AppState};

/// Display name for native chrome (tray, notifications, MPRIS identity):
/// «Яма» for the Russian UI, "The Pit" otherwise. The web UI localizes its
/// own strings through i18n (`app.name` in `src/i18n`).
pub fn display_name(language: Option<&str>) -> &'static str {
    match language {
        Some("ru") => "Яма",
        _ => "The Pit",
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // A second launch just focuses the existing window.
            tray::show_main_window(app);
        }))
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let handle = app.handle().clone();
            bootstrap(&handle)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    let handle = window.app_handle().clone();
                    let quit = {
                        let state = handle.state::<Arc<AppState>>();
                        matches!(
                            state.settings_snapshot().close_behavior,
                            CloseBehavior::Quit
                        )
                    };
                    // Persist the geometry synchronously: on quit the process
                    // may exit before a debounced save thread gets to run.
                    window_state::save_now(window);
                    // Always intercept: Tray hides, Quit saves state then exits.
                    api.prevent_close();
                    if quit {
                        tray::quit_app(&handle);
                    } else if let Err(err) = window.hide() {
                        // If hiding fails (should not happen), fall back to quit.
                        let _ = err;
                        tray::quit_app(&handle);
                    }
                }
                // Remember drags/resizes so the next start restores them.
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    window_state::save_debounced(window);
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_status,
            commands::app_connect,
            commands::app_disconnect,
            commands::app_health,
            commands::app_probe_server,
            commands::settings_get,
            commands::settings_update,
            commands::control_status,
            commands::about_get,
            commands::library_query,
            commands::artists_query,
            commands::albums_query,
            commands::track_get,
            commands::similar_artists,
            commands::favorite_recommendations,
            commands::artwork_url,
            commands::mixes_list,
            commands::mix_tracks,
            commands::mix_play,
            commands::mix_pack_enqueue,
            commands::play_track,
            commands::play_list,
            commands::play_album,
            commands::play_artist,
            commands::radio_start,
            commands::radio_tune,
            commands::session_start,
            commands::player_state,
            commands::player_play,
            commands::player_pause,
            commands::player_toggle,
            commands::player_next,
            commands::player_previous,
            commands::player_seek,
            commands::player_volume,
            commands::player_mute,
            commands::player_like,
            commands::player_dislike,
            commands::player_restore,
            commands::player_sync_now,
            commands::player_dismiss_error,
            commands::playback_state_get,
            commands::queue_add,
            commands::queue_remove,
            commands::session_jump,
            commands::favorites_list,
            commands::favorite_toggle,
            commands::later_list,
            commands::later_add,
            commands::later_remove,
            commands::history,
            commands::playlists_list,
            commands::playlist_get,
            commands::playlist_create,
            commands::playlist_update,
            commands::playlist_delete,
            commands::playlist_add_tracks,
            commands::playlist_remove_track,
            commands::playlist_reorder,
            commands::playlist_duplicate,
            commands::playlist_from_queue,
            commands::playlist_from_favorites,
            commands::playlist_from_later,
            commands::playlist_play,
            commands::playlist_radio,
            commands::window_minimize,
            commands::window_toggle_maximize,
            commands::window_close,
            commands::log_frontend,
            commands::logs_info,
            commands::logs_tail,
            commands::open_logs_dir,
            commands::check_for_updates,
            commands::open_release_url,
            commands::install_update,
            commands::exit_app,
            commands::restart_app,
        ]);

    builder
        .run(tauri::generate_context!())
        .expect("error while running The Pit");
}

/// Everything that must happen once, after the window exists: settings,
/// secrets, engine, state, tray, media keys and the startup/auth task.
fn bootstrap(app: &AppHandle) -> tauri::Result<()> {
    let config_dir = app
        .path()
        .app_config_dir()
        .ok()
        .unwrap_or_else(std::env::temp_dir);
    let _ = std::fs::create_dir_all(&config_dir);
    let log_path = logging::init(&config_dir);
    logging::info(
        "app",
        &format!(
            "startup: v{} {} {} config={} log={}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            config_dir.display(),
            log_path.display()
        ),
    );
    let mut settings = settings::load_settings(&settings::settings_path(&config_dir));
    settings.sanitize();
    logging::info(
        "app",
        &format!(
            "settings: server={} language={:?} close_behavior={:?} volume={:.2} muted={} notifications={}",
            settings.server_url,
            settings.language,
            settings.close_behavior,
            settings.volume,
            settings.muted,
            settings.notifications
        ),
    );
    let secrets = SecretStore::new(&config_dir);

    // Resolve mpv: settings override → bundled resources → PATH → well-known
    // locations. Without it the app still browses (NullEngine, `no_mpv` errors).
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()));
    let resource_dir = app.path().resource_dir().ok();
    let mpv_path = resolve_mpv(
        settings.mpv_path.as_deref(),
        resource_dir.as_deref(),
        exe_dir.as_deref(),
        std::env::var_os("PATH").as_deref(),
        Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))),
    );
    let engine: Arc<dyn AudioEngine> = match &mpv_path {
        Some(path) => Arc::new(MpvEngine::new(path.clone())),
        None => Arc::new(NullEngine),
    };
    logging::info(
        "mpv",
        &format!(
            "binary: {}",
            mpv_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "not found".to_string())
        ),
    );
    // Seed the engine with the saved volume/mute before its process exists,
    // so playback starts at the user's level (the slider shows the saved
    // value from settings; without this the engine would play at its own
    // default until the user touched the slider).
    engine.prime_audio(settings.volume, settings.muted);

    // Restore the window where the user left it (position/size/maximized),
    // but only when the stored spot is still on a visible monitor.
    if let Some(window) = app.get_webview_window("main") {
        if let Some(geometry) = window_state::load(&config_dir) {
            if window_state::on_screen(app, &geometry) {
                window_state::restore(&window, &geometry);
            }
        }
    }

    // Native chrome (tray menu/tooltip) follows the UI language.
    let ui_language = settings.language.clone();

    let state = AppState::new(
        app.clone(),
        config_dir,
        settings,
        secrets,
        engine,
        mpv_path.clone(),
    );
    app.manage(state.clone());

    tray::setup_tray(app, ui_language.as_deref())?;
    init_media_keys(app, &state);
    // Localhost control endpoint so external controllers (e.g. the
    // midi-mixer-thepit plugin) can drive playback and volume.
    control::spawn(state.clone());

    // Probe `mpv --version` out-of-band for the About screen. A throwaway
    // engine instance runs the short-lived probe process.
    if let Some(path) = mpv_path.clone() {
        let state_for_version = state.clone();
        tauri::async_runtime::spawn(async move {
            let probe = MpvEngine::new(path);
            let version = probe.version().await;
            logging::info(
                "mpv",
                &format!("version: {}", version.as_deref().unwrap_or("unavailable")),
            );
            state_for_version.store_mpv_version(version);
        });
    }

    // Re-authenticate with the stored token, restore idle playback, then keep
    // the background loops (engine events, position tick, progress, sync,
    // server monitor) running for the whole app lifetime.
    let startup_state = state.clone();
    tauri::async_runtime::spawn(async move {
        startup_state.startup().await;
        startup_state.start_loops();
    });

    Ok(())
}

/// Media keys need the main window's HWND (Windows SMTC). Try immediately —
/// the configured window usually exists during `setup` — and retry briefly
/// from a background task otherwise. Fail-soft everywhere: without media
/// keys the app still works via the UI and tray.
fn init_media_keys(app: &AppHandle, state: &Arc<AppState>) {
    if let Some(control) = MediaControl::init(app, media_callback(state)) {
        state.set_media_control(Some(control));
        return;
    }
    let handle = app.clone();
    let state = state.clone();
    tauri::async_runtime::spawn(async move {
        for _ in 0..20 {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            if handle.get_webview_window("main").is_none() {
                continue;
            }
            if let Some(control) = MediaControl::init(&handle, media_callback(&state)) {
                state.set_media_control(Some(control));
                return;
            }
        }
    });
}