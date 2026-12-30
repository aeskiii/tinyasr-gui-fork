use crate::audio::{LiveAudioParams, start_mic_capture};
use crate::obs::{ObsServerHandle, SubtitlesHub};
use crate::settings::AppSettings;
use crate::typer::{ActiveWindowInfo, DictationInjector, format_words};
use anyhow::{Context, Result, anyhow};
use flate2::read::GzDecoder;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionMode {
    /// Actively dictating and writing recognized text into any focused external program.
    WriteExternal,
    /// Testing microphone and ASR inside the GUI preview only (does not type into external apps).
    TestPreviewOnly,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EngineStatus {
    NoModelInstalled,
    Idle,
    LoadingModel(String),
    Listening(SessionMode),
    Error(String),
}

impl EngineStatus {
    pub fn is_listening(&self) -> bool {
        matches!(self, Self::Listening(_))
    }

    pub fn is_writing_external(&self) -> bool {
        matches!(self, Self::Listening(SessionMode::WriteExternal))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptSegment {
    pub text: String,
    pub lang: String,
    pub timestamp_label: String,
}

#[derive(Debug, Clone)]
pub struct EngineSnapshot {
    pub status: EngineStatus,
    pub loaded_model_file: Option<String>,
    pub model_load_ms: u64,
    pub model_langs: Vec<String>,
    pub active_lang: String,
    pub active_mic_name: String,
    pub active_mic_rate: u32,
    pub partial_open: String,
    pub partial_tail: String,
    pub segments: Vec<TranscriptSegment>,
    pub last_eou_prob: Option<f32>,
    pub active_window: ActiveWindowInfo,
    pub words_written_count: usize,
}

impl Default for EngineSnapshot {
    fn default() -> Self {
        Self {
            status: EngineStatus::NoModelInstalled,
            loaded_model_file: None,
            model_load_ms: 0,
            model_langs: Vec::new(),
            active_lang: String::new(),
            active_mic_name: String::new(),
            active_mic_rate: 0,
            partial_open: String::new(),
            partial_tail: String::new(),
            segments: Vec::new(),
            last_eou_prob: None,
            active_window: ActiveWindowInfo::default(),
            words_written_count: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub enum EngineCommand {
    PreloadModel,
    Start(SessionMode),
    Stop,
    ToggleWriteExternal,
    UpdateSettings(Box<AppSettings>),
    ClearTranscript,
    Shutdown,
}

#[derive(Clone)]
pub struct EngineHandle {
    cmd_tx: Arc<Mutex<Sender<EngineCommand>>>,
    pub snapshot: Arc<RwLock<EngineSnapshot>>,
    pub audio_params: Arc<LiveAudioParams>,
    pub obs: ObsServerHandle,
}

impl EngineHandle {
    pub fn spawn(initial_settings: AppSettings) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let snapshot = Arc::new(RwLock::new(EngineSnapshot::default()));
        let audio_params =
            LiveAudioParams::new(initial_settings.mic_gain, initial_settings.noise_gate_db);
        let obs = ObsServerHandle::spawn(
            initial_settings.obs_server_enabled(),
            initial_settings.obs_port,
        );
        let obs_worker = obs.clone();

        let snap_clone = Arc::clone(&snapshot);
        let audio_clone = Arc::clone(&audio_params);

        let has_model = initial_settings.has_selected_model_on_disk();
        thread::Builder::new()
            .name("tinyasr-engine".into())
            .spawn(move || {
                engine_worker_loop(
                    cmd_rx,
                    initial_settings,
                    snap_clone,
                    audio_clone,
                    obs_worker,
                );
            })
            .expect("failed to spawn tinyasr-engine thread");

        let handle = Self {
            cmd_tx: Arc::new(Mutex::new(cmd_tx)),
            snapshot,
            audio_params,
            obs,
        };
        if has_model {
            let _ = handle.send(EngineCommand::PreloadModel);
        }
        handle
    }

    pub fn send(&self, cmd: EngineCommand) -> bool {
        self.cmd_tx
            .lock()
            .map(|tx| tx.send(cmd).is_ok())
            .unwrap_or(false)
    }

    pub fn read_snapshot(&self) -> EngineSnapshot {
        self.snapshot.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn current_rms_db(&self) -> (f32, f32) {
        let rms = self.audio_params.current_rms();
        let db = if rms <= 1e-5 {
            -80.0
        } else {
            (20.0 * rms.log10()).clamp(-80.0, 0.0)
        };
        let pct = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
        (db, pct)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LoadedModelKey {
    asr_path: PathBuf,
    vad_path: PathBuf,
    threads: usize,
}

fn read_maybe_gzip_exact(path: &Path) -> Result<Vec<u8>> {
    let raw = fs::read(path).with_context(|| format!("Failed reading '{}'", path.display()))?;
    if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        let mut decoder = GzDecoder::new(&raw[..]);
        let mut unpacked = Vec::with_capacity(raw.len() * 2);
        decoder
            .read_to_end(&mut unpacked)
            .with_context(|| format!("Failed gunzipping '{}'", path.display()))?;
        Ok(unpacked)
    } else {
        Ok(raw)
    }
}

fn ensure_models_loaded(
    cached: &mut Option<(LoadedModelKey, tinyasr::Models)>,
    settings: &AppSettings,
    snapshot: &Arc<RwLock<EngineSnapshot>>,
) -> Result<()> {
    let asr_path = settings.resolve_asr_model_path().ok_or_else(|| {
        anyhow!(
            "Selected speech model '{}' not found on disk",
            settings.model_file
        )
    })?;
    let vad_path = settings
        .resolve_vad_path()
        .ok_or_else(|| anyhow!("Silero VAD (silero_vad.onnx / .gz) not found"))?;

    let want = LoadedModelKey {
        asr_path: asr_path.clone(),
        vad_path: vad_path.clone(),
        threads: settings.threads.max(1),
    };

    if let Some((have, _)) = cached
        && *have == want
    {
        return Ok(());
    }

    let display_name = settings.active_model_display_name();
    if let Ok(mut s) = snapshot.write() {
        s.status = EngineStatus::LoadingModel(display_name);
    }

    let t0 = Instant::now();
    let vad_bytes = read_maybe_gzip_exact(&vad_path)?;
    let asr_bytes = read_maybe_gzip_exact(&asr_path)?;

    let mut models = tinyasr::Models::load(tinyasr::Files {
        asr: &asr_bytes,
        vad: &vad_bytes,
    })
    .map_err(|e| anyhow!("tinyasr::Models::load failed: {e}"))?;
    models.set_threads(want.threads);

    let load_ms = t0.elapsed().as_millis() as u64;
    let langs: Vec<String> = models.langs().into_iter().map(str::to_string).collect();

    if let Ok(mut s) = snapshot.write() {
        s.loaded_model_file = Some(settings.model_file.clone());
        s.model_load_ms = load_ms;
        s.model_langs = langs;
        if matches!(s.status, EngineStatus::LoadingModel(_)) {
            s.status = EngineStatus::Idle;
        }
    }

    *cached = Some((want, models));
    Ok(())
}

enum LoopExit {
    Stopped,
    Restart(SessionMode),
    Shutdown,
}

fn engine_worker_loop(
    cmd_rx: Receiver<EngineCommand>,
    mut settings: AppSettings,
    snapshot: Arc<RwLock<EngineSnapshot>>,
    audio_params: Arc<LiveAudioParams>,
    obs: ObsServerHandle,
) {
    let mut cached_models: Option<(LoadedModelKey, tinyasr::Models)> = None;
    let mut injector = DictationInjector::new();
    let obs_hub = obs.hub();

    loop {
        let cmd = match cmd_rx.recv_timeout(Duration::from_millis(350)) {
            Ok(c) => c,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let win = injector.active_window();
                if let Ok(mut s) = snapshot.write() {
                    s.active_window = win;
                }
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };

        let mut next_start: Option<SessionMode> = None;

        match cmd {
            EngineCommand::PreloadModel => {
                if !settings.has_selected_model_on_disk() {
                    cached_models = None;
                    if let Ok(mut s) = snapshot.write() {
                        s.loaded_model_file = None;
                        s.model_langs.clear();
                        s.status = EngineStatus::NoModelInstalled;
                    }
                    obs_hub.clear();
                } else if let Err(err) =
                    ensure_models_loaded(&mut cached_models, &settings, &snapshot)
                    && let Ok(mut s) = snapshot.write()
                {
                    s.status = EngineStatus::Error(err.to_string());
                }
            }
            EngineCommand::Start(mode) => {
                if !settings.has_selected_model_on_disk() {
                    if let Ok(mut s) = snapshot.write() {
                        s.status = EngineStatus::NoModelInstalled;
                    }
                } else {
                    next_start = Some(mode);
                }
            }
            EngineCommand::ToggleWriteExternal => {
                if !settings.has_selected_model_on_disk() {
                    if let Ok(mut s) = snapshot.write() {
                        s.status = EngineStatus::NoModelInstalled;
                    }
                } else {
                    next_start = Some(if settings.work_mode.writes_to_window() {
                        SessionMode::WriteExternal
                    } else {
                        SessionMode::TestPreviewOnly
                    });
                }
            }
            EngineCommand::Stop => {
                if let Ok(mut s) = snapshot.write() {
                    s.status = if settings.has_selected_model_on_disk() {
                        EngineStatus::Idle
                    } else {
                        EngineStatus::NoModelInstalled
                    };
                    s.partial_open.clear();
                    s.partial_tail.clear();
                }
                publish_obs_snapshot(&obs_hub, &snapshot, settings.work_mode.publishes_obs());
            }
            EngineCommand::UpdateSettings(new_settings) => {
                let mut new_settings = *new_settings;
                let model_changed = new_settings.model_file != settings.model_file
                    || new_settings.threads != settings.threads
                    || new_settings.custom_models_dir != settings.custom_models_dir
                    || new_settings.custom_vad_path != settings.custom_vad_path;
                if model_changed
                    || new_settings.language.trim().is_empty()
                    || new_settings.language.eq_ignore_ascii_case("auto")
                {
                    new_settings.normalize_language();
                }
                audio_params.set_gain_and_gate(new_settings.mic_gain, new_settings.noise_gate_db);
                if new_settings.work_mode.publishes_obs() {
                    new_settings.obs_enabled = true;
                }
                obs.configure(new_settings.obs_enabled, new_settings.obs_port);
                settings = new_settings;
                if !settings.has_selected_model_on_disk() {
                    cached_models = None;
                    if let Ok(mut s) = snapshot.write() {
                        s.loaded_model_file = None;
                        s.model_langs.clear();
                        s.status = EngineStatus::NoModelInstalled;
                    }
                    obs_hub.clear();
                } else if (model_changed || cached_models.is_none())
                    && let Err(err) = ensure_models_loaded(&mut cached_models, &settings, &snapshot)
                    && let Ok(mut s) = snapshot.write()
                {
                    s.status = EngineStatus::Error(err.to_string());
                }
            }
            EngineCommand::ClearTranscript => {
                if let Ok(mut s) = snapshot.write() {
                    s.segments.clear();
                    s.partial_open.clear();
                    s.partial_tail.clear();
                    s.words_written_count = 0;
                }
                publish_obs_snapshot(&obs_hub, &snapshot, settings.work_mode.publishes_obs());
            }
            EngineCommand::Shutdown => break,
        }

        while let Some(mode) = next_start.take() {
            if let Err(err) = ensure_models_loaded(&mut cached_models, &settings, &snapshot) {
                if let Ok(mut s) = snapshot.write() {
                    s.status = EngineStatus::Error(err.to_string());
                }
                break;
            }

            let models = &cached_models.as_ref().unwrap().1;
            match run_active_session(
                models,
                mode,
                &cmd_rx,
                &mut settings,
                &snapshot,
                &audio_params,
                &mut injector,
                &obs_hub,
            ) {
                Ok(LoopExit::Stopped) => {
                    if let Ok(mut s) = snapshot.write() {
                        s.status = EngineStatus::Idle;
                        s.partial_open.clear();
                        s.partial_tail.clear();
                    }
                    publish_obs_snapshot(&obs_hub, &snapshot, settings.work_mode.publishes_obs());
                }
                Ok(LoopExit::Restart(new_mode)) => {
                    next_start = Some(new_mode);
                }
                Ok(LoopExit::Shutdown) => {
                    obs.shutdown();
                    return;
                }
                Err(err) => {
                    if let Ok(mut s) = snapshot.write() {
                        s.status = EngineStatus::Error(err.to_string());
                        s.partial_open.clear();
                        s.partial_tail.clear();
                    }
                    publish_obs_snapshot(&obs_hub, &snapshot, settings.work_mode.publishes_obs());
                }
            }
        }
    }
    obs.shutdown();
}

#[allow(clippy::too_many_arguments)]
fn code_matches(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes().zip(b.bytes()).all(|(a, b)| {
            a.eq_ignore_ascii_case(&b) || (matches!(a, b'-' | b'_') && matches!(b, b'-' | b'_'))
        })
}

/// tinyasr recognizes in exactly one language per session (it has no built-in auto-detect;
/// tinylid is a separate model not bundled with this GUI). Resolve the configured code to
/// the model's canonical code instead of silently falling back to its first language.
fn resolve_session_language(model_langs: &[&str], requested: &str) -> Result<String> {
    let req = requested.trim();
    if req.is_empty() || req.eq_ignore_ascii_case("auto") {
        return Err(anyhow!(
            "Recognition language is not selected. Choose one of: {}",
            model_langs.join(", ")
        ));
    }
    if let Some(found) = model_langs.iter().find(|m| code_matches(m, req)) {
        return Ok((*found).to_string());
    }
    if let Some(found) = model_langs.iter().find(|m| {
        m.split(['-', '_'])
            .next()
            .is_some_and(|base| code_matches(base, req))
    }) {
        return Ok((*found).to_string());
    }
    Err(anyhow!(
        "Language '{}' is not supported by the loaded model. Supported: {}",
        req,
        model_langs.join(", ")
    ))
}

#[allow(clippy::too_many_arguments)]
fn run_active_session(
    models: &tinyasr::Models,
    mode: SessionMode,
    cmd_rx: &Receiver<EngineCommand>,
    settings: &mut AppSettings,
    snapshot: &Arc<RwLock<EngineSnapshot>>,
    audio_params: &Arc<LiveAudioParams>,
    injector: &mut DictationInjector,
    obs_hub: &SubtitlesHub,
) -> Result<LoopExit> {
    let model_langs = models.langs();
    let session_lang = resolve_session_language(&model_langs, &settings.language)?;

    let (pcm_tx, pcm_rx) = mpsc::channel::<Vec<f32>>();
    audio_params.set_gain_and_gate(settings.mic_gain, settings.noise_gate_db);

    let capture = start_mic_capture(
        settings.selected_mic.as_deref(),
        Arc::clone(audio_params),
        Some(pcm_tx),
    )?;

    let opts = tinyasr::Options {
        clock: None,
        decode_rtf: 0.1,
        beam: settings.beam_size.max(1),
        low_cpu: settings.low_cpu,
    };

    let mut session = tinyasr::Session::new(models, &session_lang, opts)
        .map_err(|e| anyhow!("tinyasr::Session::new failed: {e}"))?;
    injector.reset_session();

    if let Ok(mut s) = snapshot.write() {
        s.status = EngineStatus::Listening(mode);
        s.active_lang = session.lang().to_string();
        s.active_mic_name = capture.device_name.clone();
        s.active_mic_rate = capture.sample_rate;
        s.partial_open.clear();
        s.partial_tail.clear();
        s.active_window = injector.active_window();
    }
    publish_obs_snapshot(obs_hub, snapshot, settings.work_mode.publishes_obs());

    if mode == SessionMode::WriteExternal {
        thread::sleep(Duration::from_millis(90));
    }

    let started_at = Instant::now();
    let mut last_win_poll = Instant::now();
    let mut exit_reason = LoopExit::Stopped;

    loop {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                EngineCommand::PreloadModel => {}
                EngineCommand::Stop => {
                    exit_reason = LoopExit::Stopped;
                    return finish_session(
                        capture,
                        pcm_rx,
                        &mut session,
                        mode,
                        settings,
                        snapshot,
                        audio_params,
                        injector,
                        obs_hub,
                        started_at,
                        exit_reason,
                    );
                }
                EngineCommand::ToggleWriteExternal => {
                    if settings.work_mode.writes_to_window() && mode != SessionMode::WriteExternal {
                        exit_reason = LoopExit::Restart(SessionMode::WriteExternal);
                    } else {
                        exit_reason = LoopExit::Stopped;
                    }
                    return finish_session(
                        capture,
                        pcm_rx,
                        &mut session,
                        mode,
                        settings,
                        snapshot,
                        audio_params,
                        injector,
                        obs_hub,
                        started_at,
                        exit_reason,
                    );
                }
                EngineCommand::Start(new_mode) => {
                    if new_mode != mode {
                        exit_reason = LoopExit::Restart(new_mode);
                        return finish_session(
                            capture,
                            pcm_rx,
                            &mut session,
                            mode,
                            settings,
                            snapshot,
                            audio_params,
                            injector,
                            obs_hub,
                            started_at,
                            exit_reason,
                        );
                    }
                }
                EngineCommand::UpdateSettings(new_settings) => {
                    let new_settings = *new_settings;
                    let requires_restart = new_settings.selected_mic != settings.selected_mic
                        || new_settings.model_file != settings.model_file
                        || new_settings.language != settings.language
                        || new_settings.beam_size != settings.beam_size
                        || new_settings.threads != settings.threads
                        || new_settings.low_cpu != settings.low_cpu
                        || new_settings.custom_models_dir != settings.custom_models_dir
                        || new_settings.custom_vad_path != settings.custom_vad_path;

                    audio_params
                        .set_gain_and_gate(new_settings.mic_gain, new_settings.noise_gate_db);
                    *settings = new_settings;

                    if requires_restart {
                        exit_reason = LoopExit::Restart(mode);
                        return finish_session(
                            capture,
                            pcm_rx,
                            &mut session,
                            mode,
                            settings,
                            snapshot,
                            audio_params,
                            injector,
                            obs_hub,
                            started_at,
                            exit_reason,
                        );
                    }
                }
                EngineCommand::ClearTranscript => {
                    if let Ok(mut s) = snapshot.write() {
                        s.segments.clear();
                        s.partial_open.clear();
                        s.partial_tail.clear();
                        s.words_written_count = 0;
                    }
                }
                EngineCommand::Shutdown => {
                    exit_reason = LoopExit::Shutdown;
                    return finish_session(
                        capture,
                        pcm_rx,
                        &mut session,
                        mode,
                        settings,
                        snapshot,
                        audio_params,
                        injector,
                        obs_hub,
                        started_at,
                        exit_reason,
                    );
                }
            }
        }

        match pcm_rx.recv_timeout(Duration::from_millis(35)) {
            Ok(mut batch) => {
                while let Ok(more) = pcm_rx.try_recv() {
                    batch.extend_from_slice(&more);
                    if batch.len() >= 640 * 8 {
                        break;
                    }
                }
                let events = session.push(&batch);
                handle_asr_events(
                    &events,
                    session.lang(),
                    mode,
                    settings,
                    snapshot,
                    injector,
                    obs_hub,
                    started_at,
                );
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        if last_win_poll.elapsed() >= Duration::from_millis(250) {
            last_win_poll = Instant::now();
            let win = injector.active_window();
            if let Ok(mut s) = snapshot.write() {
                s.active_window = win;
            }
        }
    }

    finish_session(
        capture,
        pcm_rx,
        &mut session,
        mode,
        settings,
        snapshot,
        audio_params,
        injector,
        obs_hub,
        started_at,
        exit_reason,
    )
}

#[allow(clippy::too_many_arguments)]
fn finish_session(
    capture: crate::audio::ActiveMicCapture,
    pcm_rx: Receiver<Vec<f32>>,
    session: &mut tinyasr::Session<'_>,
    mode: SessionMode,
    settings: &AppSettings,
    snapshot: &Arc<RwLock<EngineSnapshot>>,
    audio_params: &Arc<LiveAudioParams>,
    injector: &mut DictationInjector,
    obs_hub: &SubtitlesHub,
    started_at: Instant,
    exit_reason: LoopExit,
) -> Result<LoopExit> {
    drop(capture);
    let mut tail_pcm = Vec::new();
    while let Ok(chunk) = pcm_rx.try_recv() {
        tail_pcm.extend_from_slice(&chunk);
    }
    let mut final_events = Vec::new();
    if !tail_pcm.is_empty() {
        final_events.extend(session.push(&tail_pcm));
    }
    final_events.extend(session.finish());
    handle_asr_events(
        &final_events,
        session.lang(),
        mode,
        settings,
        snapshot,
        injector,
        obs_hub,
        started_at,
    );
    publish_obs_snapshot(obs_hub, snapshot, settings.work_mode.publishes_obs());
    audio_params.set_gain_and_gate(settings.mic_gain, settings.noise_gate_db);
    Ok(exit_reason)
}

/// Push the latest partial + last two finalized lines to OBS subtitle subscribers.
/// When the active work mode excludes OBS, any stale subtitles are cleared instead.
fn publish_obs_snapshot(
    obs_hub: &SubtitlesHub,
    snapshot: &Arc<RwLock<EngineSnapshot>>,
    enabled: bool,
) {
    if !enabled {
        obs_hub.clear();
        return;
    }
    let Ok(s) = snapshot.read() else {
        return;
    };
    let partial = [s.partial_open.trim(), s.partial_tail.trim()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let final_text = s
        .segments
        .iter()
        .rev()
        .take(2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|seg| seg.text.trim())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    obs_hub.publish(&partial, &final_text);
}

#[allow(clippy::too_many_arguments)]
fn handle_asr_events(
    events: &[tinyasr::Event],
    current_lang: &str,
    mode: SessionMode,
    settings: &AppSettings,
    snapshot: &Arc<RwLock<EngineSnapshot>>,
    injector: &mut DictationInjector,
    obs_hub: &SubtitlesHub,
    started_at: Instant,
) {
    if events.is_empty() {
        return;
    }

    let write_external = mode == SessionMode::WriteExternal && settings.work_mode.writes_to_window();
    let mut text_changed = false;
    for ev in events {
        match ev {
            tinyasr::Event::Partial { open, tail } => {
                let open_str = format_words(open, false);
                let tail_str = format_words(tail, false);
                if write_external
                    && let Err(e) = injector.on_partial(open, tail, settings)
                {
                    eprintln!("[tinyasr-gui] Partial typing warning: {e}");
                }
                if let Ok(mut s) = snapshot.write() {
                    s.partial_open = open_str;
                    s.partial_tail = tail_str;
                    s.active_lang = current_lang.to_string();
                }
                text_changed = true;
            }
            tinyasr::Event::Commit(words) => {
                let text = format_words(words, settings.strip_trailing_period);
                if text.is_empty() {
                    continue;
                }
                if write_external
                    && let Err(e) = injector.on_commit(words, settings)
                {
                    eprintln!("[tinyasr-gui] Commit typing warning: {e}");
                }
                let secs = started_at.elapsed().as_secs();
                let stamp = format!("{:02}:{:02}", secs / 60, secs % 60);
                if let Ok(mut s) = snapshot.write() {
                    s.partial_open.clear();
                    s.partial_tail.clear();
                    s.active_lang = current_lang.to_string();
                    if write_external {
                        s.words_written_count += words.len();
                    }
                    s.segments.push(TranscriptSegment {
                        text,
                        lang: current_lang.to_string(),
                        timestamp_label: stamp,
                    });
                    if s.segments.len() > 200 {
                        let drop_n = s.segments.len() - 200;
                        s.segments.drain(..drop_n);
                    }
                }
                text_changed = true;
            }
            tinyasr::Event::Replace(words) => {
                let text = format_words(words, settings.strip_trailing_period);
                if text.is_empty() {
                    continue;
                }
                let secs = started_at.elapsed().as_secs();
                let stamp = format!("{:02}:{:02}", secs / 60, secs % 60);
                if let Ok(mut s) = snapshot.write() {
                    s.partial_open.clear();
                    s.partial_tail.clear();
                    s.segments = vec![TranscriptSegment {
                        text,
                        lang: current_lang.to_string(),
                        timestamp_label: stamp,
                    }];
                }
                text_changed = true;
            }
            tinyasr::Event::Eou { p, .. } => {
                if let Ok(mut s) = snapshot.write() {
                    s.last_eou_prob = Some(*p);
                }
            }
        }
    }
    if text_changed {
        publish_obs_snapshot(obs_hub, snapshot, settings.work_mode.publishes_obs());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;

    #[test]
    fn engine_status_helpers_and_rms_db_scale_work_correctly() {
        assert!(!EngineStatus::Idle.is_listening());
        assert!(!EngineStatus::NoModelInstalled.is_writing_external());
        assert!(EngineStatus::Listening(SessionMode::TestPreviewOnly).is_listening());
        assert!(!EngineStatus::Listening(SessionMode::TestPreviewOnly).is_writing_external());
        assert!(EngineStatus::Listening(SessionMode::WriteExternal).is_listening());
        assert!(EngineStatus::Listening(SessionMode::WriteExternal).is_writing_external());

        let empty_dir =
            std::env::temp_dir().join(format!("tinyasr-eng-rms-{}", std::process::id()));
        let _ = fs::remove_dir_all(&empty_dir);
        let s = AppSettings {
            custom_models_dir: empty_dir.to_string_lossy().to_string(),
            ..AppSettings::default()
        };
        let handle = EngineHandle::spawn(s);
        let (db, pct) = handle.current_rms_db();
        assert_eq!(db, -80.0);
        assert_eq!(pct, 0.0);

        // Sending Start/Toggle/Clear/Stop when no model is installed keeps status NoModelInstalled
        assert!(handle.send(EngineCommand::ToggleWriteExternal));
        assert!(handle.send(EngineCommand::ClearTranscript));
        assert!(handle.send(EngineCommand::Stop));
        thread::sleep(Duration::from_millis(60));
        assert_eq!(
            handle.read_snapshot().status,
            EngineStatus::NoModelInstalled
        );
        assert!(handle.send(EngineCommand::Shutdown));
    }

    #[test]
    fn read_maybe_gzip_exact_handles_plain_gzip_and_missing_files() {
        let dir = std::env::temp_dir().join(format!("tinyasr-eng-gz-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let payload = b"tinyasr-binary-test-payload";
        let plain = dir.join("plain.bin");
        fs::write(&plain, payload).unwrap();
        assert_eq!(read_maybe_gzip_exact(&plain).unwrap(), payload);

        let gz = dir.join("packed.bin.gz");
        {
            let f = fs::File::create(&gz).unwrap();
            let mut enc = GzEncoder::new(f, Compression::fast());
            enc.write_all(payload).unwrap();
            enc.finish().unwrap();
        }
        assert_eq!(read_maybe_gzip_exact(&gz).unwrap(), payload);
        assert!(read_maybe_gzip_exact(&dir.join("missing.bin")).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
