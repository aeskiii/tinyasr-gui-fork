use crate::i18n::{UiLanguage, model_catalog_title, tr};
use anyhow::{Context, Result, anyhow};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const DEFAULT_REPO_URL: &str = "https://github.com/dkaraush/tinyasr";
pub const DEFAULT_RECOGNITION_LANGUAGE: &str = "ru";
// 8765 is intentionally avoided: the OpenCode Telegram notification bridge already uses it.
pub const DEFAULT_OBS_PORT: u16 = 8766;

/// Pick a working recognition language for a model from its language list.
/// Prefers Russian (for the bundled en-ru-uk model), otherwise the first language the model declares.
pub fn default_language_for_langs(langs: &[String]) -> String {
    if let Some(ru) = langs.iter().find(|l| l.eq_ignore_ascii_case("ru")) {
        return ru.clone();
    }
    langs
        .first()
        .cloned()
        .unwrap_or_else(|| DEFAULT_RECOGNITION_LANGUAGE.to_string())
}

fn language_code_matches(model_code: &str, requested: &str) -> bool {
    let same = |a: &str, b: &str| {
        a.len() == b.len()
            && a.bytes().zip(b.bytes()).all(|(a, b)| {
                a.eq_ignore_ascii_case(&b) || (matches!(a, b'-' | b'_') && matches!(b, b'-' | b'_'))
            })
    };
    same(model_code, requested)
        || model_code
            .split(['-', '_'])
            .next()
            .is_some_and(|base| same(base, requested))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TypingMode {
    /// Types finalized sentences/phrases (`Event::Commit`) at pauses — safe in every app and terminal.
    CommittedPhrases,
    /// Types live streaming words (`Event::Partial`) and refines them via smart BackSpace diffing.
    LiveStreaming,
}

impl TypingMode {
    pub fn label(self, ui_lang: UiLanguage) -> &'static str {
        let s = tr(ui_lang);
        match self {
            Self::CommittedPhrases => s.typing_mode_commit,
            Self::LiveStreaming => s.typing_mode_live,
        }
    }
}

/// Top-level operating mode: where recognized speech is delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkMode {
    /// System-wide dictation into the focused window (default).
    #[default]
    Dictation,
    /// OBS Studio subtitles only (no typing into external apps).
    Obs,
    /// Both system dictation and OBS subtitles simultaneously.
    Both,
}

impl WorkMode {
    pub const ALL: [WorkMode; 3] = [WorkMode::Dictation, WorkMode::Obs, WorkMode::Both];

    pub fn writes_to_window(self) -> bool {
        matches!(self, Self::Dictation | Self::Both)
    }

    pub fn publishes_obs(self) -> bool {
        matches!(self, Self::Obs | Self::Both)
    }

    pub fn label(self, ui_lang: UiLanguage) -> &'static str {
        let s = tr(ui_lang);
        match self {
            Self::Dictation => s.work_mode_dictation,
            Self::Obs => s.work_mode_obs,
            Self::Both => s.work_mode_both,
        }
    }

    pub fn description(self, ui_lang: UiLanguage) -> &'static str {
        let s = tr(ui_lang);
        match self {
            Self::Dictation => s.work_mode_dictation_desc,
            Self::Obs => s.work_mode_obs_desc,
            Self::Both => s.work_mode_both_desc,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InjectionMethod {
    /// Direct Unicode keystrokes (does not touch clipboard).
    UnicodeKeysym,
    /// Temporarily sets clipboard, triggers paste (`Ctrl+V` / `Ctrl+Shift+V` in terminals), and restores clipboard.
    ClipboardPaste,
    /// Copies recognized speech to system clipboard without simulating keystrokes.
    ClipboardOnly,
}

impl InjectionMethod {
    pub fn label(self, ui_lang: UiLanguage) -> &'static str {
        let s = tr(ui_lang);
        match self {
            Self::UnicodeKeysym => s.injection_keysym,
            Self::ClipboardPaste => s.injection_paste,
            Self::ClipboardOnly => s.injection_clipboard,
        }
    }
}

/// Interface color theme. `Dark` and `Light` are the classic palettes; `Nord` and `Sepia`
/// add two extra colorways (arctic blue and warm paper).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    Nord,
    Sepia,
}

impl<'de> Deserialize<'de> for Theme {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::from_id(&raw))
    }
}

impl Theme {
    pub const ALL: [Theme; 4] = [Theme::Dark, Theme::Light, Theme::Nord, Theme::Sepia];

    pub fn from_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "nord" => Self::Nord,
            "sepia" => Self::Sepia,
            _ => Self::Dark,
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark | Self::Nord)
    }

    pub fn css_class(self) -> &'static str {
        match self {
            Self::Dark => "theme-dark",
            Self::Light => "theme-light",
            Self::Nord => "theme-nord",
            Self::Sepia => "theme-sepia",
        }
    }

    pub fn label(self, ui_lang: UiLanguage) -> &'static str {
        let s = tr(ui_lang);
        match self {
            Self::Dark => s.theme_dark,
            Self::Light => s.theme_light,
            Self::Nord => s.theme_nord,
            Self::Sepia => s.theme_sepia,
        }
    }

    pub fn description(self, ui_lang: UiLanguage) -> &'static str {
        let s = tr(ui_lang);
        match self {
            Self::Dark => s.theme_dark_desc,
            Self::Light => s.theme_light_desc,
            Self::Nord => s.theme_nord_desc,
            Self::Sepia => s.theme_sepia_desc,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    // Interface Language & Theme
    pub ui_lang: UiLanguage,
    pub dark_mode: bool,
    pub theme: Theme,

    // Audio / Microphone
    pub selected_mic: Option<String>,
    pub mic_gain: f32,
    pub noise_gate_db: f32,

    // Speech Recognition (tinyasr), Repository & Local User Models
    pub model_file: String,
    pub language: String,
    pub beam_size: usize,
    pub threads: usize,
    pub low_cpu: bool,
    pub repo_url: String,
    pub custom_models_dir: String,
    pub custom_model_paths: Vec<String>,
    pub custom_vad_path: String,

    // OBS Studio Browser Source subtitles server (local HTTP + SSE)
    pub obs_enabled: bool,
    pub obs_port: u16,

    // Operating Mode & Text Injection
    pub work_mode: WorkMode,
    pub typing_mode: TypingMode,
    pub injection_method: InjectionMethod,
    pub trailing_space: bool,
    pub strip_trailing_period: bool,
    pub keystroke_delay_ms: u64,

    // Window, Tray & Hotkey
    pub close_to_tray: bool,
    pub start_minimized: bool,
    pub hide_on_start_writing: bool,
    pub global_hotkey_enabled: bool,
    pub global_hotkey: String,

    // Updates
    pub auto_check_updates: bool,
    pub skipped_update_version: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 4))
            .unwrap_or(2);
        Self {
            ui_lang: UiLanguage::En,
            dark_mode: true,
            theme: Theme::Dark,
            selected_mic: None,
            mic_gain: 1.0,
            noise_gate_db: -65.0,
            model_file: String::new(),
            language: DEFAULT_RECOGNITION_LANGUAGE.to_string(),
            beam_size: tinyasr::DEFAULT_BEAM,
            threads: default_threads,
            low_cpu: false,
            repo_url: DEFAULT_REPO_URL.to_string(),
            custom_models_dir: String::new(),
            custom_model_paths: Vec::new(),
            custom_vad_path: String::new(),
            obs_enabled: false,
            obs_port: DEFAULT_OBS_PORT,
            work_mode: WorkMode::Dictation,
            typing_mode: TypingMode::CommittedPhrases,
            injection_method: InjectionMethod::UnicodeKeysym,
            trailing_space: true,
            strip_trailing_period: false,
            keystroke_delay_ms: 4,
            close_to_tray: true,
            start_minimized: false,
            hide_on_start_writing: true,
            global_hotkey_enabled: true,
            global_hotkey: "Ctrl+Shift+Space".to_string(),
            auto_check_updates: true,
            skipped_update_version: String::new(),
        }
    }
}

impl AppSettings {
    pub fn config_path() -> PathBuf {
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join("tinyasr-gui").join("settings.json")
    }

    pub fn default_managed_models_dir() -> PathBuf {
        let base = dirs::data_local_dir()
            .or_else(dirs::config_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("tinyasr-gui").join("models")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            // Legacy configs only stored `dark_mode`; newer configs store an explicit `theme`.
            let raw_json = serde_json::from_str::<serde_json::Value>(&raw).ok();
            let has_theme_field = raw_json
                .as_ref()
                .and_then(|v| v.get("theme").cloned())
                .is_some();
            let has_work_mode_field = raw_json
                .as_ref()
                .and_then(|v| v.get("work_mode").cloned())
                .is_some();
            let Ok(mut parsed) = serde_json::from_str::<Self>(&raw) else {
                return Self::default();
            };
            if !has_theme_field {
                parsed.theme = if parsed.dark_mode {
                    Theme::Dark
                } else {
                    Theme::Light
                };
            }
            // Legacy configs predate explicit work modes: keep OBS running alongside dictation
            // when the OBS server was already enabled before the migration.
            if !has_work_mode_field && parsed.obs_enabled {
                parsed.work_mode = WorkMode::Both;
            }
            if parsed.work_mode.publishes_obs() {
                parsed.obs_enabled = true;
            }
            parsed.dark_mode = parsed.theme.is_dark();
            if parsed.repo_url.trim().is_empty() {
                parsed.repo_url = DEFAULT_REPO_URL.to_string();
            }
            // Prune missing custom model paths? Keep valid files so temporary unmounts don't crash,
            // or reset active model if no longer found.
            parsed.custom_model_paths.retain(|p| !p.trim().is_empty());
            if !parsed.model_file.is_empty() && parsed.resolve_asr_model_path().is_none() {
                parsed.model_file = first_installed_model(&parsed).unwrap_or_default();
            }
            // Migrate old default/empty port to our new default (8766) so we never squat on
            // port 8765 used by the local opencode-telegram-notify service.
            if parsed.obs_port == 0 || parsed.obs_port == 8765 {
                parsed.obs_port = DEFAULT_OBS_PORT;
            }
            // Migrate legacy configs: tinyasr recognizes exactly ONE language per session and
            // does not auto-detect by itself. The old "auto" value silently fell back to the
            // model's first language (English for en-ru-uk). Pick a real model language instead.
            parsed.normalize_language();
            return parsed;
        }
        Self::default()
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }

    pub fn resolve_models_dir(&self) -> PathBuf {
        if !self.custom_models_dir.trim().is_empty() {
            return PathBuf::from(self.custom_models_dir.trim());
        }
        Self::default_managed_models_dir()
    }

    /// Resolves the actual `.tzf` or `.tzf.gz` file path for `self.model_file`, supporting both
    /// managed/directory filenames (`"en-fa.tzf"`) and direct local file paths (`/path/to/my.tzf.gz` or `.tzf`).
    pub fn resolve_asr_model_path(&self) -> Option<PathBuf> {
        let sel = self.model_file.trim();
        if sel.is_empty() {
            return None;
        }
        let direct = Path::new(sel);
        if direct.is_file() {
            return Some(direct.to_path_buf());
        }
        let dir = self.resolve_models_dir();
        find_model_file_in_dir(&dir, sel)
    }

    /// Resolves `silero_vad.onnx` or `silero_vad.onnx.gz` from:
    /// 1. Explicit `custom_vad_path`
    /// 2. Managed/configured `resolve_models_dir()`
    /// 3. The parent directory of the selected external local `.tzf`/`.tzf.gz` model (side-by-side VAD)
    pub fn resolve_vad_path(&self) -> Option<PathBuf> {
        let custom = self.custom_vad_path.trim();
        if !custom.is_empty() {
            let p = Path::new(custom);
            if p.is_file() {
                return Some(p.to_path_buf());
            }
        }
        let dir = self.resolve_models_dir();
        if let Some(v) = find_vad_in_dir(&dir) {
            return Some(v);
        }
        if let Some(asr_path) = self.resolve_asr_model_path()
            && let Some(parent) = asr_path.parent()
            && let Some(v) = find_vad_in_dir(parent)
        {
            return Some(v);
        }
        for ext_path in &self.custom_model_paths {
            if let Some(parent) = Path::new(ext_path).parent()
                && let Some(v) = find_vad_in_dir(parent)
            {
                return Some(v);
            }
        }
        None
    }

    pub fn has_vad_available(&self) -> bool {
        self.resolve_vad_path().is_some()
    }

    pub fn has_selected_model_on_disk(&self) -> bool {
        self.resolve_asr_model_path().is_some() && self.resolve_vad_path().is_some()
    }

    /// OBS subtitles server should run whenever explicitly enabled or the work mode includes OBS.
    pub fn obs_server_enabled(&self) -> bool {
        self.obs_enabled || self.work_mode.publishes_obs()
    }

    /// Languages declared by the currently selected `.tzf` / `.tzf.gz` model header.
    pub fn selected_model_langs(&self) -> Vec<String> {
        self.resolve_asr_model_path()
            .and_then(|p| inspect_local_tzf_file(&p).ok())
            .map(|m| m.langs)
            .unwrap_or_default()
    }

    /// Resolve the configured recognition language to a language actually present in the
    /// selected model. Falls back to Russian when available, otherwise to the model's first language.
    pub fn normalize_language(&mut self) {
        let langs = self.selected_model_langs();
        let requested = self.language.trim();
        if let Some(found) = langs.iter().find(|code| {
            !requested.is_empty()
                && !requested.eq_ignore_ascii_case("auto")
                && language_code_matches(code, requested)
        }) {
            self.language = found.clone();
            return;
        }
        self.language = default_language_for_langs(&langs);
    }

    pub fn active_model_display_name(&self) -> String {
        let sel = self.model_file.trim();
        if sel.is_empty() {
            return String::new();
        }
        Path::new(sel)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| sel.to_string())
    }
}

pub fn find_vad_in_dir(dir: &Path) -> Option<PathBuf> {
    let plain = dir.join("silero_vad.onnx");
    if plain.is_file() {
        return Some(plain);
    }
    let gz = dir.join("silero_vad.onnx.gz");
    if gz.is_file() {
        return Some(gz);
    }
    None
}

pub fn vad_exists_in(dir: &Path) -> bool {
    find_vad_in_dir(dir).is_some()
}

pub fn find_model_file_in_dir(dir: &Path, model_file: &str) -> Option<PathBuf> {
    let trimmed = model_file.trim();
    if trimmed.is_empty() {
        return None;
    }
    let exact = dir.join(trimmed);
    if exact.is_file() {
        return Some(exact);
    }
    let gz = dir.join(format!("{trimmed}.gz"));
    if gz.is_file() {
        return Some(gz);
    }
    if let Some(stripped) = trimmed.strip_suffix(".gz") {
        let plain = dir.join(stripped);
        if plain.is_file() {
            return Some(plain);
        }
    }
    None
}

pub fn model_exists_in(dir: &Path, model_file: &str) -> bool {
    find_model_file_in_dir(dir, model_file).is_some()
}

pub fn first_installed_model(settings: &AppSettings) -> Option<String> {
    discover_models_for_settings(settings)
        .into_iter()
        .find(|m| m.available_on_disk)
        .map(|m| m.file)
}

pub fn delete_model_from_disk(dir: &Path, model_file: &str) -> Result<()> {
    let plain = dir.join(model_file);
    let gz = dir.join(format!("{model_file}.gz"));
    if plain.exists() {
        fs::remove_file(&plain)?;
    }
    if gz.exists() {
        fs::remove_file(&gz)?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocalModelMetadata {
    pub canonical_path: PathBuf,
    pub file_name: String,
    pub size_mb: f32,
    pub format_version: String,
    pub langs: Vec<String>,
}

/// Validates a local `.tzf` or `.tzf.gz` file on disk and inspects its header without unpacking full weights.
pub fn inspect_local_tzf_file(path: &Path) -> Result<LocalModelMetadata> {
    if !path.is_file() {
        return Err(anyhow!("File does not exist: '{}'", path.display()));
    }
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let lower = file_name.to_ascii_lowercase();
    if !lower.ends_with(".tzf") && !lower.ends_with(".tzf.gz") {
        return Err(anyhow!(
            "Unsupported extension for '{file_name}': expected a .tzf or .tzf.gz model file"
        ));
    }

    let meta = fs::metadata(path)
        .with_context(|| format!("Cannot read metadata for '{}'", path.display()))?;
    if meta.len() < 16 {
        return Err(anyhow!(
            "Model file '{}' is empty or truncated",
            path.display()
        ));
    }
    let size_mb = meta.len() as f32 / (1024.0 * 1024.0);

    let mut f =
        File::open(path).with_context(|| format!("Cannot open model file '{}'", path.display()))?;
    let mut magic = [0u8; 2];
    f.read_exact(&mut magic)?;

    // Read first 64 KiB of uncompressed TZF header to verify magic bytes & extract language tags
    let mut header_buf = Vec::with_capacity(65536);
    let f = File::open(path)?;
    if magic == [0x1f, 0x8b] {
        let decoder = GzDecoder::new(f);
        decoder
            .take(65536)
            .read_to_end(&mut header_buf)
            .with_context(|| format!("Invalid gzip stream in '{}'", path.display()))?;
    } else {
        f.take(65536).read_to_end(&mut header_buf)?;
    }

    let (format_version, langs) = parse_tzf_header_preview(&header_buf)
        .with_context(|| format!("'{}' is not a valid TinyASR .tzf model", file_name))?;

    let canonical_path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Ok(LocalModelMetadata {
        canonical_path,
        file_name,
        size_mb,
        format_version,
        langs,
    })
}

/// Validates a local Silero VAD `.onnx` or `.onnx.gz` file.
pub fn validate_local_vad_file(path: &Path) -> Result<PathBuf> {
    if !path.is_file() {
        return Err(anyhow!("VAD file does not exist: '{}'", path.display()));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !name.ends_with(".onnx") && !name.ends_with(".onnx.gz") {
        return Err(anyhow!("Expected a Silero VAD .onnx or .onnx.gz file"));
    }
    let raw = fs::read(path).with_context(|| format!("Failed reading '{}'", path.display()))?;
    let onnx_bytes = if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        let mut dec = GzDecoder::new(&raw[..]);
        let mut out = Vec::with_capacity(raw.len() * 2);
        dec.read_to_end(&mut out)
            .context("Invalid gzip archive for VAD file")?;
        out
    } else {
        raw
    };
    tinyasr::Vad::from_onnx(&onnx_bytes)
        .map_err(|e| anyhow!("Invalid Silero VAD ONNX model: {e}"))?;
    Ok(fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()))
}

fn parse_tzf_header_preview(buf: &[u8]) -> Result<(String, Vec<String>)> {
    if buf.len() < 8 || &buf[0..3] != b"TZF" || !buf[3].is_ascii_digit() {
        return Err(anyhow!("Missing TZF magic header (expected TZF1..TZF9)"));
    }
    let ver_digit = buf[3] - b'0';
    let ver_str = String::from_utf8_lossy(&buf[0..4]).to_string();

    // Attempt best-effort extraction of language codes from cfg + text tables
    let mut pos = 4usize;
    let read_u16 = |b: &[u8], p: &mut usize| -> Option<usize> {
        let s = b.get(*p..*p + 2)?;
        *p += 2;
        Some(u16::from_le_bytes([s[0], s[1]]) as usize)
    };
    let read_u32 = |b: &[u8], p: &mut usize| -> Option<usize> {
        let s = b.get(*p..*p + 4)?;
        *p += 4;
        Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
    };
    let read_str = |b: &[u8], p: &mut usize| -> Option<String> {
        let n = read_u16(b, p)?;
        let s = b.get(*p..*p + n)?;
        *p += n;
        std::str::from_utf8(s).ok().map(String::from)
    };

    let mut langs = Vec::new();
    if let Some(cfg_count) = read_u32(buf, &mut pos)
        && cfg_count <= 4096
    {
        let mut cfg = BTreeMap::new();
        let mut ok = true;
        for _ in 0..cfg_count {
            let Some(k) = read_str(buf, &mut pos) else {
                ok = false;
                break;
            };
            let Some(vs) = buf.get(pos..pos + 4) else {
                ok = false;
                break;
            };
            pos += 4;
            cfg.insert(k, i32::from_le_bytes([vs[0], vs[1], vs[2], vs[3]]));
        }
        if ok
            && ver_digit >= 3
            && let Some(txt_count) = read_u32(buf, &mut pos)
            && txt_count <= 4096
        {
            let mut text = BTreeMap::new();
            for _ in 0..txt_count {
                let Some(k) = read_str(buf, &mut pos) else {
                    break;
                };
                let Some(v) = read_str(buf, &mut pos) else {
                    break;
                };
                text.insert(k, v);
            }
            let n_langs = cfg.get("langs").copied().unwrap_or(16).clamp(0, 64) as usize;
            for k in 0..n_langs {
                if let Some(code) = text.get(&format!("lang.{k}"))
                    && !code.is_empty()
                {
                    langs.push(code.clone());
                }
            }
        }
    }

    Ok((ver_str, langs))
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelCatalogItem {
    /// Identifier stored in `AppSettings::model_file` (catalog filename like `"en-fa.tzf"` or full local path).
    pub file: String,
    pub display_file: String,
    pub title: String,
    pub langs: Vec<String>,
    pub size_mb: f32,
    pub available_on_disk: bool,
    pub model_file_present: bool,
    pub is_user_local: bool,
}

#[cfg(test)]
pub fn discover_models(models_dir: &Path) -> Vec<ModelCatalogItem> {
    let temp = AppSettings {
        custom_models_dir: models_dir.to_string_lossy().to_string(),
        ..AppSettings::default()
    };
    discover_models_for_settings(&temp)
}

pub fn discover_models_for_settings(settings: &AppSettings) -> Vec<ModelCatalogItem> {
    let ui_lang = settings.ui_lang;
    let models_dir = settings.resolve_models_dir();
    let global_vad_ok = settings.has_vad_available();

    let known: &[(&str, &str, &[&str], f32)] = &[
        ("en-fa.tzf", "English & Persian", &["en", "fa"], 28.7),
        (
            "en-ru-uk.tzf",
            "English, Russian & Ukrainian",
            &["en", "ru", "uk"],
            31.9,
        ),
        (
            "en-es-it-pt.tzf",
            "English, Spanish, Italian & Portuguese",
            &["en", "es", "it", "pt"],
            30.7,
        ),
        ("fr-de.tzf", "French & German", &["fr", "de"], 30.8),
        (
            "ar.tzf",
            "Arabic (Standard & 11 dialects)",
            &[
                "ar",
                "ar-EG",
                "ar-Levantine",
                "ar-Gulf",
                "ar-IQ",
                "ar-MA",
                "ar-DZ",
                "ar-TN",
                "ar-LY",
                "ar-SD",
                "ar-YE",
                "ar-MR",
            ],
            29.8,
        ),
        (
            "zh.tzf",
            "Chinese (Simplified & Traditional)",
            &["zh-Hans", "zh-Hant"],
            35.5,
        ),
        ("tr-az.tzf", "Turkish & Azerbaijani", &["tr", "az"], 29.9),
        (
            "hi-mr-ur.tzf",
            "Hindi, Marathi & Urdu",
            &["hi", "hi-Deva", "mr", "mr-Deva", "ur"],
            30.4,
        ),
        ("id-ms.tzf", "Indonesian & Malay", &["id", "ms"], 29.9),
        (
            "uz.tzf",
            "Uzbek (Latin, Mixed & Cyrillic)",
            &["uz-Latn", "uz-Latin-Russian", "uz-Cyrl"],
            32.6,
        ),
        ("en-km.tzf", "English & Khmer", &["en", "km"], 28.7),
    ];

    let mut out = Vec::new();

    // 1. User-linked local `.tzf` / `.tzf.gz` files from anywhere on disk (shown first for quick access)
    for path_str in &settings.custom_model_paths {
        let p = Path::new(path_str);
        if !p.is_file() {
            continue;
        }
        let info = inspect_local_tzf_file(p).ok();
        let file_name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path_str.clone());
        let size_mb = info
            .as_ref()
            .map(|i| i.size_mb)
            .or_else(|| fs::metadata(p).ok().map(|m| m.len() as f32 / 1_048_576.0))
            .unwrap_or(0.0);
        let langs = info.map(|i| i.langs).unwrap_or_default();
        let side_vad = p.parent().is_some_and(vad_exists_in);
        let ready = global_vad_ok || side_vad;

        let title = match ui_lang {
            UiLanguage::En => format!("Local model · {file_name}"),
            UiLanguage::Fa => format!("مدل محلی · {file_name}"),
        };

        if !out.iter().any(|m: &ModelCatalogItem| m.file == *path_str) {
            out.push(ModelCatalogItem {
                file: path_str.clone(),
                display_file: path_str.clone(),
                title,
                langs,
                size_mb,
                available_on_disk: ready,
                model_file_present: true,
                is_user_local: true,
            });
        }
    }

    // 2. Any custom `.tzf` / `.tzf.gz` files placed directly inside `models_dir`
    if let Ok(entries) = fs::read_dir(&models_dir) {
        let mut dir_files: Vec<_> = entries.flatten().collect();
        dir_files.sort_by_key(|e| e.file_name());
        for entry in dir_files {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            let base = if lower.ends_with(".tzf.gz") {
                Some(format!("{}.tzf", &name[..name.len() - 7]))
            } else if lower.ends_with(".tzf") {
                Some(name.clone())
            } else {
                None
            };
            if let Some(base_file) = base
                && !known.iter().any(|(k, _, _, _)| *k == base_file)
                && !out.iter().any(|m| m.file == base_file)
            {
                let info = inspect_local_tzf_file(&path).ok();
                let size_mb = info
                    .as_ref()
                    .map(|i| i.size_mb)
                    .or_else(|| entry.metadata().ok().map(|m| m.len() as f32 / 1_048_576.0))
                    .unwrap_or(0.0);
                let langs = info.map(|i| i.langs).unwrap_or_default();
                let title = match ui_lang {
                    UiLanguage::En => format!("Local model · {base_file}"),
                    UiLanguage::Fa => format!("مدل محلی · {base_file}"),
                };
                out.push(ModelCatalogItem {
                    file: base_file,
                    display_file: name,
                    title,
                    langs,
                    size_mb,
                    available_on_disk: global_vad_ok,
                    model_file_present: true,
                    is_user_local: true,
                });
            }
        }
    }

    // 3. Official downloadable catalog models
    for &(file, fallback_title, langs, size_mb) in known {
        let present = model_exists_in(&models_dir, file);
        let available = global_vad_ok && present;
        let title = model_catalog_title(file, ui_lang)
            .unwrap_or(fallback_title)
            .to_string();
        out.push(ModelCatalogItem {
            file: file.to_string(),
            display_file: format!("{file}.gz"),
            title,
            langs: langs.iter().map(|s| (*s).to_string()).collect(),
            size_mb,
            available_on_disk: available,
            model_file_present: present,
            is_user_local: false,
        });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;

    fn build_minimal_tzf4_bytes(langs: &[&str]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"TZF4");
        // cfg count = 1 ("langs" = langs.len())
        b.extend_from_slice(&1u32.to_le_bytes());
        let k = b"langs";
        b.extend_from_slice(&(k.len() as u16).to_le_bytes());
        b.extend_from_slice(k);
        b.extend_from_slice(&(langs.len() as i32).to_le_bytes());

        // text count = langs.len()
        b.extend_from_slice(&(langs.len() as u32).to_le_bytes());
        for (idx, code) in langs.iter().enumerate() {
            let tk = format!("lang.{idx}");
            b.extend_from_slice(&(tk.len() as u16).to_le_bytes());
            b.extend_from_slice(tk.as_bytes());
            b.extend_from_slice(&(code.len() as u16).to_le_bytes());
            b.extend_from_slice(code.as_bytes());
        }
        // 0 tensors
        b.extend_from_slice(&0u32.to_le_bytes());
        b
    }

    #[test]
    fn work_mode_defaults_to_dictation_and_roundtrips_json() {
        assert_eq!(WorkMode::default(), WorkMode::Dictation);
        assert!(WorkMode::Dictation.writes_to_window());
        assert!(!WorkMode::Dictation.publishes_obs());
        assert!(WorkMode::Obs.publishes_obs());
        assert!(!WorkMode::Obs.writes_to_window());
        assert!(WorkMode::Both.writes_to_window());
        assert!(WorkMode::Both.publishes_obs());

        for (mode, expected_json) in [
            (WorkMode::Dictation, "\"dictation\""),
            (WorkMode::Obs, "\"obs\""),
            (WorkMode::Both, "\"both\""),
        ] {
            let encoded = serde_json::to_string(&mode).unwrap();
            assert_eq!(encoded, expected_json);
            let decoded: WorkMode = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, mode);
        }
    }

    #[test]
    fn inspects_plain_tzf_and_gzipped_tzf_gz_local_models() {
        let dir = std::env::temp_dir().join(format!("tinyasr-local-mdl-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let raw_tzf = build_minimal_tzf4_bytes(&["fa", "en"]);
        let plain_path = dir.join("custom-fa-en.tzf");
        fs::write(&plain_path, &raw_tzf).unwrap();

        let gz_path = dir.join("custom-compressed.tzf.gz");
        {
            let f = File::create(&gz_path).unwrap();
            let mut enc = GzEncoder::new(f, Compression::fast());
            enc.write_all(&raw_tzf).unwrap();
            enc.finish().unwrap();
        }

        let meta_plain = inspect_local_tzf_file(&plain_path).unwrap();
        assert_eq!(meta_plain.format_version, "TZF4");
        assert_eq!(meta_plain.langs, vec!["fa".to_string(), "en".to_string()]);

        let meta_gz = inspect_local_tzf_file(&gz_path).unwrap();
        assert_eq!(meta_gz.format_version, "TZF4");
        assert_eq!(meta_gz.langs, vec!["fa".to_string(), "en".to_string()]);

        // Invalid file is rejected cleanly
        let bad_path = dir.join("not-a-model.tzf");
        fs::write(&bad_path, b"hello world not a tzf header").unwrap();
        assert!(inspect_local_tzf_file(&bad_path).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_serde_defaults_backward_compatibly_and_resolves_side_by_side_vad() {
        // Legacy/partial JSON missing newer fields must deserialize with sensible defaults
        let parsed: AppSettings = serde_json::from_str(r#"{"dark_mode": false}"#).unwrap();
        assert!(!parsed.dark_mode);
        assert!(parsed.auto_check_updates);
        assert_eq!(parsed.ui_lang, UiLanguage::En);
        assert_eq!(parsed.repo_url, DEFAULT_REPO_URL);

        let dir = std::env::temp_dir().join(format!("tinyasr-vad-res-{}", std::process::id()));
        let ext_dir = dir.join("user-models");
        let managed_dir = dir.join("managed");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&ext_dir).unwrap();
        fs::create_dir_all(&managed_dir).unwrap();

        let ext_model = ext_dir.join("my-fa.tzf");
        fs::write(&ext_model, build_minimal_tzf4_bytes(&["fa"])).unwrap();

        let mut s = AppSettings {
            custom_models_dir: managed_dir.to_string_lossy().to_string(),
            custom_model_paths: vec![ext_model.to_string_lossy().to_string()],
            model_file: ext_model.to_string_lossy().to_string(),
            ..AppSettings::default()
        };

        // Model exists, but VAD is not present yet
        assert!(s.resolve_asr_model_path().is_some());
        assert!(!s.has_vad_available());
        assert!(!s.has_selected_model_on_disk());

        // Place silero_vad.onnx side-by-side next to external local model
        let side_vad = ext_dir.join("silero_vad.onnx");
        fs::write(&side_vad, b"dummy-vad").unwrap();
        assert_eq!(s.resolve_vad_path().as_deref(), Some(side_vad.as_path()));
        assert!(s.has_selected_model_on_disk());

        // Custom VAD path takes highest priority over side-by-side VAD
        let explicit_vad = dir.join("custom_silero.onnx.gz");
        fs::write(&explicit_vad, b"dummy-vad-gz").unwrap();
        s.custom_vad_path = explicit_vad.to_string_lossy().to_string();
        assert_eq!(
            s.resolve_vad_path().as_deref(),
            Some(explicit_vad.as_path())
        );

        let catalog = discover_models_for_settings(&s);
        let first = &catalog[0];
        assert!(first.is_user_local);
        assert!(first.available_on_disk);
        assert_eq!(first.langs, vec!["fa".to_string()]);

        // delete_model_from_disk removes both plain and .gz variants
        let plain_m = managed_dir.join("en-fa.tzf");
        let gz_m = managed_dir.join("en-fa.tzf.gz");
        fs::write(&plain_m, b"a").unwrap();
        fs::write(&gz_m, b"b").unwrap();
        delete_model_from_disk(&managed_dir, "en-fa.tzf").unwrap();
        assert!(!plain_m.exists() && !gz_m.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn themes_serialize_and_normalize_cleanly() {
        assert_eq!(Theme::default(), Theme::Dark);
        assert!(Theme::Dark.is_dark() && Theme::Nord.is_dark());
        assert!(!Theme::Light.is_dark() && !Theme::Sepia.is_dark());
        assert_eq!(Theme::Nord.css_class(), "theme-nord");
        assert_eq!(Theme::Sepia.css_class(), "theme-sepia");
        assert_eq!(Theme::from_id("LIGHT"), Theme::Light);
        assert_eq!(Theme::from_id("sepia"), Theme::Sepia);
        assert_eq!(Theme::from_id("unknown"), Theme::Dark);
        assert_eq!(Theme::ALL.len(), 4);

        let mut s = AppSettings {
            theme: Theme::Nord,
            dark_mode: Theme::Nord.is_dark(),
            ..AppSettings::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains(r#""theme":"nord""#));
        let back: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.theme, Theme::Nord);
        assert!(back.dark_mode);

        s.theme = Theme::Sepia;
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains(r#""theme":"sepia""#));
        let back: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.theme, Theme::Sepia);

        // Legacy JSON without `theme` still parses; default theme is Dark.
        let legacy: AppSettings = serde_json::from_str(r#"{"dark_mode": false}"#).unwrap();
        assert!(!legacy.dark_mode);
        assert_eq!(legacy.theme, Theme::Dark);

        // Unknown theme identifiers fall back safely instead of breaking settings loading.
        let bogus: AppSettings = serde_json::from_str(r#"{"theme": "neon"}"#).unwrap();
        assert_eq!(bogus.theme, Theme::Dark);
    }
}
