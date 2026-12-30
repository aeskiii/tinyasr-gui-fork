#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

mod audio;
mod downloader;
mod engine;
mod i18n;
mod icon;
mod ipc;
mod obs;
mod settings;
mod typer;
mod ui;
mod updater;

use crate::engine::EngineHandle;
use crate::icon::generate_rgba_icon;
use crate::ipc::{CliAction, IpcRequest, IpcServerHandle, cli_help_text, parse_cli_args};
use crate::settings::AppSettings;
use crate::ui::AppProps;
use dioxus::LaunchBuilder;
use dioxus::desktop::tao::window::Icon as WindowIcon;
use dioxus::desktop::{Config, LogicalSize, WindowBuilder, WindowCloseBehaviour};
use std::sync::{Arc, Mutex, RwLock};

fn build_tailwind_head() -> String {
    let sources = [include_str!("ui.rs"), include_str!("main.rs")];
    let tailwind_css = encre_css::generate(sources, &encre_css::Config::default());
    let custom_css = r#"
        html, body, #main {
            margin: 0;
            padding: 0;
            width: 100%;
            height: 100%;
            overflow: hidden;
            font-family: "Inter", "Vazirmatn", "IRANSansX", "IRANSans", "Noto Sans Arabic", "Noto Naskh Arabic", "Segoe UI", "Tahoma", system-ui, -apple-system, sans-serif;
            -webkit-font-smoothing: antialiased;
        }
        .grid-cols-24 {
            grid-template-columns: repeat(24, minmax(0, 1fr));
        }
        ::-webkit-scrollbar {
            width: 6px;
            height: 6px;
        }
        ::-webkit-scrollbar-track {
            background: transparent;
        }
        ::-webkit-scrollbar-thumb {
            background: rgba(113, 113, 122, 0.35);
            border-radius: 9999px;
        }
        ::-webkit-scrollbar-thumb:hover {
            background: rgba(113, 113, 122, 0.6);
        }
    "#;
    let theme_css = include_str!("theme.css");
    format!("<style>{tailwind_css}\n{custom_css}\n{theme_css}</style>")
}

fn configure_linux_webkit_env() {
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
            // SAFETY: called at the very start of `main` before any threads are spawned.
            unsafe {
                std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
            }
        }
        if std::path::Path::new("/proc/driver/nvidia/version").exists()
            && std::env::var_os("WEBKIT_DISABLE_COMPOSITING_MODE").is_none()
        {
            // SAFETY: called at the very start of `main` before any threads are spawned.
            unsafe {
                std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
            }
        }
    }
}

fn main() {
    // Handle compositor-bindable CLI flags immediately before touching GTK/WebKit or ASR models
    match parse_cli_args(std::env::args()) {
        Ok(CliAction::Help) => {
            print!("{}", cli_help_text());
            return;
        }
        Ok(CliAction::Version) => {
            println!(
                "tinyasr-gui-dictate {} (tinyasr engine v{})",
                env!("CARGO_PKG_VERSION"),
                tinyasr::version()
            );
            return;
        }
        Ok(CliAction::Send(req)) => match ipc::send_request(req) {
            Ok(reply) => {
                if !reply.is_empty() {
                    println!("{reply}");
                }
                return;
            }
            Err(err) => {
                eprintln!("tinyasr-gui-dictate: {err}");
                std::process::exit(1);
            }
        },
        Ok(CliAction::RunGui) => {
            // Single-instance check: if an instance is already listening, focus it and exit cleanly
            if ipc::send_request(IpcRequest::ShowWindow).is_ok() {
                return;
            }
        }
        Err(err) => {
            eprintln!("tinyasr-gui-dictate: {err}");
            std::process::exit(2);
        }
    }

    configure_linux_webkit_env();
    updater::cleanup_old_binary_on_startup();

    let initial_settings = AppSettings::load();
    let live_settings = Arc::new(RwLock::new(initial_settings.clone()));
    let engine = EngineHandle::spawn(initial_settings.clone());

    let (ipc_ui_tx, ipc_ui_rx) = tokio::sync::mpsc::unbounded_channel();
    let ipc_server =
        match IpcServerHandle::start(engine.clone(), Arc::clone(&live_settings), ipc_ui_tx) {
            Ok(handle) => Some(Arc::new(handle)),
            Err(err) => {
                eprintln!("[tinyasr-gui] IPC listener warning: {err}");
                None
            }
        };

    let win_rgba = generate_rgba_icon(64, false);
    let win_icon = WindowIcon::from_rgba(win_rgba, 64, 64).ok();

    let mut win_builder = WindowBuilder::new()
        .with_title("TinyASR Studio")
        .with_inner_size(LogicalSize::new(1000.0, 700.0))
        .with_min_inner_size(LogicalSize::new(780.0, 540.0))
        .with_visible(!initial_settings.start_minimized);

    if let Some(ref ic) = win_icon {
        win_builder = win_builder.with_window_icon(Some(ic.clone()));
    }

    let close_behaviour = if initial_settings.close_to_tray {
        WindowCloseBehaviour::WindowHides
    } else {
        WindowCloseBehaviour::WindowCloses
    };

    let mut desktop_cfg = Config::new()
        .with_window(win_builder)
        .with_menu(None)
        .with_tray_icon_show_window_on_click(true)
        .with_close_behaviour(close_behaviour)
        .with_custom_head(build_tailwind_head());

    if let Some(ic) = win_icon {
        desktop_cfg = desktop_cfg.with_icon(ic);
    }

    LaunchBuilder::desktop()
        .with_cfg(desktop_cfg)
        .with_context(AppProps {
            initial_settings,
            live_settings,
            engine,
            ipc_ui_rx: Arc::new(Mutex::new(Some(ipc_ui_rx))),
            ipc_server,
        })
        .launch(ui::App);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{EngineCommand, EngineStatus};
    use crate::i18n::{UiLanguage, language_display_name_i18n, tr};
    use crate::settings::discover_models;

    #[test]
    fn tailwind_css_generator_emits_unslopped_design_tokens() {
        let head = build_tailwind_head();
        assert!(head.contains("<style>"));
        assert!(head.contains(".bg-zinc-950"));
        assert!(head.contains(".bg-teal-600"));
        assert!(head.contains(".rounded-xl"));
        assert!(!head.contains(".bg-indigo-600"));
        assert!(head.contains(".theme-nord"));
        assert!(head.contains(".theme-sepia"));
    }

    #[test]
    fn bilingual_i18n_supports_english_and_farsi_rtl() {
        assert!(!UiLanguage::En.is_rtl());
        assert_eq!(UiLanguage::En.dir(), "ltr");
        assert!(UiLanguage::Fa.is_rtl());
        assert_eq!(UiLanguage::Fa.dir(), "rtl");
        assert_eq!(UiLanguage::En.toggle(), UiLanguage::Fa);

        assert_eq!(tr(UiLanguage::En).nav_studio, "Studio");
        assert_eq!(tr(UiLanguage::Fa).nav_studio, "استودیو");
        assert_eq!(language_display_name_i18n("fa", UiLanguage::Fa), "فارسی");
    }

    #[test]
    fn starts_with_zero_models_in_fresh_app_dir() {
        let empty_dir = std::env::temp_dir().join(format!("tinyasr-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&empty_dir);
        let s_empty = AppSettings {
            custom_models_dir: empty_dir.to_string_lossy().to_string(),
            ..AppSettings::default()
        };
        assert!(!s_empty.has_selected_model_on_disk());
        let empty_catalog = discover_models(&s_empty.resolve_models_dir());
        assert!(empty_catalog.iter().all(|m| !m.available_on_disk));

        let engine = EngineHandle::spawn(s_empty);
        assert_eq!(
            engine.read_snapshot().status,
            EngineStatus::NoModelInstalled
        );
        engine.send(EngineCommand::Shutdown);
    }
}
