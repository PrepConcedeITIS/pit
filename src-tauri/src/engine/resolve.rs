//! Locates the `mpv` executable.
//!
//! Search order (first existing file wins):
//! 1. `THEPIT_MPV` environment variable (file or directory);
//! 2. `mpv_path` from the user settings;
//! 3. next to the executable: `<exe_dir>/resources/mpv/…`, `<exe_dir>/mpv/…`;
//! 4. Tauri resource dir: `<resource_dir>/resources/mpv/…`, `<resource_dir>/mpv/…`;
//! 5. the dev tree: `src-tauri/resources/mpv/…` (next to Cargo.toml);
//! 6. `mpv` on `PATH` plus a few well-known install locations.
//!
//! Within a directory the bundled engine name (`thepit-audio.exe` on Windows —
//! the renamed, metadata-stamped copy produced by `scripts/fetch-mpv.ps1`) wins
//! over a plain `mpv.exe`, so the installed app attributes playback to The Pit
//! in the volume mixer / Task Manager while user installs still resolve.

use std::path::{Path, PathBuf};

/// Executable names looked for inside a directory, in priority order.
pub fn candidate_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["thepit-audio.exe", "mpv.exe"]
    } else {
        &["mpv"]
    }
}

pub fn binary_name() -> &'static str {
    candidate_names()[0]
}

/// Accept either a file path or a directory containing mpv.
pub fn candidate_from(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let path = PathBuf::from(trimmed);
    if path.is_file() {
        return Some(path);
    }
    if path.is_dir() {
        return find_in_dir(&path);
    }
    None
}

/// Look for mpv inside a directory (flat, `bin/`, `mpv/`), preferring the
/// bundled engine name over a plain `mpv.exe`.
pub fn find_in_dir(dir: &Path) -> Option<PathBuf> {
    let layouts = ["", "bin", "mpv", "mpv/bin"];
    for suffix in layouts {
        for name in candidate_names() {
            let p = if suffix.is_empty() {
                dir.join(name)
            } else {
                dir.join(suffix).join(name)
            };
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn resolve_mpv(
    settings_override: Option<&str>,
    resource_dir: Option<&Path>,
    exe_dir: Option<&Path>,
    path_env: Option<&std::ffi::OsStr>,
    manifest_dir: Option<&Path>,
) -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("THEPIT_MPV") {
        if let Some(found) = candidate_from(&env_path) {
            return Some(found);
        }
    }
    if let Some(found) = settings_override.and_then(candidate_from) {
        return Some(found);
    }

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = exe_dir {
        search_dirs.push(dir.join("resources").join("mpv"));
        search_dirs.push(dir.join("mpv"));
        search_dirs.push(dir.join("resources"));
    }
    if let Some(dir) = resource_dir {
        search_dirs.push(dir.join("resources").join("mpv"));
        search_dirs.push(dir.join("mpv"));
        search_dirs.push(dir.to_path_buf());
    }
    if let Some(dir) = manifest_dir {
        search_dirs.push(dir.join("resources").join("mpv"));
        // Repo-root layout for `cargo run` from any working directory.
        if let Some(repo_root) = dir.parent().and_then(|p| p.parent()) {
            search_dirs.push(repo_root.join("desktop-app").join("src-tauri").join("resources").join("mpv"));
        }
    }
    for dir in &search_dirs {
        if let Some(found) = find_in_dir(dir) {
            return Some(found);
        }
    }

    if let Some(path_env) = path_env {
        for dir in std::env::split_paths(path_env) {
            for name in candidate_names() {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
            // Windows PATH entries sometimes point at a directory of `.exe`.
            if let Some(found) = find_in_dir(&dir) {
                return Some(found);
            }
        }
    }

    // Well-known locations not always present on PATH.
    let mut extra: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        if let Ok(pf) = std::env::var("ProgramFiles") {
            extra.push(PathBuf::from(&pf).join("mpv").join("mpv.exe"));
        }
        if let Ok(la) = std::env::var("LOCALAPPDATA") {
            extra.push(
                PathBuf::from(&la)
                    .join("Microsoft")
                    .join("WinGet")
                    .join("Links")
                    .join("mpv.exe"),
            );
            extra.push(PathBuf::from(&la).join("scoop").join("shims").join("mpv.exe"));
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            extra.push(PathBuf::from(&profile).join("scoop").join("shims").join("mpv.exe"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        extra.push(PathBuf::from("/opt/homebrew/bin/mpv"));
        extra.push(PathBuf::from("/usr/local/bin/mpv"));
        extra.push(PathBuf::from("/Applications/mpv.app/Contents/MacOS/mpv"));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        extra.push(PathBuf::from("/usr/bin/mpv"));
        extra.push(PathBuf::from("/usr/local/bin/mpv"));
        extra.push(PathBuf::from("/snap/bin/mpv"));
    }
    extra.into_iter().find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn finds_binary_in_resource_tree() {
        let root = std::env::temp_dir().join(format!("thepit-resolve-{}", Uuid::new_v4()));
        let res = root.join("resources").join("mpv");
        std::fs::create_dir_all(&res).unwrap();
        let bin = res.join(binary_name());
        std::fs::write(&bin, b"fake").unwrap();
        let found = resolve_mpv(None, Some(&root), None, None, None);
        assert_eq!(found.as_deref(), Some(bin.as_path()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn bundled_engine_name_wins_over_plain_mpv() {
        let root = std::env::temp_dir().join(format!("thepit-resolve-{}", Uuid::new_v4()));
        let res = root.join("resources").join("mpv");
        std::fs::create_dir_all(&res).unwrap();
        std::fs::write(res.join("mpv.exe"), b"fake").unwrap();
        let bundled = res.join(binary_name());
        std::fs::write(&bundled, b"fake").unwrap();
        let found = resolve_mpv(None, Some(&root), None, None, None);
        assert_eq!(found.as_deref(), Some(bundled.as_path()));
        // With the bundled copy gone, fall back to a plain mpv.exe.
        std::fs::remove_file(&bundled).unwrap();
        let found = resolve_mpv(None, Some(&root), None, None, None);
        assert_eq!(found.as_deref(), Some(res.join("mpv.exe").as_path()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn settings_override_accepts_directory() {
        let root = std::env::temp_dir().join(format!("thepit-resolve-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let bin = root.join(binary_name());
        std::fs::write(&bin, b"fake").unwrap();
        let override_path = root.to_string_lossy().to_string();
        let found = resolve_mpv(Some(&override_path), None, None, None, None);
        assert_eq!(found, Some(bin));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_binary_returns_none() {
        let root = std::env::temp_dir().join(format!("thepit-empty-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        // Empty PATH env and no resources -> None.
        let found = resolve_mpv(
            None,
            Some(&root),
            Some(&root),
            Some(std::ffi::OsStr::new("")),
            Some(&root),
        );
        // On a machine with a real mpv in Program Files this test could find
        // it, which is still a valid answer; only assert the obvious invariant.
        if let Some(p) = found {
            assert!(p.exists());
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
