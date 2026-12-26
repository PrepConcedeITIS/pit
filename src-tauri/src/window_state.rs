//! Remembers the main window's position, size and maximized state across
//! restarts. The geometry is persisted to `window.json` in the config dir;
//! Moved/Resized events trigger a debounced save (a spawn thread per change,
//! guarded by a generation counter — the last writer wins).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

/// Generation counter for the debounced saves: each Moved/Resized event
/// bumps it; a save thread only writes if it is still the newest request.
static SAVE_GEN: AtomicU64 = AtomicU64::new(0);

const SAVE_DEBOUNCE: Duration = Duration::from_millis(400);

pub fn geometry_path(config_dir: &Path) -> PathBuf {
    config_dir.join("window.json")
}

/// Current geometry of a window, or None when it has no position yet
/// (e.g. before the first show) — callers treat that as "nothing to save".
pub fn snapshot(window: &tauri::Window) -> Option<WindowGeometry> {
    // Position is the outer frame (that's what set_position applies), but
    // the size must be the INNER one: tauri's set_size takes the client area,
    // so storing outer_size would grow the window by the frame on every
    // restart.
    let position = window.outer_position().ok()?;
    let size = window.inner_size().ok()?;
    Some(WindowGeometry {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        maximized: window.is_maximized().unwrap_or(false),
    })
}

pub fn save(config_dir: &Path, geometry: &WindowGeometry) {
    let path = geometry_path(config_dir);
    let Ok(json) = serde_json::to_string_pretty(geometry) else {
        return;
    };
    // Write-then-rename so a crash mid-write cannot corrupt the file.
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

pub fn load(config_dir: &Path) -> Option<WindowGeometry> {
    let raw = std::fs::read_to_string(geometry_path(config_dir)).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Config dir of the window's app, or None when unavailable (then saving is
/// skipped — geometry memory is best-effort).
fn config_dir_of(window: &tauri::Window) -> Option<PathBuf> {
    window.app_handle().path().app_config_dir().ok()
}

/// Snapshot now, write after a short quiet period; rapid Moved/Resized
/// bursts (dragging, resizing) collapse into one write.
pub fn save_debounced(window: &tauri::Window) {
    let Some(config_dir) = config_dir_of(window) else {
        return;
    };
    let Some(geometry) = snapshot(window) else {
        return;
    };
    let generation = SAVE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(SAVE_DEBOUNCE);
        if SAVE_GEN.load(Ordering::SeqCst) != generation {
            return;
        }
        save(&config_dir, &geometry);
    });
}

/// Synchronous save — used on the close path where the process may exit
/// before a debounced thread gets to run.
pub fn save_now(window: &tauri::Window) {
    let Some(config_dir) = config_dir_of(window) else {
        return;
    };
    if let Some(geometry) = snapshot(window) {
        save(&config_dir, &geometry);
    }
}

/// Apply a stored geometry to the main webview window. Fail-soft: any error
/// (bad size, monitor gone between validation and apply) just leaves the
/// window where the config put it.
pub fn restore(window: &tauri::WebviewWindow, geometry: &WindowGeometry) {
    let _ = window.set_size(PhysicalSize::new(geometry.width, geometry.height));
    let _ = window.set_position(tauri::Position::Physical(PhysicalPosition::new(
        geometry.x, geometry.y,
    )));
    if geometry.maximized {
        let _ = window.maximize();
    }
}

/// True when the stored top-left point lies inside at least one visible
/// monitor — otherwise the window would reappear off-screen (e.g. the user
/// unplugged the second display) and look "lost".
pub fn on_screen(app: &AppHandle, geometry: &WindowGeometry) -> bool {
    let Ok(monitors) = app.available_monitors() else {
        return true; // cannot verify; trust the stored value
    };
    monitors.iter().any(|monitor| {
        let pos = monitor.position();
        let size = monitor.size();
        geometry.x >= pos.x
            && geometry.x < pos.x + size.width as i32
            && geometry.y >= pos.y
            && geometry.y < pos.y + size.height as i32
    })
}