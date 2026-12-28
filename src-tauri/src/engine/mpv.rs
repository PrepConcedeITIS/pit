//! The `mpv` audio engine: spawns an `mpv` subprocess with `--idle=yes` and
//! drives it through its JSON IPC socket (`--input-ipc-server`). The subprocess
//! runs independently of the window, so playback continues when the window is
//! hidden in the tray.
//!
//! Lifetime: on Windows every spawned mpv is assigned to a job object with
//! `KILL_ON_JOB_CLOSE`, so the OS guarantees mpv dies with the main process —
//! graceful quit, crash, or force-kill alike — and can never linger in the
//! background. Graceful shutdown additionally sends mpv `quit` over IPC.
//!
//! Security: the Bearer token is passed to mpv only as an HTTP header on
//! `loadfile` (`http-header-fields=Authorization: Bearer …`) and is never
//! logged or written to disk.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::process::{Child, Command};
use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

use super::mpv_ipc::{IpcClient, MpvMessage};
use super::{AudioEngine, EngineEvent, EngineSnapshot};

const IPC_TIMEOUT: Duration = Duration::from_secs(4);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);

pub struct MpvEngine {
    mpv_path: PathBuf,
    state: Arc<Mutex<EngineSnapshot>>,
    events: Arc<Mutex<VecDeque<EngineEvent>>>,
    ipc: Mutex<Option<Arc<IpcClient>>>,
    child: AsyncMutex<Option<Child>>,
    watcher: AsyncMutex<Option<tokio::task::JoinHandle<()>>>,
    /// Windows job handle (as `isize`, 0 = none) that the mpv child is
    /// assigned to. The handle carries `KILL_ON_JOB_CLOSE`, so the OS
    /// terminates mpv when the main process exits — even on a crash or a
    /// force-kill, when no graceful shutdown code runs.
    job: Mutex<Option<isize>>,
    volume: AtomicU64,
    muted: AtomicBool,
    available: bool,
    version: Mutex<Option<String>>,
}

/// Windows: spawn-bound lifetime guarantee for the mpv child. Creates a job
/// object with `KILL_ON_JOB_CLOSE` and assigns `pid` to it. Returns the job
/// handle as `isize` (keep it open until the child is done); `None` on
/// failure — fail-soft: playback still works, the OS-level guarantee is just
/// lost. Stored handles are plain OS references, safe to keep in the engine.
#[cfg(windows)]
fn attach_child_to_kill_on_close_job(pid: u32) -> Option<isize> {
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, SetInformationJobObject,
        JobObjectExtendedLimitInformation, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    };
    use windows::Win32::Foundation::CloseHandle;
    use windows::core::PCWSTR;

    unsafe {
        // Anonymous job object; KILL_ON_JOB_CLOSE makes the OS terminate
        // every process assigned to it when the last job handle closes —
        // which happens when this process exits, crash or force-kill alike.
        let Ok(job) = CreateJobObjectW(None, PCWSTR::null()) else {
            return None;
        };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .is_err()
        {
            let _ = CloseHandle(job);
            return None;
        }
        let access = PROCESS_ACCESS_RIGHTS(PROCESS_SET_QUOTA.0 | PROCESS_TERMINATE.0);
        match OpenProcess(access, false, pid) {
            Ok(process) => {
                let _ = AssignProcessToJobObject(job, process);
                let _ = CloseHandle(process);
            }
            // Child may have exited already; keep the (empty) job handle so
            // the caller still owns something to close in shutdown_inner.
            Err(_) => return Some(job.0 as isize),
        }
        Some(job.0 as isize)
    }
}

/// Windows: release a job handle returned by [`attach_child_to_kill_on_close_job`].
#[cfg(windows)]
fn close_job_handle(job: isize) {
    if job == 0 {
        return;
    }
    unsafe {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        let _ = CloseHandle(HANDLE(job as *mut core::ffi::c_void));
    }
}

impl MpvEngine {
    pub fn new(mpv_path: impl Into<PathBuf>) -> Self {
        let path = mpv_path.into();
        let available = path.is_file() || path.as_os_str() == "mpv";
        Self {
            mpv_path: path,
            state: Arc::new(Mutex::new(EngineSnapshot {
                paused: true,
                idle: true,
                ..Default::default()
            })),
            events: Arc::new(Mutex::new(VecDeque::new())),
            ipc: Mutex::new(None),
            child: AsyncMutex::new(None),
            watcher: AsyncMutex::new(None),
            job: Mutex::new(None),
            volume: AtomicU64::new(80.0f64.to_bits()),
            muted: AtomicBool::new(false),
            available,
            version: Mutex::new(None),
        }
    }

    fn snapshot_lock(&self) -> std::sync::MutexGuard<'_, EngineSnapshot> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn clear_events(&self) {
        if let Ok(mut q) = self.events.lock() {
            q.clear();
        }
    }

    fn ipc_client(&self) -> Option<Arc<IpcClient>> {
        self.ipc
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .filter(|c| !c.is_closed())
    }

    fn ipc_endpoint(&self) -> String {
        let tag = Uuid::new_v4().simple().to_string();
        let short = &tag[..10];
        #[cfg(windows)]
        {
            format!(r"\\.\pipe\thepit-mpv-{}-{}", std::process::id(), short)
        }
        #[cfg(not(windows))]
        {
            let dir = std::env::temp_dir();
            dir.join(format!("thepit-mpv-{}-{}.sock", std::process::id(), short))
                .to_string_lossy()
                .to_string()
        }
    }

    async fn ensure_started(&self) -> Result<Arc<IpcClient>, String> {
        if let Some(ipc) = self.ipc_client() {
            return Ok(ipc);
        }
        if !self.available {
            return Err("no_mpv".to_string());
        }
        self.shutdown_inner().await;

        let endpoint = self.ipc_endpoint();
        let mut cmd = Command::new(&self.mpv_path);
        cmd.arg("--no-config")
            .arg("--no-video")
            .arg("--audio-display=no")
            .arg("--idle=yes")
            .arg("--keep-open=no")
            .arg("--terminal=no")
            .arg("--msg-level=all=no")
            .arg("--audio-client-name=The Pit")
            // The Windows audio session label follows mpv's window title (it
            // overrides the SetDisplayName above — verified empirically), and
            // the default title is "<track> - mpv". Keep it app-like.
            .arg("--title=The Pit")
            .arg("--replaygain=track")
            .arg(format!("--input-ipc-server={endpoint}"))
            .arg(format!(
                "--volume={:.1}",
                f64::from_bits(self.volume.load(Ordering::SeqCst)) * 100.0
            ))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            // CREATE_NO_WINDOW: do not flash a console window for mpv.
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("mpv_spawn: {e}"))?;
        // Mirror mpv's stderr into the app log. Startup failures (dyld symbol
        // errors, missing/incompatible libraries, signature problems) are
        // printed there before mpv's own logging starts; with the pipe nulled
        // the only trace in thepit.log was `mpv_exited: signal: ...`, which
        // hid the real cause (2026-12-27: libplacebo built for a newer macOS
        // referenced a libc++ symbol the user's system did not have). The
        // logger redacts anything that looks like a Bearer token.
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(async move {
                use tokio::io::{AsyncBufReadExt, BufReader};
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let line = line.trim();
                    if !line.is_empty() {
                        let capped: String = line.chars().take(2000).collect();
                        crate::logging::warn("mpv", &capped);
                    }
                }
            });
        }
        // Bind mpv's lifetime to the main process: on Windows the child joins
        // a KILL_ON_JOB_CLOSE job, so the OS terminates it when this process
        // exits — gracefully, on crash, or under a force-kill. (Elsewhere
        // tokio::process::Child already kills its child on drop.)
        #[cfg(windows)]
        if let Some(pid) = child.id() {
            if let Some(job) = attach_child_to_kill_on_close_job(pid) {
                if let Ok(mut slot) = self.job.lock() {
                    *slot = Some(job);
                }
            }
        }

        let deadline = Instant::now() + CONNECT_TIMEOUT;
        let (reader, writer): (
            Box<dyn tokio::io::AsyncRead + Unpin + Send>,
            Box<dyn tokio::io::AsyncWrite + Unpin + Send>,
        ) = loop {
            match connect_endpoint(&endpoint).await {
                Ok(stream) => {
                    let (r, w) = tokio::io::split(stream);
                    break (Box::new(r), Box::new(w));
                }
                Err(_) => {
                    if let Ok(Some(status)) = child.try_wait() {
                        return Err(format!("mpv_exited: {status}"));
                    }
                    if Instant::now() >= deadline {
                        let _ = child.kill().await;
                        return Err("mpv_ipc_connect_timeout".to_string());
                    }
                    tokio::time::sleep(Duration::from_millis(40)).await;
                }
            }
        };

        let ipc = Arc::new(IpcClient::from_io(reader, writer));

        // Observe the properties we mirror into the UI snapshot. Failures are
        // not fatal: playback could still work with blind state.
        for (id, name) in [
            (1u64, "time-pos"),
            (2, "duration"),
            (3, "pause"),
            (4, "idle-active"),
        ] {
            let _ = ipc
                .command(
                    vec![json!("observe_property"), json!(id), json!(name)],
                    Duration::from_secs(2),
                )
                .await;
        }
        let volume = f64::from_bits(self.volume.load(Ordering::SeqCst));
        let _ = ipc
            .command(
                vec![json!("set_property"), json!("volume"), json!(volume * 100.0)],
                Duration::from_secs(2),
            )
            .await;
        let muted = self.muted.load(Ordering::SeqCst);
        let _ = ipc
            .command(
                vec![json!("set_property"), json!("mute"), json!(muted)],
                Duration::from_secs(2),
            )
            .await;

        let watcher = {
            let ipc_bg = Arc::clone(&ipc);
            let state = Arc::clone(&self.state);
            let events = Arc::clone(&self.events);
            tokio::spawn(async move {
                watcher_loop(ipc_bg, state, events).await;
            })
        };

        if let Ok(mut slot) = self.ipc.lock() {
            *slot = Some(Arc::clone(&ipc));
        }
        *self.child.lock().await = Some(child);
        *self.watcher.lock().await = Some(watcher);
        Ok(ipc)
    }

    async fn command(&self, args: Vec<Value>) -> Result<Option<Value>, String> {
        let ipc = self.ensure_started().await?;
        ipc.command(args, IPC_TIMEOUT).await
    }

    async fn shutdown_inner(&self) {
        if let Some(ipc) = self.ipc.lock().ok().and_then(|mut g| g.take()) {
            let _ = ipc.fire(vec![json!("quit")]).await;
            tokio::time::sleep(Duration::from_millis(80)).await;
            ipc.abort_reader();
        }
        if let Some(handle) = self.watcher.lock().await.take() {
            handle.abort();
        }
        if let Some(mut child) = self.child.lock().await.take() {
            match child.try_wait() {
                Ok(Some(_)) => {}
                _ => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                }
            }
        }
        // Windows: the child is reaped, so release the kill-on-close job.
        #[cfg(windows)]
        if let Ok(mut slot) = self.job.lock() {
            if let Some(job) = slot.take() {
                close_job_handle(job);
            }
        }
    }

    pub async fn version(&self) -> Option<String> {
        if let Ok(cache) = self.version.lock() {
            if let Some(v) = cache.as_ref() {
                return Some(v.clone());
            }
        }
        if !self.available {
            return None;
        }
        let mut cmd = Command::new(&self.mpv_path);
        cmd.arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        let output = tokio::time::timeout(Duration::from_secs(3), cmd.output())
            .await
            .ok()?
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        let first = text.lines().next()?.trim().to_string();
        if first.is_empty() {
            return None;
        }
        if let Ok(mut cache) = self.version.lock() {
            *cache = Some(first.clone());
        }
        Some(first)
    }
}

#[async_trait]
impl AudioEngine for MpvEngine {
    fn name(&self) -> &'static str {
        "mpv"
    }

    fn available(&self) -> bool {
        self.available
    }

    async fn load(
        &self,
        url: &str,
        headers: &[(String, String)],
        start_pos: f64,
        autoplay: bool,
        duration_hint: f64,
    ) -> Result<(), String> {
        if !self.available {
            return Err("no_mpv".to_string());
        }
        self.clear_events();
        {
            let mut snap = self.snapshot_lock();
            snap.position = if start_pos.is_finite() { start_pos.max(0.0) } else { 0.0 };
            snap.duration = if duration_hint.is_finite() {
                duration_hint.max(0.0)
            } else {
                0.0
            };
            snap.paused = !autoplay;
            snap.idle = false;
            snap.ended = false;
        }

        let mut options: Vec<String> = Vec::new();
        if start_pos.is_finite() && start_pos > 0.0 {
            options.push(format!("start={start_pos:.3}"));
        }
        if !headers.is_empty() {
            let joined = headers
                .iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect::<Vec<_>>()
                .join(",");
            options.push(format!("http-header-fields={joined}"));
        }
        if !autoplay {
            options.push("pause=yes".to_string());
        }

        let mut args: Vec<Value> = vec![json!("loadfile"), json!(url), json!("replace")];
        if !options.is_empty() {
            args.push(json!("-1"));
            args.push(json!(options.join(",")));
        }

        let first_try = self.command(args.clone()).await;
        let result = match first_try {
            Ok(v) => Ok(v),
            Err(err) if err.starts_with("ipc_") => {
                // mpv died or the IPC socket broke: respawn once, reload.
                self.shutdown_inner().await;
                self.command(args).await
            }
            Err(err) => Err(err),
        };
        let result = result
            .map(|_| ())
            .map_err(|e| {
                // Never surface the command arguments (they contain the token).
                format!("mpv_load_failed: {}", sanitize_ipc_error(&e))
            });
        if result.is_ok() && autoplay {
            // `loadfile` keeps mpv's persistent `pause` property, so after an
            // explicit pause (the queue-exhausted radio handoff pauses before
            // loading the radio track) the new stream would stay frozen while
            // the snapshot/UI reports playing. Clear pause after loading.
            if let Err(err) = self
                .command(vec![json!("set_property"), json!("pause"), json!(false)])
                .await
            {
                {
                    let mut snap = self.snapshot_lock();
                    snap.paused = true;
                }
                return Err(format!("mpv_load_failed: {}", sanitize_ipc_error(&err)));
            }
        }
        result
    }

    async fn play(&self) -> Result<(), String> {
        self.command(vec![json!("set_property"), json!("pause"), json!(false)])
            .await
            .map(|_| ())
    }

    async fn pause(&self) -> Result<(), String> {
        self.command(vec![json!("set_property"), json!("pause"), json!(true)])
            .await
            .map(|_| ())
    }

    async fn seek(&self, pos: f64) -> Result<(), String> {
        let safe = if pos.is_finite() { pos.max(0.0) } else { 0.0 };
        self.command(vec![json!("seek"), json!(safe), json!("absolute+exact")])
            .await
            .map(|_| ())
    }

    async fn stop(&self) -> Result<(), String> {
        self.clear_events();
        {
            let mut snap = self.snapshot_lock();
            snap.ended = true;
            snap.paused = true;
            snap.position = 0.0;
        }
        if let Some(ipc) = self.ipc_client() {
            let _ = ipc.command(vec![json!("stop")], IPC_TIMEOUT).await;
        }
        Ok(())
    }

    async fn set_volume(&self, volume: f64) -> Result<(), String> {
        let v = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.volume.store(v.to_bits(), Ordering::SeqCst);
        if let Some(ipc) = self.ipc_client() {
            ipc.command(
                vec![json!("set_property"), json!("volume"), json!(v * 100.0)],
                IPC_TIMEOUT,
            )
            .await
            .map(|_| ())
        } else {
            Ok(())
        }
    }

    async fn set_muted(&self, muted: bool) -> Result<(), String> {
        self.muted.store(muted, Ordering::SeqCst);
        if let Some(ipc) = self.ipc_client() {
            ipc.command(
                vec![json!("set_property"), json!("mute"), json!(muted)],
                IPC_TIMEOUT,
            )
            .await
            .map(|_| ())
        } else {
            Ok(())
        }
    }

    fn prime_audio(&self, volume: f64, muted: bool) {
        let v = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.volume.store(v.to_bits(), Ordering::SeqCst);
        self.muted.store(muted, Ordering::SeqCst);
    }

    fn snapshot(&self) -> EngineSnapshot {
        self.snapshot_lock().clone()
    }

    fn take_event(&self) -> Option<EngineEvent> {
        self.events.lock().ok().and_then(|mut q| q.pop_front())
    }

    async fn shutdown(&self) {
        self.shutdown_inner().await;
    }
}

/// Strip any trailing detail that could carry headers (defense in depth: the
/// error strings come from mpv/IPC and never include the loadfile arguments).
fn sanitize_ipc_error(err: &str) -> String {
    if err.contains("Bearer ") {
        "mpv ipc error".to_string()
    } else {
        err.chars().take(160).collect()
    }
}

async fn watcher_loop(
    ipc: Arc<IpcClient>,
    state: Arc<Mutex<EngineSnapshot>>,
    events: Arc<Mutex<VecDeque<EngineEvent>>>,
) {
    loop {
        let mut drained = false;
        while let Some(msg) = ipc.take_event() {
            drained = true;
            apply_message(msg, &state, &events);
        }
        if ipc.is_closed() {
            // Drain anything that arrived together with the close.
            while let Some(msg) = ipc.take_event() {
                apply_message(msg, &state, &events);
            }
            return;
        }
        if !drained {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().filter(|v| v.is_finite())
}

fn apply_message(
    msg: MpvMessage,
    state: &Arc<Mutex<EngineSnapshot>>,
    events: &Arc<Mutex<VecDeque<EngineEvent>>>,
) {
    match msg {
        MpvMessage::PropertyChange { name, data, .. } => {
            let mut snap = state.lock().unwrap_or_else(|p| p.into_inner());
            match name.as_deref() {
                Some("time-pos") => {
                    if let Some(pos) = number(&data) {
                        snap.position = pos.max(0.0);
                    }
                }
                Some("duration") => {
                    if let Some(dur) = number(&data) {
                        if dur > 0.0 {
                            snap.duration = dur;
                        }
                    }
                }
                Some("pause") => {
                    if let Some(paused) = data.as_bool() {
                        snap.paused = paused;
                    }
                }
                Some("idle-active") => {
                    if let Some(idle) = data.as_bool() {
                        snap.idle = idle;
                    }
                }
                _ => {}
            }
        }
        MpvMessage::EndFile { reason, error } => {
            let reason = reason.unwrap_or_default();
            match reason.as_str() {
                "eof" => {
                    let mut snap = state.lock().unwrap_or_else(|p| p.into_inner());
                    snap.ended = true;
                    snap.idle = true;
                    snap.paused = true;
                    drop(snap);
                    push(events, EngineEvent::Ended);
                }
                "error" => {
                    let mut snap = state.lock().unwrap_or_else(|p| p.into_inner());
                    snap.ended = true;
                    snap.idle = true;
                    snap.paused = true;
                    drop(snap);
                    let detail = error
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "loading failed".to_string());
                    push(events, EngineEvent::Failed(sanitize_detail(&detail)));
                }
                // "stop", "quit", "redirect" and unknown reasons are lifecycle
                // noise from replacing the current entry.
                _ => {}
            }
        }
        _ => {}
    }
}

fn sanitize_detail(detail: &str) -> String {
    if detail.contains("Bearer ") || detail.contains("Authorization") {
        "loading failed".to_string()
    } else {
        detail.chars().take(200).collect()
    }
}

fn push(events: &Arc<Mutex<VecDeque<EngineEvent>>>, event: EngineEvent) {
    if let Ok(mut q) = events.lock() {
        if q.len() > 16 {
            q.pop_front();
        }
        q.push_back(event);
    }
}

#[cfg(windows)]
async fn connect_endpoint(endpoint: &str) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    tokio::net::windows::named_pipe::ClientOptions::new().open(endpoint)
}

#[cfg(unix)]
async fn connect_endpoint(endpoint: &str) -> std::io::Result<tokio::net::UnixStream> {
    tokio::net::UnixStream::connect(endpoint).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_messages_updates_snapshot_and_events() {
        let state = Arc::new(Mutex::new(EngineSnapshot::default()));
        let events: Arc<Mutex<VecDeque<EngineEvent>>> = Arc::new(Mutex::new(VecDeque::new()));
        apply_message(
            MpvMessage::PropertyChange {
                id: Some(1),
                name: Some("time-pos".into()),
                data: json!(12.25),
            },
            &state,
            &events,
        );
        apply_message(
            MpvMessage::PropertyChange {
                id: Some(2),
                name: Some("duration".into()),
                data: json!(180.0),
            },
            &state,
            &events,
        );
        apply_message(
            MpvMessage::PropertyChange {
                id: Some(3),
                name: Some("pause".into()),
                data: json!(false),
            },
            &state,
            &events,
        );
        {
            let snap = state.lock().unwrap();
            assert_eq!(snap.position, 12.25);
            assert_eq!(snap.duration, 180.0);
            assert!(!snap.paused);
        }
        apply_message(
            MpvMessage::EndFile {
                reason: Some("stop".into()),
                error: None,
            },
            &state,
            &events,
        );
        assert!(events.lock().unwrap().is_empty());

        apply_message(
            MpvMessage::EndFile {
                reason: Some("eof".into()),
                error: None,
            },
            &state,
            &events,
        );
        assert_eq!(
            events.lock().unwrap().pop_front(),
            Some(EngineEvent::Ended)
        );
        assert!(state.lock().unwrap().ended);
        assert!(state.lock().unwrap().idle);

        apply_message(
            MpvMessage::EndFile {
                reason: Some("error".into()),
                error: Some("unrecognized file format".into()),
            },
            &state,
            &events,
        );
    }

    async fn fake_ipc() -> (Arc<IpcClient>, Arc<Mutex<Vec<Vec<Value>>>>) {
        let (client_side, server_side) = tokio::io::duplex(4096);
        let (cr, cw) = tokio::io::split(client_side);
        let ipc = Arc::new(IpcClient::from_io(Box::new(cr), Box::new(cw)));
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let rec = Arc::clone(&recorded);
        tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
            let (sr, mut sw) = tokio::io::split(server_side);
            let mut lines = tokio::io::BufReader::new(sr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    break;
                };
                let id = value
                    .get("request_id")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let cmd = value
                    .get("command")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                rec.lock().unwrap().push(cmd);
                let reply = format!("{{\"request_id\":{id},\"error\":\"success\"}}\n");
                let _ = sw.write_all(reply.as_bytes()).await;
                let _ = sw.flush().await;
            }
        });
        (ipc, recorded)
    }

    #[tokio::test]
    async fn load_autoplay_clears_persistent_pause() {
        let (ipc, recorded) = fake_ipc().await;
        let engine = MpvEngine::new("mpv");
        *engine.ipc.lock().unwrap() = Some(ipc);
        // A previous explicit pause leaves mpv's persistent `pause` property
        // true; autoplay load must clear it or the radio handoff loads frozen
        // while the UI reports playing.
        engine
            .load("http://example.test/stream/1", &[], 0.0, true, 120.0)
            .await
            .unwrap();
        let cmds = recorded.lock().unwrap().clone();
        assert_eq!(cmds.len(), 2);
        assert_eq!(cmds[0][0], json!("loadfile"));
        assert_eq!(cmds[0][1], json!("http://example.test/stream/1"));
        assert_eq!(
            cmds[1],
            vec![json!("set_property"), json!("pause"), json!(false)]
        );
        assert!(!engine.snapshot().paused);
    }

    #[tokio::test]
    async fn load_paused_mode_does_not_unpause() {
        let (ipc, recorded) = fake_ipc().await;
        let engine = MpvEngine::new("mpv");
        *engine.ipc.lock().unwrap() = Some(ipc);
        engine
            .load("http://example.test/stream/1", &[], 0.0, false, 120.0)
            .await
            .unwrap();
        let cmds = recorded.lock().unwrap().clone();
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0][0], json!("loadfile"));
        assert_eq!(cmds[0].last(), Some(&json!("pause=yes")));
        assert!(engine.snapshot().paused);
    }

    #[test]
    fn sanitize_strips_bearer_detail() {
        assert_eq!(
            sanitize_ipc_error("socket error Bearer secret-token"),
            "mpv ipc error"
        );
        assert_eq!(sanitize_ipc_error("ipc_timeout"), "ipc_timeout");
    }
}
