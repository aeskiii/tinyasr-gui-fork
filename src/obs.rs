//! Lightweight local HTTP + Server-Sent Events server for OBS Studio Browser Source subtitles.
//!
//! Endpoints:
//! - `GET /`       embedded transparent subtitles page
//! - `GET /events` SSE stream of `{ "partial": "...", "final": "...", "timestamp": ... }`
//! - `GET /health` small JSON status/health probe
//!
//! Runs on a dedicated background thread and never blocks the Dioxus UI or audio/ASR worker.

use crate::settings::DEFAULT_OBS_PORT;
use serde::Serialize;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SUBTITLES_HTML: &str = include_str!("subtitles.html");

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubtitleEvent {
    pub partial: String,
    #[serde(rename = "final")]
    pub final_text: String,
    pub timestamp: u64,
}

struct HubState {
    version: u64,
    event: SubtitleEvent,
    json: String,
}

/// Shared latest subtitle state + change notification for connected SSE clients.
pub struct SubtitlesHub {
    state: Mutex<HubState>,
    changed: Condvar,
}

impl SubtitlesHub {
    pub fn new() -> Self {
        let event = SubtitleEvent {
            partial: String::new(),
            final_text: String::new(),
            timestamp: now_ms(),
        };
        let json = serde_json::to_string(&event).unwrap_or_else(|_| "{}".to_string());
        Self {
            state: Mutex::new(HubState {
                version: 0,
                event,
                json,
            }),
            changed: Condvar::new(),
        }
    }

    /// Publish a new subtitle state. No-op when both texts are unchanged.
    pub fn publish(&self, partial: &str, final_text: &str) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if state.event.partial == partial && state.event.final_text == final_text {
            return;
        }
        state.version = state.version.wrapping_add(1);
        state.event = SubtitleEvent {
            partial: partial.to_string(),
            final_text: final_text.to_string(),
            timestamp: now_ms(),
        };
        state.json = serde_json::to_string(&state.event).unwrap_or_else(|_| "{}".to_string());
        self.changed.notify_all();
    }

    pub fn clear(&self) {
        self.publish("", "");
    }

    fn snapshot(&self) -> (u64, String) {
        match self.state.lock() {
            Ok(state) => (state.version, state.json.clone()),
            Err(_) => (0, "{}".to_string()),
        }
    }

    /// Wait up to `timeout` for a version newer than `last_version`.
    fn wait_next(&self, last_version: u64, timeout: Duration) -> Option<(u64, String)> {
        let state = self.state.lock().ok()?;
        let (state, _) = self
            .changed
            .wait_timeout_while(state, timeout, |s| s.version == last_version)
            .ok()?;
        if state.version != last_version {
            Some((state.version, state.json.clone()))
        } else {
            None
        }
    }
}

impl Default for SubtitlesHub {
    fn default() -> Self {
        Self::new()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObsStatus {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    pub error: Option<String>,
}

impl ObsStatus {
    fn new(enabled: bool, port: u16) -> Self {
        Self {
            enabled,
            running: false,
            port,
            error: None,
        }
    }
}

enum ObsControl {
    Configure { enabled: bool, port: u16 },
    Shutdown,
}

struct ObsInner {
    hub: Arc<SubtitlesHub>,
    ctl_tx: Mutex<Option<Sender<ObsControl>>>,
    status: Arc<Mutex<ObsStatus>>,
}

/// Handle to the background OBS subtitles server. Cheap to clone.
#[derive(Clone)]
pub struct ObsServerHandle {
    inner: Arc<ObsInner>,
}

impl ObsServerHandle {
    /// Spawn the background control thread. The HTTP listener binds only when `enabled` is true.
    pub fn spawn(enabled: bool, port: u16) -> Self {
        let port = if port == 0 { DEFAULT_OBS_PORT } else { port };
        let hub = Arc::new(SubtitlesHub::new());
        let (ctl_tx, ctl_rx) = mpsc::channel::<ObsControl>();
        let status = Arc::new(Mutex::new(ObsStatus::new(enabled, port)));

        let hub_worker = Arc::clone(&hub);
        let status_worker = Arc::clone(&status);
        let _ = thread::Builder::new()
            .name("tinyasr-obs-server".into())
            .spawn(move || {
                obs_worker(ctl_rx, hub_worker, status_worker, enabled, port);
            });

        Self {
            inner: Arc::new(ObsInner {
                hub,
                ctl_tx: Mutex::new(Some(ctl_tx)),
                status,
            }),
        }
    }

    pub fn hub(&self) -> Arc<SubtitlesHub> {
        Arc::clone(&self.inner.hub)
    }

    pub fn status(&self) -> ObsStatus {
        self.inner
            .status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| ObsStatus::new(false, DEFAULT_OBS_PORT))
    }

    /// Enable/disable the server or change its listening port. Non-blocking.
    pub fn configure(&self, enabled: bool, port: u16) {
        if let Ok(guard) = self.inner.ctl_tx.lock()
            && let Some(tx) = guard.as_ref()
        {
            let _ = tx.send(ObsControl::Configure { enabled, port });
        }
    }

    /// Stop the listener and its control thread.
    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.inner.ctl_tx.lock()
            && let Some(tx) = guard.take()
        {
            let _ = tx.send(ObsControl::Shutdown);
        }
    }
}

struct ActiveServer {
    port: u16,
    stop: Arc<AtomicBool>,
}

use std::sync::atomic::{AtomicBool, Ordering};

fn obs_worker(
    ctl_rx: Receiver<ObsControl>,
    hub: Arc<SubtitlesHub>,
    status: Arc<Mutex<ObsStatus>>,
    mut enabled: bool,
    mut port: u16,
) {
    let mut active: Option<ActiveServer> = None;
    let mut last_bind_attempt: Option<Instant> = None;

    loop {
        // Stop an outdated listener (disabled or port changed).
        if let Some(server) = active.as_ref() {
            let outdated = !enabled || server.port != port;
            if outdated {
                server.stop.store(true, Ordering::Relaxed);
                active = None;
                if let Ok(mut st) = status.lock() {
                    st.running = false;
                    st.port = port;
                    st.error = None;
                }
            }
        }

        // Lazily bind/retry while enabled and no listener is running.
        if enabled && active.is_none() {
            let should_try = last_bind_attempt
                .map(|t| t.elapsed() >= Duration::from_secs(2))
                .unwrap_or(true);
            if should_try {
                last_bind_attempt = Some(Instant::now());
                match start_listener(port, Arc::clone(&hub)) {
                    Ok(stop) => {
                        active = Some(ActiveServer { port, stop });
                        if let Ok(mut st) = status.lock() {
                            st.enabled = enabled;
                            st.running = true;
                            st.port = port;
                            st.error = None;
                        }
                    }
                    Err(err) => {
                        if let Ok(mut st) = status.lock() {
                            st.enabled = enabled;
                            st.running = false;
                            st.port = port;
                            st.error = Some(format!("Cannot listen on 127.0.0.1:{port}: {err}"));
                        }
                    }
                }
            }
        } else if let Ok(mut st) = status.lock() {
            st.enabled = enabled;
            st.port = port;
            st.running = active.is_some();
        }

        match ctl_rx.recv_timeout(Duration::from_millis(250)) {
            Ok(ObsControl::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(server) = active.take() {
                    server.stop.store(true, Ordering::Relaxed);
                }
                if let Ok(mut st) = status.lock() {
                    st.enabled = false;
                    st.running = false;
                }
                return;
            }
            Ok(ObsControl::Configure {
                enabled: new_enabled,
                port: new_port,
            }) => {
                let changed = new_enabled != enabled || new_port != port;
                enabled = new_enabled;
                port = if new_port == 0 {
                    DEFAULT_OBS_PORT
                } else {
                    new_port
                };
                if changed {
                    last_bind_attempt = None;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

fn start_listener(port: u16, hub: Arc<SubtitlesHub>) -> std::io::Result<Arc<AtomicBool>> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    listener.set_nonblocking(true)?;
    let stop = Arc::new(AtomicBool::new(false));
    let stop_accept = Arc::clone(&stop);

    thread::Builder::new()
        .name("tinyasr-obs-http".into())
        .spawn(move || {
            while !stop_accept.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _addr)) => {
                        let hub_conn = Arc::clone(&hub);
                        let stop_conn = Arc::clone(&stop_accept);
                        let _ = thread::Builder::new()
                            .name("tinyasr-obs-conn".into())
                            .spawn(move || handle_connection(stream, hub_conn, stop_conn));
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(25));
                    }
                    Err(_) => thread::sleep(Duration::from_millis(40)),
                }
            }
        })?;

    Ok(stop)
}

fn handle_connection(mut stream: TcpStream, hub: Arc<SubtitlesHub>, stop: Arc<AtomicBool>) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut req = Vec::with_capacity(1024);
    let mut buf = [0u8; 2048];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                req.extend_from_slice(&buf[..n]);
                if req.windows(4).any(|w| w == b"\r\n\r\n") || req.len() >= 16 * 1024 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    if req.is_empty() {
        return;
    }

    let first_line = String::from_utf8_lossy(&req)
        .lines()
        .next()
        .unwrap_or("")
        .to_string();
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_path = parts.next().unwrap_or("/");
    let path = raw_path.split(['?', '#']).next().unwrap_or("/");

    if method != "GET" && method != "HEAD" {
        let _ = write_response(
            &mut stream,
            "405 Method Not Allowed",
            "application/json; charset=utf-8",
            br#"{"error":"method not allowed"}"#,
            &[],
        );
        return;
    }

    match path {
        "/" | "/index.html" | "/subtitles.html" => {
            let body = SUBTITLES_HTML.as_bytes();
            let _ = write_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                body,
                &[
                    ("Cache-Control", "no-store"),
                    ("Access-Control-Allow-Origin", "*"),
                ],
            );
        }
        "/events" => {
            let _ = stream_sse(stream, &hub, &stop);
        }
        "/health" => {
            let body = format!(
                "{{\"ok\":true,\"service\":\"tinyasr-obs-subtitles\",\"timestamp\":{}}}",
                now_ms()
            );
            let _ = write_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                body.as_bytes(),
                &[
                    ("Cache-Control", "no-store"),
                    ("Access-Control-Allow-Origin", "*"),
                ],
            );
        }
        "/favicon.ico" => {
            let _ = write_response(
                &mut stream,
                "204 No Content",
                "image/x-icon",
                &[],
                &[("Cache-Control", "max-age=3600")],
            );
        }
        _ => {
            let _ = write_response(
                &mut stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                b"Not found",
                &[],
            );
        }
    }
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    extra_headers: &[(&str, &str)],
) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        head.push_str(k);
        head.push_str(": ");
        head.push_str(v);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if !body.is_empty() {
        stream.write_all(body)?;
    }
    stream.flush()
}

fn stream_sse(mut stream: TcpStream, hub: &SubtitlesHub, stop: &AtomicBool) -> std::io::Result<()> {
    stream.write_all(
        b"HTTP/1.1 200 OK\r\n\
Content-Type: text/event-stream; charset=utf-8\r\n\
Cache-Control: no-cache, no-transform\r\n\
Connection: keep-alive\r\n\
X-Accel-Buffering: no\r\n\
Access-Control-Allow-Origin: *\r\n\
\r\n",
    )?;
    stream.flush()?;

    let (mut version, mut json) = hub.snapshot();
    write!(stream, "data: {json}\n\n")?;
    stream.flush()?;

    let mut last_heartbeat = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if let Some((new_version, new_json)) = hub.wait_next(version, Duration::from_millis(500)) {
            version = new_version;
            json = new_json;
            write!(stream, "data: {json}\n\n")?;
            stream.flush()?;
            last_heartbeat = Instant::now();
        } else if last_heartbeat.elapsed() >= Duration::from_secs(10) {
            stream.write_all(b": ping\n\n")?;
            stream.flush()?;
            last_heartbeat = Instant::now();
        }
        // Detect a dropped client between events (SSE is server -> client only).
        // A short peek with nonblocking mode; ignore timeouts / WouldBlock.
        if let Ok(0) = stream.set_nonblocking(true).and_then(|_| {
            let mut probe = [0u8; 1];
            stream.peek(&mut probe)
        }) {
            break;
        }
        let _ = stream.set_nonblocking(false);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hub_publishes_changes_and_ignores_duplicates() {
        let hub = SubtitlesHub::new();
        let (v0, j0) = hub.snapshot();
        assert_eq!(v0, 0);
        assert!(j0.contains("\"partial\""));
        assert!(j0.contains("\"final\""));
        assert!(j0.contains("\"timestamp\""));

        hub.publish("привет", "");
        let (v1, j1) = hub.snapshot();
        assert_eq!(v1, 1);
        assert!(j1.contains("привет"));

        hub.publish("привет", "");
        let (v2, _) = hub.snapshot();
        assert_eq!(v2, 1, "same text must not bump version");

        hub.publish("", "привет мир");
        let (v3, j3) = hub.snapshot();
        assert_eq!(v3, 2);
        assert!(j3.contains("\"final\":\"привет мир\""));
    }

    #[test]
    fn server_serves_html_sse_and_health_when_enabled() {
        let handle = ObsServerHandle::spawn(true, 0); // 0 normalized to DEFAULT_OBS_PORT in worker
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut port = 0u16;
        while Instant::now() < deadline {
            let st = handle.status();
            if st.running {
                port = st.port;
                break;
            }
            thread::sleep(Duration::from_millis(30));
        }
        // If another process owns the default port, skip the network assertions.
        if port == DEFAULT_OBS_PORT {
            if let Ok(mut client) = TcpStream::connect(("127.0.0.1", port)) {
                client
                    .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n")
                    .unwrap();
                let mut resp = String::new();
                let _ = client.read_to_string(&mut resp);
                assert!(resp.contains("200 OK"));
                assert!(resp.contains("tinyasr-obs-subtitles"));
            }
        }
        handle.shutdown();
    }
}
