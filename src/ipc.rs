use crate::engine::{EngineCommand, EngineHandle, EngineStatus, SessionMode};
use crate::settings::AppSettings;
use anyhow::{Context, Result, anyhow};
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::thread;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcRequest {
    Toggle,
    Start,
    Stop,
    Status,
    ShowWindow,
    Quit,
}

impl IpcRequest {
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Status => "status",
            Self::ShowWindow => "show",
            Self::Quit => "quit",
        }
    }

    pub fn from_wire(line: &str) -> Option<Self> {
        match line.trim() {
            "toggle" => Some(Self::Toggle),
            "start" => Some(Self::Start),
            "stop" => Some(Self::Stop),
            "status" => Some(Self::Status),
            "show" => Some(Self::ShowWindow),
            "quit" => Some(Self::Quit),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliAction {
    RunGui,
    Send(IpcRequest),
    Help,
    Version,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcUiEvent {
    ShowWindow,
    HideWindowIfVisible,
    PromptNeedModel,
    Quit,
}

/// Returns `true` when running inside a Linux Wayland session.
pub fn is_wayland_session() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v.eq_ignore_ascii_case("wayland"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

pub fn parse_cli_args<I, S>(args: I) -> Result<CliAction>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut iter = args.into_iter();
    let _program = iter.next();
    let Some(first) = iter.next() else {
        return Ok(CliAction::RunGui);
    };
    let flag = first.as_ref();
    if iter.next().is_some() {
        return Err(anyhow!(
            "Unexpected extra argument(s). Run `tinyasr-gui-dictate --help` for usage."
        ));
    }
    match flag {
        "--toggle" | "-t" => Ok(CliAction::Send(IpcRequest::Toggle)),
        "--start" => Ok(CliAction::Send(IpcRequest::Start)),
        "--stop" => Ok(CliAction::Send(IpcRequest::Stop)),
        "--status" => Ok(CliAction::Send(IpcRequest::Status)),
        "--show" => Ok(CliAction::Send(IpcRequest::ShowWindow)),
        "--quit" => Ok(CliAction::Send(IpcRequest::Quit)),
        "--help" | "-h" => Ok(CliAction::Help),
        "--version" | "-V" => Ok(CliAction::Version),
        other => Err(anyhow!(
            "Unknown option '{other}'. Run `tinyasr-gui-dictate --help` for usage."
        )),
    }
}

pub fn cli_help_text() -> String {
    format!(
        "TinyASR Studio {ver} — Offline voice-to-text & universal dictation

USAGE:
    tinyasr-gui-dictate [OPTION]

OPTIONS:
    (none)           Launch TinyASR Studio (or focus existing window if already running)
    -t, --toggle     Toggle dictation in the active window (same action as the tray item)
        --start      Start dictation in the active window
        --stop       Stop active dictation
        --status     Print current engine status (idle, writing, testing, loading, no-model, error)
        --show       Open and focus the TinyASR Studio window
        --quit       Cleanly quit the running TinyASR Studio instance
    -h, --help       Show this help message
    -V, --version    Show version information

WAYLAND COMPOSITOR KEYBIND EXAMPLES:
    niri (~/.config/niri/config.kdl):
        F9 {{ spawn \"tinyasr-gui-dictate\" \"--toggle\"; }}

    Hyprland (~/.config/hypr/hyprland.conf):
        bind = , F9, exec, tinyasr-gui-dictate --toggle

    Sway (~/.config/sway/config):
        bindsym F9 exec tinyasr-gui-dictate --toggle
",
        ver = env!("CARGO_PKG_VERSION")
    )
}

fn handle_request(
    req: IpcRequest,
    engine: &EngineHandle,
    live_settings: &Arc<RwLock<AppSettings>>,
    ui_tx: &UnboundedSender<IpcUiEvent>,
) -> String {
    match req {
        IpcRequest::Toggle => {
            let (has_model, hide_on_start) = live_settings
                .read()
                .map(|s| (s.has_selected_model_on_disk(), s.hide_on_start_writing))
                .unwrap_or((false, true));
            if !has_model {
                let _ = ui_tx.send(IpcUiEvent::PromptNeedModel);
                return "no-model".to_string();
            }
            let was_writing = engine.read_snapshot().status.is_writing_external();
            if !was_writing && hide_on_start {
                let _ = ui_tx.send(IpcUiEvent::HideWindowIfVisible);
            }
            engine.send(EngineCommand::ToggleWriteExternal);
            if was_writing {
                "stopped".to_string()
            } else {
                "started".to_string()
            }
        }
        IpcRequest::Start => {
            let (has_model, hide_on_start) = live_settings
                .read()
                .map(|s| (s.has_selected_model_on_disk(), s.hide_on_start_writing))
                .unwrap_or((false, true));
            if !has_model {
                let _ = ui_tx.send(IpcUiEvent::PromptNeedModel);
                return "no-model".to_string();
            }
            if engine.read_snapshot().status.is_writing_external() {
                return "already-writing".to_string();
            }
            if hide_on_start {
                let _ = ui_tx.send(IpcUiEvent::HideWindowIfVisible);
            }
            engine.send(EngineCommand::Start(SessionMode::WriteExternal));
            "started".to_string()
        }
        IpcRequest::Stop => {
            engine.send(EngineCommand::Stop);
            "stopped".to_string()
        }
        IpcRequest::Status => {
            let snap = engine.read_snapshot();
            match snap.status {
                EngineStatus::NoModelInstalled => "no-model",
                EngineStatus::Idle => "idle",
                EngineStatus::LoadingModel(_) => "loading",
                EngineStatus::Listening(SessionMode::WriteExternal) => "writing",
                EngineStatus::Listening(SessionMode::TestPreviewOnly) => "testing",
                EngineStatus::Error(_) => "error",
            }
            .to_string()
        }
        IpcRequest::ShowWindow => {
            let _ = ui_tx.send(IpcUiEvent::ShowWindow);
            "shown".to_string()
        }
        IpcRequest::Quit => {
            let _ = ui_tx.send(IpcUiEvent::Quit);
            "quitting".to_string()
        }
    }
}

// ---------------------------------------------------------------------------
// Unix Domain Socket IPC (Linux / macOS / BSD) — `$XDG_RUNTIME_DIR`, mode 0600
// ---------------------------------------------------------------------------
#[cfg(unix)]
mod platform {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::time::Duration;

    unsafe extern "C" {
        fn geteuid() -> u32;
        fn umask(mask: u32) -> u32;
    }

    pub fn default_socket_path() -> PathBuf {
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR")
            && !dir.is_empty()
        {
            return PathBuf::from(dir).join("tinyasr-gui.sock");
        }
        let uid = unsafe { geteuid() };
        std::env::temp_dir()
            .join(format!("tinyasr-gui-{uid}"))
            .join("tinyasr-gui.sock")
    }

    pub fn send_request_to(path: &Path, req: IpcRequest) -> Result<String> {
        let mut stream = UnixStream::connect(path).with_context(|| {
            format!(
                "tinyasr-gui is not running (could not connect to '{}')",
                path.display()
            )
        })?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

        writeln!(stream, "{}", req.as_wire())?;
        stream.flush()?;

        let mut reader = BufReader::new(stream);
        let mut resp = String::new();
        reader.read_line(&mut resp)?;
        Ok(resp.trim().to_string())
    }

    pub fn send_request(req: IpcRequest) -> Result<String> {
        send_request_to(&default_socket_path(), req)
    }

    pub struct IpcServerHandle {
        socket_path: PathBuf,
    }

    impl IpcServerHandle {
        pub fn start(
            engine: EngineHandle,
            live_settings: Arc<RwLock<AppSettings>>,
            ui_tx: UnboundedSender<IpcUiEvent>,
        ) -> Result<Self> {
            Self::start_at(default_socket_path(), engine, live_settings, ui_tx)
        }

        pub fn start_at(
            socket_path: PathBuf,
            engine: EngineHandle,
            live_settings: Arc<RwLock<AppSettings>>,
            ui_tx: UnboundedSender<IpcUiEvent>,
        ) -> Result<Self> {
            if let Some(parent) = socket_path.parent() {
                if !parent.exists() {
                    fs::create_dir_all(parent)?;
                    // Restrict fallback /tmp/tinyasr-gui-<uid> directory to current user only
                    if parent
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("tinyasr-gui-"))
                    {
                        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
                    }
                } else if parent
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("tinyasr-gui-"))
                {
                    let uid = unsafe { geteuid() };
                    let meta = fs::symlink_metadata(parent)?;
                    if meta.file_type().is_symlink() || meta.uid() != uid {
                        return Err(anyhow!(
                            "Refusing to use untrusted IPC directory '{}'",
                            parent.display()
                        ));
                    }
                }
            }

            // Remove stale socket file if no active instance responds
            if socket_path.exists() {
                if UnixStream::connect(&socket_path).is_ok() {
                    return Err(anyhow!("Another tinyasr-gui instance is already running"));
                }
                let _ = fs::remove_file(&socket_path);
            }

            // Bind with umask(0o177) so the socket inode is created strictly 0600 from birth
            let prev_mask = unsafe { umask(0o177) };
            let bind_res = UnixListener::bind(&socket_path);
            unsafe {
                umask(prev_mask);
            }
            let listener = bind_res.with_context(|| {
                format!("Failed binding IPC socket '{}'", socket_path.display())
            })?;
            let _ = fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600));

            let sp = socket_path.clone();
            thread::Builder::new()
                .name("tinyasr-ipc".into())
                .spawn(move || {
                    for stream in listener.incoming() {
                        let Ok(mut stream) = stream else {
                            continue;
                        };
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

                        let mut line = String::new();
                        let read_ok = {
                            let mut reader = BufReader::new(&stream);
                            reader.read_line(&mut line).is_ok()
                        };
                        if !read_ok {
                            continue;
                        }

                        let reply = match IpcRequest::from_wire(&line) {
                            Some(req) => handle_request(req, &engine, &live_settings, &ui_tx),
                            None => "error: unknown command".to_string(),
                        };
                        let _ = writeln!(stream, "{reply}");
                        let _ = stream.flush();
                    }
                    let _ = fs::remove_file(&sp);
                })
                .context("Failed spawning tinyasr-ipc thread")?;

            Ok(Self { socket_path })
        }

        pub fn cleanup(&self) {
            let _ = fs::remove_file(&self.socket_path);
        }
    }

    impl Drop for IpcServerHandle {
        fn drop(&mut self) {
            self.cleanup();
        }
    }
}

// ---------------------------------------------------------------------------
// Windows Named Pipe IPC (`\\.\pipe\tinyasr-gui-<user>`)
// ---------------------------------------------------------------------------
#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::ffi::c_void;
    use std::fs::OpenOptions;

    const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
    const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
    const PIPE_WAIT: u32 = 0x0000_0000;
    const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
    const PIPE_UNLIMITED_INSTANCES: u32 = 255;
    const INVALID_HANDLE_VALUE: isize = -1;
    const ERROR_PIPE_CONNECTED: u32 = 535;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateNamedPipeW(
            lp_name: *const u16,
            dw_open_mode: u32,
            dw_pipe_mode: u32,
            n_max_instances: u32,
            n_out_buffer_size: u32,
            n_in_buffer_size: u32,
            n_default_time_out: u32,
            lp_security_attributes: *const c_void,
        ) -> isize;
        fn ConnectNamedPipe(h_named_pipe: isize, lp_overlapped: *mut c_void) -> i32;
        fn DisconnectNamedPipe(h_named_pipe: isize) -> i32;
        fn FlushFileBuffers(h_file: isize) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
        fn ReadFile(
            h_file: isize,
            lp_buffer: *mut u8,
            n_number_of_bytes_to_read: u32,
            lp_number_of_bytes_read: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn WriteFile(
            h_file: isize,
            lp_buffer: *const u8,
            n_number_of_bytes_to_write: u32,
            lp_number_of_bytes_written: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn GetLastError() -> u32;
    }

    fn pipe_name() -> String {
        let user = std::env::var("USERNAME")
            .unwrap_or_else(|_| "user".to_string())
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect::<String>();
        format!(r"\\.\pipe\tinyasr-gui-{user}")
    }

    pub fn send_request(req: IpcRequest) -> Result<String> {
        let name = pipe_name();
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&name)
            .with_context(|| format!("tinyasr-gui is not running (pipe '{name}' unavailable)"))?;
        writeln!(file, "{}", req.as_wire())?;
        file.flush()?;

        let mut reader = BufReader::new(file);
        let mut resp = String::new();
        reader.read_line(&mut resp)?;
        Ok(resp.trim().to_string())
    }

    pub struct IpcServerHandle;

    impl IpcServerHandle {
        pub fn start(
            engine: EngineHandle,
            live_settings: Arc<RwLock<AppSettings>>,
            ui_tx: UnboundedSender<IpcUiEvent>,
        ) -> Result<Self> {
            let wide_name: Vec<u16> = pipe_name().encode_utf16().chain(Some(0)).collect();
            thread::Builder::new()
                .name("tinyasr-ipc".into())
                .spawn(move || {
                    loop {
                        let handle = unsafe {
                            CreateNamedPipeW(
                                wide_name.as_ptr(),
                                PIPE_ACCESS_DUPLEX,
                                PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                                PIPE_UNLIMITED_INSTANCES,
                                4096,
                                4096,
                                0,
                                std::ptr::null(),
                            )
                        };
                        if handle == INVALID_HANDLE_VALUE {
                            break;
                        }
                        let connected = unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) };
                        if connected != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED {
                            let mut buf = [0u8; 256];
                            let mut read_len: u32 = 0;
                            let ok = unsafe {
                                ReadFile(
                                    handle,
                                    buf.as_mut_ptr(),
                                    buf.len() as u32,
                                    &mut read_len,
                                    std::ptr::null_mut(),
                                )
                            };
                            if ok != 0 && read_len > 0 {
                                let line = String::from_utf8_lossy(&buf[..read_len as usize]);
                                let reply = match IpcRequest::from_wire(&line) {
                                    Some(req) => {
                                        handle_request(req, &engine, &live_settings, &ui_tx)
                                    }
                                    None => "error: unknown command".to_string(),
                                };
                                let payload = format!("{reply}\n");
                                let mut written: u32 = 0;
                                unsafe {
                                    WriteFile(
                                        handle,
                                        payload.as_ptr(),
                                        payload.len() as u32,
                                        &mut written,
                                        std::ptr::null_mut(),
                                    );
                                    FlushFileBuffers(handle);
                                }
                            }
                            unsafe {
                                DisconnectNamedPipe(handle);
                            }
                        }
                        unsafe {
                            CloseHandle(handle);
                        }
                    }
                })
                .context("Failed spawning tinyasr-ipc thread")?;
            Ok(Self)
        }

        pub fn cleanup(&self) {}
    }
}

pub use platform::{IpcServerHandle, send_request};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_flags_for_compositor_bindings() {
        assert_eq!(parse_cli_args(["tinyasr-gui"]).unwrap(), CliAction::RunGui);
        assert_eq!(
            parse_cli_args(["tinyasr-gui", "--toggle"]).unwrap(),
            CliAction::Send(IpcRequest::Toggle)
        );
        assert_eq!(
            parse_cli_args(["tinyasr-gui", "-t"]).unwrap(),
            CliAction::Send(IpcRequest::Toggle)
        );
        assert_eq!(
            parse_cli_args(["tinyasr-gui", "--start"]).unwrap(),
            CliAction::Send(IpcRequest::Start)
        );
        assert_eq!(
            parse_cli_args(["tinyasr-gui", "--stop"]).unwrap(),
            CliAction::Send(IpcRequest::Stop)
        );
        assert_eq!(
            parse_cli_args(["tinyasr-gui", "--status"]).unwrap(),
            CliAction::Send(IpcRequest::Status)
        );
        assert_eq!(
            parse_cli_args(["tinyasr-gui", "--show"]).unwrap(),
            CliAction::Send(IpcRequest::ShowWindow)
        );
        assert_eq!(
            parse_cli_args(["tinyasr-gui", "--quit"]).unwrap(),
            CliAction::Send(IpcRequest::Quit)
        );
        assert_eq!(
            parse_cli_args(["tinyasr-gui", "--help"]).unwrap(),
            CliAction::Help
        );
        assert_eq!(
            parse_cli_args(["tinyasr-gui", "--version"]).unwrap(),
            CliAction::Version
        );
        assert!(parse_cli_args(["tinyasr-gui", "--bogus"]).is_err());
        assert!(parse_cli_args(["tinyasr-gui", "--toggle", "--extra"]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn unix_ipc_socket_enforces_0600_mode_and_dispatches_toggle_and_status() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("tinyasr-ipc-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("tinyasr-gui.sock");

        let settings = AppSettings {
            custom_models_dir: dir.join("empty-models").to_string_lossy().to_string(),
            ..AppSettings::default()
        };
        let engine = EngineHandle::spawn(settings.clone());
        let live_settings = Arc::new(RwLock::new(settings));
        let (ui_tx, mut ui_rx) = tokio::sync::mpsc::unbounded_channel();

        let server =
            platform::IpcServerHandle::start_at(sock.clone(), engine.clone(), live_settings, ui_tx)
                .unwrap();

        let mode = std::fs::metadata(&sock).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "IPC socket must be mode 0600, got {mode:o}");

        let status = platform::send_request_to(&sock, IpcRequest::Status).unwrap();
        assert_eq!(status, "no-model");

        let toggle = platform::send_request_to(&sock, IpcRequest::Toggle).unwrap();
        assert_eq!(toggle, "no-model");
        assert_eq!(ui_rx.try_recv().ok(), Some(IpcUiEvent::PromptNeedModel));

        let show = platform::send_request_to(&sock, IpcRequest::ShowWindow).unwrap();
        assert_eq!(show, "shown");
        assert_eq!(ui_rx.try_recv().ok(), Some(IpcUiEvent::ShowWindow));

        let stop = platform::send_request_to(&sock, IpcRequest::Stop).unwrap();
        assert_eq!(stop, "stopped");

        let quit = platform::send_request_to(&sock, IpcRequest::Quit).unwrap();
        assert_eq!(quit, "quitting");
        assert_eq!(ui_rx.try_recv().ok(), Some(IpcUiEvent::Quit));

        drop(server);
        assert!(!sock.exists(), "socket file should be removed on drop");
        engine.send(EngineCommand::Shutdown);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ipc_wire_protocol_roundtrips_all_requests_and_rejects_unknown() {
        for req in [
            IpcRequest::Toggle,
            IpcRequest::Start,
            IpcRequest::Stop,
            IpcRequest::Status,
            IpcRequest::ShowWindow,
            IpcRequest::Quit,
        ] {
            let wire = format!("  {} \n", req.as_wire());
            assert_eq!(IpcRequest::from_wire(&wire), Some(req));
        }
        assert_eq!(IpcRequest::from_wire("unknown"), None);
        assert_eq!(IpcRequest::from_wire(""), None);
    }

    #[cfg(unix)]
    #[test]
    fn unix_ipc_recovers_from_stale_socket_file() {
        let dir = std::env::temp_dir().join(format!("tinyasr-ipc-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("tinyasr-gui.sock");

        // Leave behind a dead/stale socket file
        std::fs::write(&sock, b"stale").unwrap();
        assert!(sock.exists());

        let settings = AppSettings {
            custom_models_dir: dir.join("empty").to_string_lossy().to_string(),
            ..AppSettings::default()
        };
        let engine = EngineHandle::spawn(settings.clone());
        let live_settings = Arc::new(RwLock::new(settings));
        let (ui_tx, _ui_rx) = tokio::sync::mpsc::unbounded_channel();

        let server =
            platform::IpcServerHandle::start_at(sock.clone(), engine.clone(), live_settings, ui_tx)
                .unwrap();
        assert_eq!(
            platform::send_request_to(&sock, IpcRequest::Status).unwrap(),
            "no-model"
        );

        drop(server);
        engine.send(EngineCommand::Shutdown);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
