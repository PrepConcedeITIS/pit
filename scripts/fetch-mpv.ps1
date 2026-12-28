# fetch-mpv.ps1 — provision the bundled mpv engine for the The Pit installer.
#
# The app resolves mpv in this order (src-tauri/src/engine/resolve.rs):
#   THEPIT_MPV env → settings override → <exe_dir>/resources/mpv → PATH →
#   well-known locations. Bundling into src-tauri/resources/mpv makes the
#   installed app self-sufficient; tauri.conf.json ships `resources/mpv/*`.
#
# mpv is GPL: we bundle the upstream binary as a separate subprocess (nothing
# is linked into the app); the About screen carries the license + source offer
# (required by PLAN.md). The bundle copy is renamed to thepit-audio.exe and its
# version strings are stamped "The Pit" (rcedit) so the Windows volume mixer
# and Task Manager attribute playback to the app instead of "mpv"; the binary
# code itself is untouched — only filename + version metadata differ from the
# hash-verified upstream exe.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts\fetch-mpv.ps1
#   powershell ... -SourceDir D:\some\mpv\dir   # any mpv.exe location
#
# Source resolution order: -SourceDir, then $env:THEPIT_MPV (file or dir),
# then C:\Users\<you>\tools\mpv. The binary's SHA256 is verified against
# $ExpectedSha256 below before anything is copied; a mismatch is fatal so a
# stale or tampered binary never reaches an installer.

param(
  [string]$SourceDir = "",
  [string]$OutDir = "",
  # CI passes this: the Windows workflow pins the SHA256 of the download
  # ARCHIVE instead (see .github/workflows/windows-installer.yml), so the
  # exe hash cannot match the locally pinned value below.
  [switch]$SkipHashCheck
)

$ErrorActionPreference = "Stop"

# Pinned mpv build: v0.42.0-269-gafd386480 (shinchiro-style Windows build).
# NOTE: STATUS.md §1 previously pinned F91B579E… for the download archive;
# the locally installed exe hashes to the value below (verified 2026-12-17).
$ExpectedSha256 = "96339A3869BDBAEB4DDE87BD38BADA73DFDD7AC36A9B8B3139A27D947E5DC1F0"

if ($OutDir -eq "") {
  $OutDir = Join-Path $PSScriptRoot "..\src-tauri\resources\mpv"
}

# --- locate the source mpv.exe -------------------------------------------------
$src = $SourceDir
if ($src -eq "" -and $env:THEPIT_MPV) { $src = $env:THEPIT_MPV }
if ($src -eq "") { $src = Join-Path $env:USERPROFILE "tools\mpv" }

if (Test-Path $src -PathType Leaf) { $src = Split-Path $src -Parent }
$srcExe = Join-Path $src "mpv.exe"
if (-not (Test-Path $srcExe -PathType Leaf)) {
  Write-Error "mpv.exe not found at $srcExe. Pass -SourceDir <dir> or set THEPIT_MPV."
  exit 1
}

# --- verify checksum ------------------------------------------------------------
if ($SkipHashCheck) {
  Write-Host "WARNING: mpv.exe hash check skipped (-SkipHashCheck); the caller must verify the download archive hash."
} else {
  $hash = (Get-FileHash $srcExe -Algorithm SHA256).Hash
  if ($hash -ne $ExpectedSha256) {
    Write-Error "SHA256 mismatch for $srcExe`n  expected: $ExpectedSha256`n  actual:   $hash`nRefusing to bundle an unverified binary."
    exit 1
  }
  Write-Host "mpv.exe SHA256 verified: $hash"
}

# --- copy into the bundle resources ---------------------------------------------
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
# Ship under an app-specific name: the OS attributes audio playback and process
# entries to the subprocess executable, so a plain `mpv.exe` would show up as
# "mpv" in the volume mixer / Task Manager.
$bundleExe = Join-Path $OutDir "thepit-audio.exe"
Copy-Item $srcExe $bundleExe -Force

# Optional runtime DLLs shipped next to the exe (video rendering helper).
if (Test-Path (Join-Path $src "d3dcompiler_43.dll")) {
  Copy-Item (Join-Path $src "d3dcompiler_43.dll") (Join-Path $OutDir "d3dcompiler_43.dll") -Force
}
# Portable config dir (unused with --no-config; kept for manual runs).
if (Test-Path (Join-Path $src "mpv") -PathType Container) {
  Copy-Item (Join-Path $src "mpv") (Join-Path $OutDir "mpv") -Recurse -Force
}

# Stamp version strings so mixer/Task Manager show the app name.
$rcedit = Join-Path $PSScriptRoot "..\node_modules\rcedit\bin\rcedit-x64.exe"
if (Test-Path $rcedit) {
  & $rcedit $bundleExe --set-version-string FileDescription "The Pit" `
    --set-version-string ProductName "The Pit" `
    --set-version-string CompanyName "The Pit contributors"
  if ($LASTEXITCODE -ne 0) {
    Write-Error "rcedit failed on $bundleExe (exit $LASTEXITCODE)"
    exit 1
  }
  Write-Host "Stamped version strings (The Pit) on thepit-audio.exe"
} else {
  Write-Warning "rcedit not found (run npm install); bundling the renamed binary without the version stamp."
}

$version = & $bundleExe --version 2>$null | Select-Object -First 1
Write-Host "Bundled: $version -> $OutDir"