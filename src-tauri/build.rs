fn main() {
    // Build metadata for the update check (Settings → Updates). CI exports
    // THEPIT_BUILD_NUMBER (the GitHub Actions run number); local builds fall
    // back to 0 (= "development build"). THEPIT_BUILD_COMMIT comes from git
    // ("" when unavailable); THEPIT_BUILD_EPOCH is the compile time in unix
    // seconds — dev builds compare it against the GitHub release published_at
    // because they have no run number to compare.
    let build_number = std::env::var("THEPIT_BUILD_NUMBER").unwrap_or_else(|_| "0".to_string());
    println!("cargo:rustc-env=THEPIT_BUILD_NUMBER={build_number}");
    let commit = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    println!("cargo:rustc-env=THEPIT_BUILD_COMMIT={commit}");
    let epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    println!("cargo:rustc-env=THEPIT_BUILD_EPOCH={epoch}");
    tauri_build::build()
}