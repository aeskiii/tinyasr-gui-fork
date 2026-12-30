use crate::audio::{MicDeviceInfo, list_microphones};
use crate::downloader::{DownloadProgress, download_model_bundle, download_vad_only};
use crate::engine::{EngineCommand, EngineHandle, EngineSnapshot, EngineStatus, SessionMode};
use crate::i18n::{UiLanguage, language_display_name_i18n, tr};
use crate::icon::generate_rgba_icon;
use crate::ipc::{IpcServerHandle, IpcUiEvent, is_wayland_session};
use crate::settings::{
    AppSettings, DEFAULT_REPO_URL, InjectionMethod, ModelCatalogItem, Theme, TypingMode, WorkMode,
    delete_model_from_disk, discover_models_for_settings, first_installed_model,
    inspect_local_tzf_file, validate_local_vad_file,
};
use crate::updater::{
    CURRENT_VERSION, PendingChangelog, ReleaseInfo, UpdateCheckResult, UpdateProgress,
    can_self_update, check_for_update, download_and_install_update, spawn_relaunch,
    take_pending_changelog,
};
use dioxus::desktop::tao::keyboard::ModifiersState;
use dioxus::desktop::trayicon::menu::{Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use dioxus::desktop::trayicon::{Icon as TrayIconImage, TrayIcon, TrayIconBuilder, TrayIconEvent};
use dioxus::desktop::{
    HotKeyState, WindowCloseBehaviour, use_global_shortcut, use_muda_event_handler,
    use_tray_icon_event_handler, use_tray_menu_event_handler, window,
};
use dioxus::events::KeyCode;
use dioxus::prelude::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavTab {
    Studio,
    Recognition,
    Microphone,
    Obs,
    Themes,
    WritingAndTray,
    About,
}

// ---------------------------------------------------------------------------
// Cohesive 1.75px Line Icon Set (replaces all emojis)
// ---------------------------------------------------------------------------
#[component]
fn IconMic(#[props(default = "w-4 h-4".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            rect { x: "9", y: "2", width: "6", height: "11", rx: "3" }
            path { d: "M5 10a7 7 0 0 0 14 0" }
            line { x1: "12", y1: "17", x2: "12", y2: "21" }
            line { x1: "8", y1: "21", x2: "16", y2: "21" }
        }
    }
}

#[component]
fn IconWaveform(#[props(default = "w-4 h-4".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            line { x1: "4", y1: "10", x2: "4", y2: "14" }
            line { x1: "8", y1: "6", x2: "8", y2: "18" }
            line { x1: "12", y1: "3", x2: "12", y2: "21" }
            line { x1: "16", y1: "7", x2: "16", y2: "17" }
            line { x1: "20", y1: "10", x2: "20", y2: "14" }
        }
    }
}

#[component]
fn IconLayers(#[props(default = "w-4 h-4".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            polygon { points: "12 2 2 7 12 12 22 7 12 2" }
            polyline { points: "2 12 12 17 22 12" }
            polyline { points: "2 17 12 22 22 17" }
        }
    }
}

#[component]
fn IconSliders(#[props(default = "w-4 h-4".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            line { x1: "4", y1: "21", x2: "4", y2: "14" }
            line { x1: "4", y1: "10", x2: "4", y2: "3" }
            line { x1: "12", y1: "21", x2: "12", y2: "12" }
            line { x1: "12", y1: "8", x2: "12", y2: "3" }
            line { x1: "20", y1: "21", x2: "20", y2: "16" }
            line { x1: "20", y1: "12", x2: "20", y2: "3" }
            line { x1: "1", y1: "14", x2: "7", y2: "14" }
            line { x1: "9", y1: "8", x2: "15", y2: "8" }
            line { x1: "17", y1: "16", x2: "23", y2: "16" }
        }
    }
}

#[component]
fn IconKeyboard(#[props(default = "w-4 h-4".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            rect { x: "2", y: "5", width: "20", height: "14", rx: "2" }
            line { x1: "6", y1: "9", x2: "6.01", y2: "9" }
            line { x1: "10", y1: "9", x2: "10.01", y2: "9" }
            line { x1: "14", y1: "9", x2: "14.01", y2: "9" }
            line { x1: "18", y1: "9", x2: "18.01", y2: "9" }
            line { x1: "8", y1: "15", x2: "16", y2: "15" }
        }
    }
}

#[component]
fn IconMonitor(#[props(default = "w-4 h-4".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            rect { x: "2", y: "3", width: "20", height: "14", rx: "2" }
            line { x1: "8", y1: "21", x2: "16", y2: "21" }
            line { x1: "12", y1: "17", x2: "12", y2: "21" }
            line { x1: "7", y1: "11", x2: "17", y2: "11" }
            line { x1: "9", y1: "14", x2: "15", y2: "14" }
        }
    }
}

#[component]
fn IconPalette(#[props(default = "w-4 h-4".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            path { d: "M12 2a10 10 0 1 0 0 20c1.1 0 2-.9 2-2 0-.5-.2-1-.5-1.3-.3-.4-.5-.8-.5-1.2 0-1.1.9-2 2-2h2.4A4.6 4.6 0 0 0 22 10.9 9 9 0 0 0 12 2z" }
            circle { cx: "7.5", cy: "11.5", r: "1" }
            circle { cx: "10.5", cy: "7.5", r: "1" }
            circle { cx: "15.5", cy: "7.5", r: "1" }
        }
    }
}

#[component]
fn IconInfo(#[props(default = "w-4 h-4".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            circle { cx: "12", cy: "12", r: "10" }
            line { x1: "12", y1: "16", x2: "12", y2: "12" }
            line { x1: "12", y1: "8", x2: "12.01", y2: "8" }
        }
    }
}

#[component]
fn IconDownload(#[props(default = "w-3.5 h-3.5".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            path { d: "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" }
            polyline { points: "7 10 12 15 17 10" }
            line { x1: "12", y1: "15", x2: "12", y2: "3" }
        }
    }
}

#[component]
fn IconFolder(#[props(default = "w-3.5 h-3.5".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            path { d: "M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" }
        }
    }
}

#[component]
fn IconFilePlus(#[props(default = "w-3.5 h-3.5".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            path { d: "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" }
            polyline { points: "14 2 14 8 20 8" }
            line { x1: "12", y1: "18", x2: "12", y2: "12" }
            line { x1: "9", y1: "15", x2: "15", y2: "15" }
        }
    }
}

#[component]
fn IconSun(#[props(default = "w-3.5 h-3.5".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            circle { cx: "12", cy: "12", r: "4" }
            line { x1: "12", y1: "2", x2: "12", y2: "4" }
            line { x1: "12", y1: "20", x2: "12", y2: "22" }
            line { x1: "4.93", y1: "4.93", x2: "6.34", y2: "6.34" }
            line { x1: "17.66", y1: "17.66", x2: "19.07", y2: "19.07" }
            line { x1: "2", y1: "12", x2: "4", y2: "12" }
            line { x1: "20", y1: "12", x2: "22", y2: "12" }
            line { x1: "6.34", y1: "17.66", x2: "4.93", y2: "19.07" }
            line { x1: "19.07", y1: "4.93", x2: "17.66", y2: "6.34" }
        }
    }
}

#[component]
fn IconMoon(#[props(default = "w-3.5 h-3.5".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            path { d: "M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" }
        }
    }
}

#[component]
fn IconChevronDown(#[props(default = "w-3.5 h-3.5".to_string())] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            polyline { points: "6 9 12 15 18 9" }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct SelectOption {
    value: String,
    label: String,
    badge: Option<String>,
    disabled: bool,
}

impl SelectOption {
    fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            badge: None,
            disabled: false,
        }
    }
}

#[component]
fn CustomSelect(
    options: Vec<SelectOption>,
    value: String,
    dark: bool,
    is_rtl: bool,
    #[props(default = false)] disabled: bool,
    #[props(default = "Select…".to_string())] placeholder: String,
    #[props(default = "No options available".to_string())] empty_label: String,
    on_change: EventHandler<String>,
) -> Element {
    let mut is_open = use_signal(|| false);

    let current_label = options
        .iter()
        .find(|o| o.value == value)
        .map(|o| o.label.clone())
        .unwrap_or_else(|| placeholder.clone());

    let align_cls = if is_rtl { "text-right" } else { "text-left" };

    let btn_cls = if dark {
        format!(
            "w-full flex items-center justify-between gap-2 rounded-lg border border-zinc-800 bg-zinc-950 hover:border-zinc-700 disabled:opacity-50 px-3 py-2 text-sm text-zinc-100 {align_cls} cursor-pointer transition-colors duration-150"
        )
    } else {
        format!(
            "w-full flex items-center justify-between gap-2 rounded-lg border border-zinc-300 bg-white hover:border-zinc-400 disabled:opacity-50 px-3 py-2 text-sm text-zinc-900 {align_cls} cursor-pointer transition-colors duration-150"
        )
    };

    let menu_cls = if dark {
        "absolute left-0 right-0 mt-1 z-50 max-h-60 overflow-y-auto rounded-lg border border-zinc-800 bg-zinc-900 py-1 shadow-xl"
    } else {
        "absolute left-0 right-0 mt-1 z-50 max-h-60 overflow-y-auto rounded-lg border border-zinc-200 bg-white py-1 shadow-lg"
    };

    rsx! {
        div { class: "relative w-full",
            button {
                r#type: "button",
                disabled: disabled,
                class: "{btn_cls}",
                onclick: move |_| {
                    if !disabled {
                        is_open.set(!is_open());
                    }
                },
                span { class: "truncate", "{current_label}" }
                span {
                    class: if dark {
                        "shrink-0 text-zinc-400"
                    } else {
                        "shrink-0 text-zinc-500"
                    },
                    IconChevronDown {}
                }
            }

            if is_open() {
                div {
                    class: "fixed inset-0 z-40",
                    onclick: move |_| is_open.set(false),
                }
                div { class: menu_cls,
                    if options.is_empty() {
                        div {
                            class: if dark {
                                "px-3 py-2 text-xs text-zinc-400"
                            } else {
                                "px-3 py-2 text-xs text-zinc-500"
                            },
                            "{empty_label}"
                        }
                    } else {
                        for opt in options {
                            {
                                let selected = opt.value == value;
                                let opt_val = opt.value.clone();
                                let opt_disabled = opt.disabled;
                                let item_cls = if opt_disabled {
                                    if dark {
                                        format!("w-full flex items-center justify-between gap-2 px-3 py-2 text-sm {align_cls} text-zinc-600 cursor-not-allowed")
                                    } else {
                                        format!("w-full flex items-center justify-between gap-2 px-3 py-2 text-sm {align_cls} text-zinc-400 cursor-not-allowed")
                                    }
                                } else if selected {
                                    if dark {
                                        format!("w-full flex items-center justify-between gap-2 px-3 py-2 text-sm {align_cls} font-medium bg-teal-500/15 text-teal-300 cursor-pointer")
                                    } else {
                                        format!("w-full flex items-center justify-between gap-2 px-3 py-2 text-sm {align_cls} font-medium bg-teal-50 text-teal-800 cursor-pointer")
                                    }
                                } else if dark {
                                    format!("w-full flex items-center justify-between gap-2 px-3 py-2 text-sm {align_cls} text-zinc-200 hover:bg-zinc-800 cursor-pointer transition-colors duration-100")
                                } else {
                                    format!("w-full flex items-center justify-between gap-2 px-3 py-2 text-sm {align_cls} text-zinc-800 hover:bg-zinc-100 cursor-pointer transition-colors duration-100")
                                };

                                rsx! {
                                    button {
                                        key: "{opt.value}",
                                        r#type: "button",
                                        disabled: opt_disabled,
                                        class: "{item_cls}",
                                        onclick: move |_| {
                                            if !opt_disabled {
                                                is_open.set(false);
                                                on_change.call(opt_val.clone());
                                            }
                                        },
                                        span { class: "truncate", "{opt.label}" }
                                        span { class: "shrink-0 flex items-center gap-1.5 text-xs",
                                            if let Some(b) = &opt.badge {
                                                span { class: "rounded bg-zinc-800 px-1.5 py-0.5 text-[11px] text-zinc-300", "{b}" }
                                            }
                                            if selected {
                                                span { class: "text-teal-500 font-semibold", "✓" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Segmented 24-bar Studio dBFS Signal Meter — primary visual focal point on the Studio screen.
#[component]
fn StudioSignalMeter(db: f32, pct: f32, active: bool, dark: bool) -> Element {
    let total_bars = 24usize;
    let lit_bars = if active {
        ((pct * total_bars as f32).round() as usize).min(total_bars)
    } else {
        0
    };

    rsx! {
        div { dir: "ltr", class: "space-y-1.5",
            div { class: "grid grid-cols-24 gap-1 h-4 items-end",
                for idx in 0..total_bars {
                    {
                        let is_lit = idx < lit_bars;
                        let bar_cls = if !is_lit {
                            if dark {
                                "h-full rounded-[2px] bg-zinc-800/90"
                            } else {
                                "h-full rounded-[2px] bg-zinc-200"
                            }
                        } else if idx >= 20 {
                            "h-full rounded-[2px] bg-red-500"
                        } else if idx >= 15 {
                            "h-full rounded-[2px] bg-amber-400"
                        } else {
                            "h-full rounded-[2px] bg-teal-500"
                        };
                        rsx! {
                            div { key: "{idx}", class: bar_cls }
                        }
                    }
                }
            }
            div {
                class: if dark {
                    "flex justify-between font-mono text-[10px] tabular-nums text-zinc-500"
                } else {
                    "flex justify-between font-mono text-[10px] tabular-nums text-zinc-400"
                },
                span { "-60" }
                span { "-36" }
                span { "-18" }
                span { "-6" }
                span {
                    class: if active && db > -6.0 { "text-red-400 font-semibold" } else { "" },
                    "0 dB"
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct ThemePreview {
    bg: &'static str,
    panel: &'static str,
    border: &'static str,
    text: &'static str,
    muted: &'static str,
    accent: &'static str,
}

fn theme_preview(theme: Theme) -> ThemePreview {
    match theme {
        Theme::Dark => ThemePreview {
            bg: "#09090b",
            panel: "#18181b",
            border: "#3f3f46",
            text: "#f4f4f5",
            muted: "#a1a1aa",
            accent: "#14b8a6",
        },
        Theme::Light => ThemePreview {
            bg: "#fafafa",
            panel: "#ffffff",
            border: "#e4e4e7",
            text: "#18181b",
            muted: "#52525b",
            accent: "#0d9488",
        },
        Theme::Nord => ThemePreview {
            bg: "#242933",
            panel: "#2e3440",
            border: "#3b4252",
            text: "#eceff4",
            muted: "#a9b4c9",
            accent: "#88c0d0",
        },
        Theme::Sepia => ThemePreview {
            bg: "#f7f1e3",
            panel: "#fffaf0",
            border: "#e2d4bd",
            text: "#332921",
            muted: "#6b5b4a",
            accent: "#b45309",
        },
    }
}

struct TrayMenuBindings {
    toggle_item: MenuItem,
    status_item: MenuItem,
    id_toggle: MenuId,
    id_show: MenuId,
    id_quit: MenuId,
    mic_item_ids: Vec<(MenuId, Option<String>)>,
    model_item_ids: Vec<(MenuId, String)>,
}

struct TrayHandles {
    tray: TrayIcon,
    idle_icon: TrayIconImage,
    active_icon: TrayIconImage,
    bindings: TrayMenuBindings,
}

fn build_tray_menu(
    cur_settings: &AppSettings,
    mics: &[MicDeviceInfo],
    models: &[ModelCatalogItem],
    is_writing: bool,
    status_label: &str,
) -> (Menu, TrayMenuBindings) {
    let s = tr(cur_settings.ui_lang);
    let menu = Menu::new();
    let status_item = MenuItem::new(status_label, false, None);
    let toggle_label = if is_writing {
        s.tray_stop_writing
    } else {
        s.tray_start_writing
    };
    let toggle_item = MenuItem::new(toggle_label, true, None);
    let show_item = MenuItem::new(s.tray_open_studio, true, None);

    let mic_submenu = Submenu::new(s.tray_select_mic, true);
    let mut mic_item_ids = Vec::new();
    let sys_default_label = if cur_settings.selected_mic.is_none() {
        format!("✓ {}", s.tray_sys_default_mic)
    } else {
        s.tray_sys_default_mic.to_string()
    };
    let sys_item = MenuItem::new(sys_default_label, true, None);
    mic_item_ids.push((sys_item.id().clone(), None));
    let _ = mic_submenu.append(&sys_item);
    for m in mics {
        let prefix = if cur_settings.selected_mic.as_deref() == Some(m.id.as_str()) {
            "✓ "
        } else {
            ""
        };
        let item = MenuItem::new(format!("{prefix}{}", m.label), true, None);
        mic_item_ids.push((item.id().clone(), Some(m.id.clone())));
        let _ = mic_submenu.append(&item);
    }

    let model_submenu = Submenu::new(s.tray_speech_model, true);
    let mut model_item_ids = Vec::new();
    let downloaded: Vec<&ModelCatalogItem> =
        models.iter().filter(|m| m.available_on_disk).collect();
    if downloaded.is_empty() {
        let none_item = MenuItem::new(s.tray_no_models, false, None);
        let _ = model_submenu.append(&none_item);
    } else {
        for mdl in downloaded {
            let prefix = if cur_settings.model_file == mdl.file {
                "✓ "
            } else {
                ""
            };
            let item = MenuItem::new(format!("{prefix}{}", mdl.title), true, None);
            model_item_ids.push((item.id().clone(), mdl.file.clone()));
            let _ = model_submenu.append(&item);
        }
    }

    let quit_item = MenuItem::new(s.tray_quit, true, None);

    let id_toggle = toggle_item.id().clone();
    let id_show = show_item.id().clone();
    let id_quit = quit_item.id().clone();

    let _ = menu.append(&status_item);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&toggle_item);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&mic_submenu);
    let _ = menu.append(&model_submenu);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&show_item);
    let _ = menu.append(&quit_item);

    (
        menu,
        TrayMenuBindings {
            toggle_item,
            status_item,
            id_toggle,
            id_show,
            id_quit,
            mic_item_ids,
            model_item_ids,
        },
    )
}

fn init_system_tray(
    initial_settings: &AppSettings,
    mics: &[MicDeviceInfo],
    models: &[ModelCatalogItem],
) -> Option<TrayHandles> {
    let s = tr(initial_settings.ui_lang);
    let idle_rgba = generate_rgba_icon(32, false);
    let active_rgba = generate_rgba_icon(32, true);
    let idle_icon = TrayIconImage::from_rgba(idle_rgba, 32, 32).ok()?;
    let active_icon = TrayIconImage::from_rgba(active_rgba, 32, 32).ok()?;

    let status_label = if initial_settings.has_selected_model_on_disk() {
        s.tray_status_ready
    } else {
        s.tray_status_no_model
    };
    let (menu, bindings) = build_tray_menu(initial_settings, mics, models, false, status_label);

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(s.tray_tooltip)
        .with_icon(idle_icon.clone())
        .build()
        .ok()?;

    Some(TrayHandles {
        tray,
        idle_icon,
        active_icon,
        bindings,
    })
}

fn restore_main_window() {
    let w = window();
    w.set_visible(true);
    w.set_minimized(false);
    w.set_focus();
    spawn(async move {
        tokio::time::sleep(Duration::from_millis(55)).await;
        let w = window();
        w.set_visible(true);
        w.set_minimized(false);
        w.set_focus();
        tokio::time::sleep(Duration::from_millis(110)).await;
        window().set_focus();
    });
}

fn work_mode_id(mode: WorkMode) -> &'static str {
    match mode {
        WorkMode::Dictation => "dictation",
        WorkMode::Obs => "obs",
        WorkMode::Both => "both",
    }
}

fn parse_preset_hotkey(hotkey: &str) -> (ModifiersState, KeyCode) {
    match hotkey.trim() {
        "Alt+Shift+D" => (ModifiersState::ALT | ModifiersState::SHIFT, KeyCode::D),
        "Ctrl+Alt+V" => (ModifiersState::CONTROL | ModifiersState::ALT, KeyCode::V),
        "F9" => (ModifiersState::empty(), KeyCode::F9),
        _ => (
            ModifiersState::CONTROL | ModifiersState::SHIFT,
            KeyCode::Space,
        ),
    }
}

#[component]
fn GlobalHotkeyBinding(hotkey: String, mut hotkey_error: Signal<Option<String>>) -> Element {
    let ctx = use_context::<AppProps>();
    let eng = ctx.engine.clone();
    let combo = parse_preset_hotkey(&hotkey);
    let reg_result = use_global_shortcut(combo, move |st| {
        if st == HotKeyState::Pressed {
            eng.send(EngineCommand::ToggleWriteExternal);
        }
    });
    let err_msg = match reg_result {
        Ok(_) => None,
        Err(err) => Some(format!("{err:?}")),
    };
    use_effect(move || {
        if *hotkey_error.peek() != err_msg {
            hotkey_error.set(err_msg.clone());
        }
    });
    rsx! {}
}

#[derive(Clone)]
pub struct AppProps {
    pub initial_settings: AppSettings,
    pub live_settings: Arc<RwLock<AppSettings>>,
    pub engine: EngineHandle,
    pub ipc_ui_rx: Arc<Mutex<Option<UnboundedReceiver<IpcUiEvent>>>>,
    pub ipc_server: Option<Arc<IpcServerHandle>>,
}

#[component]
pub fn App() -> Element {
    let ctx = use_context::<AppProps>();
    let engine = ctx.engine.clone();

    let mut active_tab = use_signal(|| NavTab::Studio);
    let mut settings = use_signal(|| ctx.initial_settings.clone());
    let mut mics = use_signal(Vec::<MicDeviceInfo>::new);
    let mut models = use_signal(|| discover_models_for_settings(&ctx.initial_settings));
    let mut snap = use_signal(|| ctx.engine.read_snapshot());
    let mut meter_db = use_signal(|| -80.0f32);
    let mut meter_pct = use_signal(|| 0.0f32);
    let mut scratchpad = use_signal(String::new);
    let mut manual_local_path = use_signal(String::new);
    let mut toast_msg = use_signal(|| Option::<String>::None);
    let mut error_banner = use_signal(|| Option::<String>::None);
    let hotkey_reg_error = use_signal(|| Option::<String>::None);
    let is_wayland = is_wayland_session();

    let mut dl_progress = use_signal(|| Option::<DownloadProgress>::None);
    let mut dl_cancel = use_signal(|| Option::<Arc<AtomicBool>>::None);

    // Self-update & post-update "What's New" modal state
    let mut available_update = use_signal(|| Option::<ReleaseInfo>::None);
    let mut update_checking = use_signal(|| false);
    let mut update_up_to_date = use_signal(|| false);
    let mut update_progress = use_signal(|| Option::<UpdateProgress>::None);
    let mut update_cancel = use_signal(|| Option::<Arc<AtomicBool>>::None);
    let mut changelog_modal = use_signal(take_pending_changelog);
    let self_update_writable = use_hook(can_self_update);

    let tray_state = use_hook(|| {
        Rc::new(RefCell::new(init_system_tray(
            &settings.read(),
            &mics.read(),
            &models.read(),
        )))
    });

    let rebuild_tray = {
        let tray_cell = Rc::clone(&tray_state);
        move |cur_settings: &AppSettings,
              cur_mics: &[MicDeviceInfo],
              cur_models: &[ModelCatalogItem],
              is_writing: bool| {
            if let Ok(mut borrow) = tray_cell.try_borrow_mut()
                && let Some(handles) = borrow.as_mut()
            {
                let ts = tr(cur_settings.ui_lang);
                let status_label = if is_writing {
                    ts.tray_status_writing
                } else if cur_settings.has_selected_model_on_disk() {
                    ts.tray_status_ready
                } else {
                    ts.tray_status_no_model
                };
                let (new_menu, new_bindings) =
                    build_tray_menu(cur_settings, cur_mics, cur_models, is_writing, status_label);
                handles.tray.set_menu(Some(Box::new(new_menu)));
                let _ = handles.tray.set_tooltip(Some(ts.tray_tooltip));
                handles.bindings = new_bindings;
            }
        }
    };

    {
        let rebuild = rebuild_tray.clone();
        use_future(move || {
            let rebuild = rebuild.clone();
            async move {
                if let Ok(found) = tokio::task::spawn_blocking(list_microphones).await {
                    let s = settings.read().clone();
                    let mdls = models.read().clone();
                    let writing = snap.read().status.is_writing_external();
                    rebuild(&s, &found, &mdls, writing);
                    mics.set(found);
                }
            }
        });
    }

    let dispatch_tray_menu = {
        let tray_cell = Rc::clone(&tray_state);
        let eng_menu = engine.clone();
        let rebuild = rebuild_tray.clone();
        let srv_menu = ctx.ipc_server.clone();
        let live_menu = Arc::clone(&ctx.live_settings);
        Rc::new(RefCell::new(move |clicked_id: &MenuId| {
            enum Action {
                None,
                ToggleWrite,
                ShowWindow,
                Quit,
                SelectMic(Option<String>),
                SelectModel(String),
            }

            let action = if let Ok(borrow) = tray_cell.try_borrow()
                && let Some(h) = borrow.as_ref()
            {
                if *clicked_id == h.bindings.id_toggle {
                    Action::ToggleWrite
                } else if *clicked_id == h.bindings.id_show {
                    Action::ShowWindow
                } else if *clicked_id == h.bindings.id_quit {
                    Action::Quit
                } else if let Some((_, mic_choice)) = h
                    .bindings
                    .mic_item_ids
                    .iter()
                    .find(|(id, _)| id == clicked_id)
                {
                    Action::SelectMic(mic_choice.clone())
                } else if let Some((_, model_file)) = h
                    .bindings
                    .model_item_ids
                    .iter()
                    .find(|(id, _)| id == clicked_id)
                {
                    Action::SelectModel(model_file.clone())
                } else {
                    Action::None
                }
            } else {
                Action::None
            };

            match action {
                Action::None => {}
                Action::ToggleWrite => {
                    let s_now = settings.read().clone();
                    if s_now.has_selected_model_on_disk() {
                        eng_menu.send(EngineCommand::ToggleWriteExternal);
                    } else {
                        active_tab.set(NavTab::Recognition);
                        toast_msg.set(Some(tr(s_now.ui_lang).toast_need_model.to_string()));
                        restore_main_window();
                    }
                }
                Action::ShowWindow => {
                    restore_main_window();
                }
                Action::Quit => {
                    let _ = settings.read().save();
                    eng_menu.send(EngineCommand::Shutdown);
                    if let Some(srv) = srv_menu.as_ref() {
                        srv.cleanup();
                    }
                    if let Ok(mut borrow) = tray_cell.try_borrow_mut() {
                        let _ = borrow.take();
                    }
                    let w = window();
                    w.set_close_behavior(WindowCloseBehaviour::WindowCloses);
                    w.close();
                    std::process::exit(0);
                }
                Action::SelectMic(mic_choice) => {
                    let mut next = settings.read().clone();
                    next.selected_mic = mic_choice;
                    let _ = next.save();
                    if let Ok(mut live) = live_menu.write() {
                        *live = next.clone();
                    }
                    eng_menu.send(EngineCommand::UpdateSettings(Box::new(next.clone())));
                    let cur_mics = mics.read().clone();
                    let cur_models = models.read().clone();
                    let writing = snap.read().status.is_writing_external();
                    rebuild(&next, &cur_mics, &cur_models, writing);
                    settings.set(next);
                }
                Action::SelectModel(model_file) => {
                    let mut next = settings.read().clone();
                    next.model_file = model_file;
                    next.normalize_language();
                    let _ = next.save();
                    if let Ok(mut live) = live_menu.write() {
                        *live = next.clone();
                    }
                    eng_menu.send(EngineCommand::UpdateSettings(Box::new(next.clone())));
                    let cur_mics = mics.read().clone();
                    let cur_models = models.read().clone();
                    let writing = snap.read().status.is_writing_external();
                    rebuild(&next, &cur_mics, &cur_models, writing);
                    settings.set(next);
                }
            }
        }))
    };

    {
        let d1 = Rc::clone(&dispatch_tray_menu);
        use_muda_event_handler(move |event| {
            if let Ok(mut f) = d1.try_borrow_mut() {
                (f)(&event.id);
            }
        });
    }
    {
        let d2 = Rc::clone(&dispatch_tray_menu);
        use_tray_menu_event_handler(move |event| {
            if let Ok(mut f) = d2.try_borrow_mut() {
                (f)(&event.id);
            }
        });
    }

    // Automatic startup check for newer GitHub releases (non-blocking)
    use_future(move || async move {
        tokio::time::sleep(Duration::from_millis(1600)).await;
        let auto = settings.read().auto_check_updates;
        if !auto {
            return;
        }
        if let Ok(UpdateCheckResult::UpdateAvailable(info)) = check_for_update().await {
            let skipped = settings.read().skipped_update_version.clone();
            if skipped != info.version {
                available_update.set(Some(info));
            }
        }
    });

    // Listen for single-instance CLI / IPC events (`--toggle`, `--show`, `--quit`, etc.)
    {
        let rx_slot = Arc::clone(&ctx.ipc_ui_rx);
        let eng_ipc = engine.clone();
        let tray_ipc = Rc::clone(&tray_state);
        let srv_ipc = ctx.ipc_server.clone();
        use_future(move || {
            let rx_slot = Arc::clone(&rx_slot);
            let eng = eng_ipc.clone();
            let tray = Rc::clone(&tray_ipc);
            let srv = srv_ipc.clone();
            async move {
                let maybe_rx = rx_slot.lock().ok().and_then(|mut g| g.take());
                let Some(mut rx) = maybe_rx else {
                    return;
                };
                while let Some(ev) = rx.recv().await {
                    match ev {
                        IpcUiEvent::ShowWindow => {
                            restore_main_window();
                        }
                        IpcUiEvent::HideWindowIfVisible => {
                            let w = window();
                            if w.window.is_visible() {
                                w.set_visible(false);
                            }
                        }
                        IpcUiEvent::PromptNeedModel => {
                            let lang = settings.read().ui_lang;
                            active_tab.set(NavTab::Recognition);
                            toast_msg.set(Some(tr(lang).toast_need_model.to_string()));
                            restore_main_window();
                        }
                        IpcUiEvent::Quit => {
                            let _ = settings.read().save();
                            eng.send(EngineCommand::Shutdown);
                            if let Some(s) = srv.as_ref() {
                                s.cleanup();
                            }
                            if let Ok(mut borrow) = tray.try_borrow_mut() {
                                let _ = borrow.take();
                            }
                            let w = window();
                            w.set_close_behavior(WindowCloseBehaviour::WindowCloses);
                            w.close();
                            std::process::exit(0);
                        }
                    }
                }
            }
        });
    }

    use_tray_icon_event_handler(move |event| {
        if let TrayIconEvent::Click {
            button: dioxus::desktop::trayicon::MouseButton::Left,
            button_state: dioxus::desktop::trayicon::MouseButtonState::Up,
            ..
        } = event
        {
            restore_main_window();
        }
    });

    {
        let eng_poll = engine.clone();
        let tray_poll = Rc::clone(&tray_state);
        use_future(move || {
            let eng = eng_poll.clone();
            let tray = Rc::clone(&tray_poll);
            async move {
                let mut prev_writing: Option<bool> = None;
                let mut prev_status_str = String::new();
                loop {
                    tokio::time::sleep(Duration::from_millis(55)).await;
                    let latest = eng.read_snapshot();
                    let (db, pct) = if latest.status.is_listening() {
                        eng.current_rms_db()
                    } else {
                        (-80.0, 0.0)
                    };
                    meter_db.set(db);
                    meter_pct.set(pct);

                    let ui_lang = settings.read().ui_lang;
                    let ts = tr(ui_lang);
                    let is_writing = latest.status.is_writing_external();
                    let status_text = match &latest.status {
                        EngineStatus::NoModelInstalled => ts.tray_status_no_model.to_string(),
                        EngineStatus::Idle => ts.tray_status_ready.to_string(),
                        EngineStatus::LoadingModel(m) => format!("TinyASR — {m}…"),
                        EngineStatus::Listening(SessionMode::WriteExternal) => {
                            let l = if latest.active_lang.is_empty() {
                                "auto"
                            } else {
                                &latest.active_lang
                            };
                            format!("{} ({l})", ts.tray_status_writing)
                        }
                        EngineStatus::Listening(SessionMode::TestPreviewOnly) => {
                            ts.tray_status_preview.to_string()
                        }
                        EngineStatus::Error(_) => ts.tray_status_error.to_string(),
                    };

                    if let Ok(borrow) = tray.try_borrow()
                        && let Some(h) = borrow.as_ref()
                    {
                        if prev_writing != Some(is_writing) {
                            prev_writing = Some(is_writing);
                            let icon = if is_writing {
                                h.active_icon.clone()
                            } else {
                                h.idle_icon.clone()
                            };
                            let _ = h.tray.set_icon(Some(icon));
                            h.bindings.toggle_item.set_text(if is_writing {
                                ts.tray_stop_writing
                            } else {
                                ts.tray_start_writing
                            });
                        }
                        if prev_status_str != status_text {
                            prev_status_str = status_text.clone();
                            h.bindings.status_item.set_text(&status_text);
                            let _ = h.tray.set_tooltip(Some(&status_text));
                        }
                    }

                    snap.set(latest);
                }
            }
        });
    }

    let cur_settings = settings.read().clone();
    let cur_snap: EngineSnapshot = snap.read().clone();
    let cur_models = models.read().clone();
    let obs_status = engine.obs.status();
    let ui_lang = cur_settings.ui_lang;
    let is_rtl = ui_lang.is_rtl();
    let s = tr(ui_lang);
    let theme = cur_settings.theme;
    let dark = theme.is_dark();
    let has_model_ready = cur_settings.has_selected_model_on_disk();
    let has_vad_ready = cur_settings.has_vad_available();
    let downloaded_count = cur_models.iter().filter(|m| m.available_on_disk).count();

    let apply_settings = {
        let eng = engine.clone();
        let rebuild = rebuild_tray.clone();
        let live_cfg = Arc::clone(&ctx.live_settings);
        move |mut next: AppSettings| {
            if next.work_mode.publishes_obs() {
                next.obs_enabled = true;
            }
            window().set_close_behavior(if next.close_to_tray {
                WindowCloseBehaviour::WindowHides
            } else {
                WindowCloseBehaviour::WindowCloses
            });
            let _ = next.save();
            if let Ok(mut live) = live_cfg.write() {
                *live = next.clone();
            }
            let refreshed_models = discover_models_for_settings(&next);
            let cur_mics = mics.read().clone();
            let writing = snap.read().status.is_writing_external();
            rebuild(&next, &cur_mics, &refreshed_models, writing);
            models.set(refreshed_models);
            eng.send(EngineCommand::UpdateSettings(Box::new(next.clone())));
            settings.set(next);
        }
    };

    // Helper closure to register and activate a local `.tzf` or `.tzf.gz` file path
    let register_local_model_path = {
        let apply = apply_settings.clone();
        move |chosen_path: PathBuf| {
            error_banner.set(None);
            match inspect_local_tzf_file(&chosen_path) {
                Ok(meta) => {
                    let path_str = meta.canonical_path.to_string_lossy().to_string();
                    let mut next = settings.read().clone();
                    if !next.custom_model_paths.iter().any(|p| p == &path_str) {
                        next.custom_model_paths.insert(0, path_str.clone());
                    }
                    next.model_file = path_str;
                    next.normalize_language();
                    let lang = next.ui_lang;
                    let vad_ok = next.has_vad_available();
                    let mut apply_fn = apply.clone();
                    apply_fn(next);
                    let msg = match (vad_ok, lang) {
                        (true, UiLanguage::En) => {
                            format!("Activated local model '{}'.", meta.file_name)
                        }
                        (true, UiLanguage::Fa) => {
                            format!("مدل محلی «{}» فعال شد.", meta.file_name)
                        }
                        (false, UiLanguage::En) => format!(
                            "Added '{}'. Please download or select Silero VAD to enable recognition.",
                            meta.file_name
                        ),
                        (false, UiLanguage::Fa) => format!(
                            "مدل «{}» افزوده شد. برای شروع، فایل Silero VAD را انتخاب یا دانلود کنید.",
                            meta.file_name
                        ),
                    };
                    toast_msg.set(Some(msg));
                }
                Err(err) => {
                    error_banner.set(Some(err.to_string()));
                }
            }
        }
    };

    // Native file picker for `.tzf` / `.tzf.gz`
    let pick_local_model_dialog = {
        let reg = register_local_model_path.clone();
        move |_| {
            let mut reg_done = reg.clone();
            spawn(async move {
                let picked = rfd::AsyncFileDialog::new()
                    .set_title("Select TinyASR Model (.tzf or .tzf.gz)")
                    .add_filter("TinyASR Models (.tzf, .tzf.gz)", &["tzf", "gz"])
                    .pick_file()
                    .await;
                if let Some(handle) = picked {
                    reg_done(handle.path().to_path_buf());
                }
            });
        }
    };

    // Native file picker for local `silero_vad.onnx` / `.onnx.gz`
    let pick_local_vad_dialog = {
        let apply = apply_settings.clone();
        move |_| {
            let mut apply_done = apply.clone();
            spawn(async move {
                let picked = rfd::AsyncFileDialog::new()
                    .set_title("Select Silero VAD (silero_vad.onnx or .onnx.gz)")
                    .add_filter("Silero VAD (.onnx, .gz)", &["onnx", "gz"])
                    .pick_file()
                    .await;
                if let Some(handle) = picked {
                    match validate_local_vad_file(handle.path()) {
                        Ok(valid_path) => {
                            let mut next = settings.read().clone();
                            next.custom_vad_path = valid_path.to_string_lossy().to_string();
                            if next.model_file.is_empty()
                                && let Some(first) = first_installed_model(&next)
                            {
                                next.model_file = first;
                                next.normalize_language();
                            }
                            let lang = next.ui_lang;
                            apply_done(next);
                            toast_msg.set(Some(tr(lang).toast_vad_ready.to_string()));
                        }
                        Err(e) => {
                            error_banner.set(Some(e.to_string()));
                        }
                    }
                }
            });
        }
    };

    // Native folder picker for custom models directory
    let pick_models_folder_dialog = {
        let apply = apply_settings.clone();
        move |_| {
            let mut apply_done = apply.clone();
            spawn(async move {
                if let Some(folder) = rfd::AsyncFileDialog::new()
                    .set_title("Select Models Directory")
                    .pick_folder()
                    .await
                {
                    let mut next = settings.read().clone();
                    next.custom_models_dir = folder.path().to_string_lossy().to_string();
                    if !next.has_selected_model_on_disk()
                        && let Some(first) = first_installed_model(&next)
                    {
                        next.model_file = first;
                        next.normalize_language();
                    }
                    apply_done(next);
                }
            });
        }
    };

    // Download only Silero VAD (1.9 MiB)
    let start_vad_download = {
        let apply = apply_settings.clone();
        move |_| {
            if dl_progress.read().is_some() {
                return;
            }
            error_banner.set(None);
            let s_cur = settings.read().clone();
            let repo_url = s_cur.repo_url.clone();
            let models_dir = s_cur.resolve_models_dir();
            let lang = s_cur.ui_lang;
            let cancel_flag = Arc::new(AtomicBool::new(false));
            dl_cancel.set(Some(Arc::clone(&cancel_flag)));
            dl_progress.set(Some(DownloadProgress {
                model_file: "silero_vad.onnx.gz".to_string(),
                stage_label: format!("{repo_url}…"),
                downloaded_bytes: 0,
                total_bytes: Some(1_950_000),
                speed_mb_s: 0.0,
            }));

            let mut apply_done = apply.clone();
            spawn(async move {
                let res = download_vad_only(&repo_url, &models_dir, lang, cancel_flag, |prog| {
                    dl_progress.set(Some(prog));
                })
                .await;

                dl_progress.set(None);
                dl_cancel.set(None);

                match res {
                    Ok(()) => {
                        let mut next = settings.read().clone();
                        if next.model_file.is_empty()
                            && let Some(first) = first_installed_model(&next)
                        {
                            next.model_file = first;
                            next.normalize_language();
                        }
                        let l = next.ui_lang;
                        apply_done(next);
                        toast_msg.set(Some(tr(l).toast_vad_ready.to_string()));
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        if !msg.contains("cancelled") {
                            error_banner.set(Some(msg));
                        } else {
                            toast_msg.set(Some(tr(lang).toast_dl_cancelled.to_string()));
                        }
                    }
                }
            });
        }
    };

    let start_model_download = {
        let apply = apply_settings.clone();
        move |model_file: String, size_mb: f32| {
            if dl_progress.read().is_some() {
                return;
            }
            error_banner.set(None);
            let s_cur = settings.read().clone();
            let repo_url = s_cur.repo_url.clone();
            let models_dir = s_cur.resolve_models_dir();
            let lang = s_cur.ui_lang;
            let cancel_flag = Arc::new(AtomicBool::new(false));
            dl_cancel.set(Some(Arc::clone(&cancel_flag)));
            dl_progress.set(Some(DownloadProgress {
                model_file: model_file.clone(),
                stage_label: format!("{repo_url}…"),
                downloaded_bytes: 0,
                total_bytes: Some((size_mb * 1024.0 * 1024.0) as u64),
                speed_mb_s: 0.0,
            }));

            let mut apply_done = apply.clone();
            spawn(async move {
                let res = download_model_bundle(
                    &repo_url,
                    &models_dir,
                    &model_file,
                    size_mb,
                    lang,
                    cancel_flag,
                    |prog| {
                        dl_progress.set(Some(prog));
                    },
                )
                .await;

                dl_progress.set(None);
                dl_cancel.set(None);

                match res {
                    Ok(()) => {
                        let mut next = settings.read().clone();
                        next.model_file = model_file.clone();
                        next.normalize_language();
                        let l = next.ui_lang;
                        apply_done(next);
                        let msg = match l {
                            UiLanguage::En => format!("Model '{model_file}' is ready."),
                            UiLanguage::Fa => format!("مدل «{model_file}» دانلود و فعال شد."),
                        };
                        toast_msg.set(Some(msg));
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        if !msg.contains("cancelled") {
                            error_banner.set(Some(msg));
                        } else {
                            toast_msg.set(Some(tr(lang).toast_dl_cancelled.to_string()));
                        }
                    }
                }
            });
        }
    };

    // Manual update check trigger
    let trigger_update_check = move |_| {
        if update_checking() {
            return;
        }
        error_banner.set(None);
        update_up_to_date.set(false);
        update_checking.set(true);
        spawn(async move {
            let res = check_for_update().await;
            update_checking.set(false);
            match res {
                Ok(UpdateCheckResult::UpdateAvailable(info)) => {
                    available_update.set(Some(info));
                }
                Ok(UpdateCheckResult::UpToDate { .. }) => {
                    available_update.set(None);
                    update_up_to_date.set(true);
                }
                Err(err) => {
                    error_banner.set(Some(err.to_string()));
                }
            }
        });
    };

    // Download, SHA-256 verify, swap binary, and relaunch
    let start_app_update = {
        let eng_upd = engine.clone();
        let tray_upd = Rc::clone(&tray_state);
        let srv_upd = ctx.ipc_server.clone();
        move |rel: ReleaseInfo| {
            if update_progress.read().is_some() {
                return;
            }
            error_banner.set(None);
            let lang = settings.read().ui_lang;
            let cancel_flag = Arc::new(AtomicBool::new(false));
            update_cancel.set(Some(Arc::clone(&cancel_flag)));
            update_progress.set(Some(UpdateProgress {
                stage: format!("v{}…", rel.version),
                downloaded_bytes: 0,
                total_bytes: None,
                speed_mb_s: 0.0,
            }));

            let eng = eng_upd.clone();
            let tray = Rc::clone(&tray_upd);
            let srv = srv_upd.clone();
            spawn(async move {
                let res = download_and_install_update(&rel, lang, cancel_flag, |prog| {
                    update_progress.set(Some(prog));
                })
                .await;

                update_progress.set(None);
                update_cancel.set(None);

                match res {
                    Ok(exe_path) => {
                        let _ = settings.read().save();
                        eng.send(EngineCommand::Shutdown);
                        if let Some(s) = srv.as_ref() {
                            s.cleanup();
                        }
                        if let Ok(mut borrow) = tray.try_borrow_mut() {
                            let _ = borrow.take();
                        }
                        if let Err(err) = spawn_relaunch(&exe_path) {
                            error_banner.set(Some(err.to_string()));
                            return;
                        }
                        let w = window();
                        w.set_close_behavior(WindowCloseBehaviour::WindowCloses);
                        w.close();
                        std::process::exit(0);
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        if msg.contains("cancelled") {
                            toast_msg.set(Some(tr(lang).update_cancelled.to_string()));
                        } else {
                            error_banner.set(Some(msg));
                        }
                    }
                }
            });
        }
    };

    // Unslopped neutral zinc surface system + single deliberate teal accent
    let shell_bg = if dark {
        "h-screen w-screen overflow-hidden flex bg-zinc-950 text-zinc-100 select-none"
    } else {
        "h-screen w-screen overflow-hidden flex bg-zinc-50 text-zinc-900 select-none"
    };

    let sidebar_border = if is_rtl { "border-l" } else { "border-r" };
    let sidebar_cls = if dark {
        format!(
            "w-60 shrink-0 {sidebar_border} border-zinc-800/90 bg-zinc-900/60 flex flex-col justify-between p-3.5"
        )
    } else {
        format!(
            "w-60 shrink-0 {sidebar_border} border-zinc-200 bg-white flex flex-col justify-between p-3.5"
        )
    };

    let panel_cls = if dark {
        "rounded-xl border border-zinc-800/90 bg-zinc-900/50 p-5"
    } else {
        "rounded-xl border border-zinc-200 bg-white p-5"
    };

    let input_cls = if dark {
        "w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 focus:border-teal-500 focus:outline-none"
    } else {
        "w-full rounded-lg border border-zinc-300 bg-white px-3 py-2 text-sm text-zinc-900 focus:border-teal-600 focus:outline-none"
    };

    let btn_secondary = if dark {
        "inline-flex items-center justify-center gap-1.5 rounded-lg border border-zinc-800 bg-zinc-900 hover:bg-zinc-800 disabled:opacity-45 px-3 py-2 text-xs font-medium text-zinc-200 cursor-pointer transition-colors duration-150"
    } else {
        "inline-flex items-center justify-center gap-1.5 rounded-lg border border-zinc-300 bg-white hover:bg-zinc-100 disabled:opacity-45 px-3 py-2 text-xs font-medium text-zinc-800 cursor-pointer transition-colors duration-150"
    };

    let divider_cls = if dark {
        "border-zinc-800/80"
    } else {
        "border-zinc-200"
    };

    let muted_txt = if dark {
        "text-zinc-400"
    } else {
        "text-zinc-600"
    };
    let subtle_txt = "text-zinc-500";

    let is_writing = cur_snap.status.is_writing_external();
    let is_testing = cur_snap.status == EngineStatus::Listening(SessionMode::TestPreviewOnly);
    let main_active = is_writing
        || (!cur_settings.work_mode.writes_to_window() && is_testing);
    let start_session_mode = if cur_settings.work_mode.writes_to_window() {
        SessionMode::WriteExternal
    } else {
        SessionMode::TestPreviewOnly
    };
    let obs_enabled_effective = cur_settings.obs_server_enabled();
    let is_loading = matches!(cur_snap.status, EngineStatus::LoadingModel(_));
    let is_downloading = dl_progress.read().is_some();

    let model_langs: Vec<String> = if !cur_snap.model_langs.is_empty()
        && cur_snap.loaded_model_file.as_deref() == Some(cur_settings.model_file.as_str())
    {
        cur_snap.model_langs.clone()
    } else {
        cur_models
            .iter()
            .find(|m| m.file == cur_settings.model_file)
            .map(|m| m.langs.clone())
            .filter(|langs| !langs.is_empty())
            .unwrap_or_else(|| cur_settings.selected_model_langs())
    };

    let mut mic_options = vec![SelectOption::new("", s.input_sys_default)];
    for m in mics.read().iter() {
        mic_options.push(SelectOption::new(&m.id, &m.label));
    }

    // tinyasr recognizes exactly ONE language per session (it never auto-detects between
    // model languages by itself), so only offer real language codes declared by the model.
    let mut lang_options = Vec::new();
    for code in &model_langs {
        lang_options.push(SelectOption::new(
            code,
            format!("{} [{code}]", language_display_name_i18n(code, ui_lang)),
        ));
    }

    let beam_options = vec![
        SelectOption::new("1", s.beam_1),
        SelectOption::new("2", s.beam_2),
        SelectOption::new("4", s.beam_4),
        SelectOption::new("6", s.beam_6),
    ];

    let work_mode_options: Vec<SelectOption> = WorkMode::ALL
        .iter()
        .map(|mode| SelectOption::new(work_mode_id(*mode), mode.label(ui_lang)))
        .collect();

    let typing_mode_options = vec![
        SelectOption::new("commit", TypingMode::CommittedPhrases.label(ui_lang)),
        SelectOption::new("live", TypingMode::LiveStreaming.label(ui_lang)),
    ];

    let injection_options = vec![
        SelectOption::new("keysym", InjectionMethod::UnicodeKeysym.label(ui_lang)),
        SelectOption::new("paste", InjectionMethod::ClipboardPaste.label(ui_lang)),
        SelectOption::new("clipboard", InjectionMethod::ClipboardOnly.label(ui_lang)),
    ];

    let hotkey_options = vec![
        SelectOption::new("Ctrl+Shift+Space", "Ctrl+Shift+Space"),
        SelectOption::new("Alt+Shift+D", "Alt+Shift+D"),
        SelectOption::new("Ctrl+Alt+V", "Ctrl+Alt+V"),
        SelectOption::new("F9", "F9"),
    ];

    rsx! {
        if !is_wayland
            && cur_settings.global_hotkey_enabled
            && !cur_settings.global_hotkey.trim().is_empty()
        {
            GlobalHotkeyBinding {
                key: "{cur_settings.global_hotkey}",
                hotkey: cur_settings.global_hotkey.clone(),
                hotkey_error: hotkey_reg_error,
            }
        }
        div {
            dir: "{ui_lang.dir()}",
            class: "{shell_bg} {theme.css_class()}",

            // Navigation Sidebar (quiet chrome, crisp line icons)
            aside { class: "{sidebar_cls}",
                div { class: "space-y-5",
                    div { class: "flex items-center justify-between gap-2 px-1.5 pt-1",
                        div { class: "flex items-center gap-2.5 min-w-0",
                            div {
                                class: if is_writing {
                                    "h-8 w-8 shrink-0 rounded-lg bg-red-600 flex items-center justify-center text-white"
                                } else if dark {
                                    "h-8 w-8 shrink-0 rounded-lg border border-zinc-700 bg-zinc-800 flex items-center justify-center text-teal-400"
                                } else {
                                    "h-8 w-8 shrink-0 rounded-lg border border-zinc-200 bg-zinc-100 flex items-center justify-center text-teal-700"
                                },
                                IconMic { class: "w-4 h-4".to_string() }
                            }
                            div { class: "min-w-0",
                                div { class: "text-sm font-semibold tracking-tight truncate", "{s.app_name}" }
                                div { class: "text-[11px] {subtle_txt} truncate", "{s.app_subtitle}" }
                            }
                        }

                        // Instant EN / فا Bilingual Toggle Pill
                        button {
                            r#type: "button",
                            title: "{s.lang_toggle_title}",
                            class: if dark {
                                "shrink-0 rounded-md border border-zinc-800 bg-zinc-950 hover:border-zinc-700 px-2 py-1 text-[11px] font-medium text-zinc-300 cursor-pointer transition-colors"
                            } else {
                                "shrink-0 rounded-md border border-zinc-200 bg-zinc-50 hover:border-zinc-300 px-2 py-1 text-[11px] font-medium text-zinc-700 cursor-pointer transition-colors"
                            },
                            onclick: {
                                let mut apply = apply_settings.clone();
                                move |_| {
                                    let mut next = settings.read().clone();
                                    next.ui_lang = next.ui_lang.toggle();
                                    apply(next);
                                }
                            },
                            match ui_lang {
                                UiLanguage::En => "فارسی",
                                UiLanguage::Fa => "EN",
                            }
                        }
                    }

                    nav { class: "space-y-1",
                        for (tab, label, badge) in [
                            (NavTab::Studio, s.nav_studio, if is_writing { Some((s.badge_live, true)) } else { None }),
                            (NavTab::Recognition, s.nav_models, if downloaded_count == 0 { Some((s.badge_setup, false)) } else { None }),
                            (NavTab::Microphone, s.nav_microphone, None),
                            (NavTab::Obs, s.nav_obs, if obs_enabled_effective && obs_status.running { Some(("ON", true)) } else { None }),
                            (NavTab::Themes, s.nav_themes, None),
                            (NavTab::WritingAndTray, s.nav_writing, None),
                            (NavTab::About, s.nav_about, None),
                        ] {
                            button {
                                key: "{label}",
                                r#type: "button",
                                class: if active_tab() == tab {
                                    if dark {
                                        "w-full flex items-center justify-between rounded-lg px-3 py-2 text-sm font-medium bg-zinc-800/90 text-zinc-100 cursor-pointer transition-colors duration-100"
                                    } else {
                                        "w-full flex items-center justify-between rounded-lg px-3 py-2 text-sm font-medium bg-zinc-100 text-zinc-900 cursor-pointer transition-colors duration-100"
                                    }
                                } else if dark {
                                    "w-full flex items-center justify-between rounded-lg px-3 py-2 text-sm text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800/45 cursor-pointer transition-colors duration-100"
                                } else {
                                    "w-full flex items-center justify-between rounded-lg px-3 py-2 text-sm text-zinc-600 hover:text-zinc-900 hover:bg-zinc-100/70 cursor-pointer transition-colors duration-100"
                                },
                                onclick: move |_| active_tab.set(tab),
                                span { class: "flex items-center gap-2.5",
                                    span {
                                        class: if active_tab() == tab {
                                            "text-teal-500"
                                        } else {
                                            subtle_txt
                                        },
                                        match tab {
                                            NavTab::Studio => rsx! { IconWaveform {} },
                                            NavTab::Recognition => rsx! { IconLayers {} },
                                            NavTab::Microphone => rsx! { IconSliders {} },
                                            NavTab::Obs => rsx! { IconMonitor {} },
                                            NavTab::Themes => rsx! { IconPalette {} },
                                            NavTab::WritingAndTray => rsx! { IconKeyboard {} },
                                            NavTab::About => rsx! { IconInfo {} },
                                        }
                                    }
                                    span { "{label}" }
                                }
                                if let Some((b_txt, live)) = badge {
                                    span {
                                        class: if live {
                                            "rounded px-1.5 py-0.5 text-[10px] font-medium bg-red-600 text-white"
                                        } else if dark {
                                            "rounded px-1.5 py-0.5 text-[10px] font-medium bg-amber-500/20 text-amber-300"
                                        } else {
                                            "rounded px-1.5 py-0.5 text-[10px] font-medium bg-amber-100 text-amber-800"
                                        },
                                        "{b_txt}"
                                    }
                                }
                            }
                        }
                    }
                }

                // Compact Status & Window Controls Footer
                div { class: "space-y-2.5 pt-3 border-t {divider_cls}",
                    div {
                        class: if dark {
                            "rounded-lg bg-zinc-950/70 border border-zinc-800/80 p-2.5 space-y-1"
                        } else {
                            "rounded-lg bg-zinc-50 border border-zinc-200 p-2.5 space-y-1"
                        },
                        div { class: "flex items-center justify-between text-xs",
                            span { class: muted_txt, "{s.status_label}" }
                            span { class: "flex items-center gap-1.5 font-medium",
                                span {
                                    class: match &cur_snap.status {
                                        EngineStatus::NoModelInstalled => "h-1.5 w-1.5 rounded-full bg-amber-400",
                                        EngineStatus::Idle => "h-1.5 w-1.5 rounded-full bg-teal-500",
                                        EngineStatus::LoadingModel(_) => "h-1.5 w-1.5 rounded-full bg-amber-400",
                                        EngineStatus::Listening(SessionMode::WriteExternal) => "h-1.5 w-1.5 rounded-full bg-red-500",
                                        EngineStatus::Listening(SessionMode::TestPreviewOnly) => "h-1.5 w-1.5 rounded-full bg-teal-400",
                                        EngineStatus::Error(_) => "h-1.5 w-1.5 rounded-full bg-red-500",
                                    }
                                }
                                span {
                                    match &cur_snap.status {
                                        EngineStatus::NoModelInstalled => s.status_no_model,
                                        EngineStatus::Idle => s.status_ready,
                                        EngineStatus::LoadingModel(_) => s.status_loading,
                                        EngineStatus::Listening(SessionMode::WriteExternal) => s.status_writing,
                                        EngineStatus::Listening(SessionMode::TestPreviewOnly) => s.status_preview,
                                        EngineStatus::Error(_) => s.status_error,
                                    }
                                }
                            }
                        }
                        div { class: "text-[11px] truncate {subtle_txt}",
                            if cur_settings.model_file.is_empty() {
                                "{s.model_none}"
                            } else {
                                "{s.model_prefix} {cur_settings.active_model_display_name()}"
                            }
                        }
                        if is_wayland {
                            div { class: "text-[11px] truncate {subtle_txt}",
                                "{s.sidebar_cli_prefix} "
                                span { dir: "ltr", class: "font-mono", "tinyasr-gui-dictate --toggle" }
                            }
                        } else if cur_settings.global_hotkey_enabled {
                            div { class: "text-[11px] truncate {subtle_txt}",
                                "{s.hotkey_prefix} "
                                span { dir: "ltr", class: "font-mono", "{cur_settings.global_hotkey}" }
                            }
                        }
                    }

                    div { class: "flex gap-1.5",
                        button {
                            r#type: "button",
                            class: "flex-1 {btn_secondary}",
                            onclick: move |_| {
                                window().set_visible(false);
                            },
                            "{s.hide_to_tray}"
                        }
                        button {
                            r#type: "button",
                            class: "{btn_secondary}",
                            title: "{s.theme_toggle_title}",
                            onclick: {
                                let mut apply = apply_settings.clone();
                                move |_| {
                                    let mut next = settings.read().clone();
                                    let next_theme = if next.theme.is_dark() {
                                        Theme::Light
                                    } else {
                                        Theme::Dark
                                    };
                                    next.theme = next_theme;
                                    next.dark_mode = next_theme.is_dark();
                                    apply(next);
                                }
                            },
                            if dark {
                                IconSun {}
                            } else {
                                IconMoon {}
                            }
                        }
                    }
                }
            }

            // Main Workspace
            main { class: "flex-1 overflow-y-auto p-6 space-y-4",
                // Active App Update Progress Bar
                if let Some(uprog) = update_progress() {
                    div {
                        class: if dark {
                            "rounded-xl border border-teal-500/40 bg-zinc-900 p-4 space-y-2"
                        } else {
                            "rounded-xl border border-teal-300 bg-teal-50/60 p-4 space-y-2"
                        },
                        div { class: "flex items-center justify-between gap-4",
                            div { class: "text-xs font-medium flex items-center gap-2",
                                IconDownload {}
                                span { "{uprog.stage}" }
                            }
                            div { class: "flex items-center gap-3",
                                if uprog.downloaded_bytes > 0 {
                                    span { dir: "ltr", class: "font-mono tabular-nums text-xs {muted_txt}",
                                        if let Some(total) = uprog.total_bytes {
                                            "{(uprog.downloaded_bytes as f32 / 1_048_576.0):.1} / {(total as f32 / 1_048_576.0):.1} MiB ({uprog.percent():.0}%)"
                                        } else {
                                            "{(uprog.downloaded_bytes as f32 / 1_048_576.0):.1} MiB"
                                        }
                                    }
                                }
                                button {
                                    r#type: "button",
                                    class: "rounded-md border border-red-500/30 bg-red-500/10 hover:bg-red-500/20 px-2.5 py-1 text-xs font-medium text-red-400 cursor-pointer",
                                    onclick: move |_| {
                                        if let Some(flag) = update_cancel.read().as_ref() {
                                            flag.store(true, Ordering::Relaxed);
                                        }
                                    },
                                    "{s.cancel}"
                                }
                            }
                        }
                        div {
                            class: if dark {
                                "h-1.5 w-full rounded-full bg-zinc-800 overflow-hidden"
                            } else {
                                "h-1.5 w-full rounded-full bg-teal-200 overflow-hidden"
                            },
                            div {
                                class: "h-full rounded-full bg-teal-500 transition-all duration-100",
                                style: "width: {uprog.percent():.1}%;",
                            }
                        }
                    }
                } else if let Some(rel) = available_update() {
                    // Newer GitHub Release Available Banner
                    div {
                        class: if dark {
                            "rounded-xl border border-teal-500/40 bg-zinc-900/90 p-4 space-y-2.5"
                        } else {
                            "rounded-xl border border-teal-300 bg-teal-50/70 p-4 space-y-2.5"
                        },
                        div { class: "flex flex-wrap items-center justify-between gap-3",
                            div { class: "space-y-0.5",
                                div { class: "flex items-center gap-2 text-xs font-semibold",
                                    span { "{s.update_available_title}" }
                                    span { dir: "ltr", class: "rounded bg-teal-500/15 px-1.5 py-0.5 font-mono text-[11px] text-teal-400",
                                        "v{CURRENT_VERSION} → v{rel.version}"
                                    }
                                }
                                if !self_update_writable || rel.asset_url.is_none() {
                                    p { class: "text-[11px] {muted_txt}", "{s.update_readonly_hint}" }
                                }
                            }
                            div { class: "flex flex-wrap items-center gap-2",
                                if self_update_writable && rel.asset_url.is_some() {
                                    button {
                                        r#type: "button",
                                        class: "inline-flex items-center gap-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 px-3 py-1.5 text-xs font-medium text-white cursor-pointer transition-colors duration-150",
                                        onclick: {
                                            let mut do_upd = start_app_update.clone();
                                            let r = rel.clone();
                                            move |_| do_upd(r.clone())
                                        },
                                        IconDownload {}
                                        span { "{s.update_now}" }
                                    }
                                } else {
                                    a {
                                        href: "{rel.html_url}",
                                        class: "inline-flex items-center gap-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 px-3 py-1.5 text-xs font-medium text-white cursor-pointer transition-colors duration-150",
                                        "{s.update_open_release} ↗"
                                    }
                                }
                                if !rel.notes.trim().is_empty() {
                                    button {
                                        r#type: "button",
                                        class: "{btn_secondary}",
                                        onclick: {
                                            let r = rel.clone();
                                            move |_| {
                                                changelog_modal.set(Some(PendingChangelog {
                                                    version: r.version.clone(),
                                                    notes: r.notes.clone(),
                                                    release_url: r.html_url.clone(),
                                                }));
                                            }
                                        },
                                        "{s.update_view_notes}"
                                    }
                                }
                                button {
                                    r#type: "button",
                                    class: "{btn_secondary}",
                                    onclick: {
                                        let mut apply = apply_settings.clone();
                                        let ver = rel.version.clone();
                                        move |_| {
                                            let mut next = settings.read().clone();
                                            next.skipped_update_version = ver.clone();
                                            apply(next);
                                            available_update.set(None);
                                        }
                                    },
                                    "{s.update_skip_version}"
                                }
                                button {
                                    r#type: "button",
                                    class: "{btn_secondary}",
                                    onclick: move |_| available_update.set(None),
                                    "{s.dismiss}"
                                }
                            }
                        }
                    }
                }

                // Active Model Download Progress Bar
                if let Some(prog) = dl_progress() {
                    div {
                        class: if dark {
                            "rounded-xl border border-teal-500/40 bg-zinc-900 p-4 space-y-2"
                        } else {
                            "rounded-xl border border-teal-300 bg-teal-50/60 p-4 space-y-2"
                        },
                        div { class: "flex items-center justify-between gap-4",
                            div { class: "text-xs font-medium flex items-center gap-2",
                                IconDownload {}
                                span { "{prog.stage_label}" }
                            }
                            div { class: "flex items-center gap-3",
                                span { dir: "ltr", class: "font-mono tabular-nums text-xs {muted_txt}",
                                    if let Some(total) = prog.total_bytes {
                                        "{(prog.downloaded_bytes as f32 / 1_048_576.0):.1} / {(total as f32 / 1_048_576.0):.1} MiB ({prog.percent():.0}%) · {prog.speed_mb_s:.1} MB/s"
                                    } else {
                                        "{(prog.downloaded_bytes as f32 / 1_048_576.0):.1} MiB · {prog.speed_mb_s:.1} MB/s"
                                    }
                                }
                                button {
                                    r#type: "button",
                                    class: "rounded-md border border-red-500/30 bg-red-500/10 hover:bg-red-500/20 px-2.5 py-1 text-xs font-medium text-red-400 cursor-pointer",
                                    onclick: move |_| {
                                        if let Some(flag) = dl_cancel.read().as_ref() {
                                            flag.store(true, Ordering::Relaxed);
                                        }
                                    },
                                    "{s.cancel}"
                                }
                            }
                        }
                        div {
                            class: if dark {
                                "h-1.5 w-full rounded-full bg-zinc-800 overflow-hidden"
                            } else {
                                "h-1.5 w-full rounded-full bg-teal-200 overflow-hidden"
                            },
                            div {
                                class: "h-full rounded-full bg-teal-500 transition-all duration-100",
                                style: "width: {prog.percent():.1}%;",
                            }
                        }
                    }
                }

                // Error Banner
                if let Some(err) = error_banner() {
                    div { class: "rounded-lg border border-red-500/40 bg-red-500/10 px-4 py-2.5 text-xs text-red-400 flex items-center justify-between gap-3",
                        span { class: "select-text", "{err}" }
                        button {
                            r#type: "button",
                            class: "shrink-0 rounded-md bg-red-500/15 hover:bg-red-500/25 px-2.5 py-1 text-xs font-medium cursor-pointer",
                            onclick: move |_| error_banner.set(None),
                            "{s.dismiss}"
                        }
                    }
                } else if let EngineStatus::Error(err) = &cur_snap.status {
                    div { class: "rounded-lg border border-red-500/40 bg-red-500/10 px-4 py-2.5 text-xs text-red-400 flex items-center justify-between gap-3",
                        span { class: "select-text", "{err}" }
                        button {
                            r#type: "button",
                            class: "shrink-0 rounded-md bg-red-500/15 hover:bg-red-500/25 px-2.5 py-1 text-xs font-medium cursor-pointer",
                            onclick: {
                                let eng = engine.clone();
                                move |_| {
                                    eng.send(EngineCommand::PreloadModel);
                                }
                            },
                            "{s.retry}"
                        }
                    }
                }

                if let Some(msg) = toast_msg() {
                    div { class: "rounded-lg border border-teal-500/35 bg-teal-500/10 px-4 py-2 text-xs font-medium text-teal-400 flex items-center justify-between gap-3",
                        span { "{msg}" }
                        button {
                            r#type: "button",
                            class: "text-teal-300 hover:underline cursor-pointer",
                            onclick: move |_| toast_msg.set(None),
                            "{s.dismiss}"
                        }
                    }
                }

                match active_tab() {
                    NavTab::Studio => rsx! {
                        // Model Setup Callout (supports BOTH local .tzf/.tzf.gz AND 1-click download)
                        if !has_model_ready {
                            div {
                                class: if dark {
                                    "rounded-xl border border-zinc-800 bg-zinc-900/80 p-5 space-y-4"
                                } else {
                                    "rounded-xl border border-zinc-200 bg-white p-5 space-y-4"
                                },
                                div { class: "flex flex-wrap items-start justify-between gap-4",
                                    div { class: "space-y-1 max-w-xl",
                                        div { class: "text-xs font-medium text-amber-500", "{s.setup_tag}" }
                                        h2 { class: "text-base font-semibold", "{s.setup_title}" }
                                        p { class: "text-xs leading-relaxed {muted_txt}", "{s.setup_desc}" }
                                    }
                                    div { class: "flex flex-wrap items-center gap-2",
                                        button {
                                            r#type: "button",
                                            class: "{btn_secondary}",
                                            onclick: pick_local_model_dialog.clone(),
                                            IconFilePlus {}
                                            span { "{s.setup_import_local}" }
                                        }
                                        button {
                                            r#type: "button",
                                            class: "inline-flex items-center gap-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 px-3.5 py-2 text-xs font-medium text-white cursor-pointer transition-colors duration-150",
                                            onclick: move |_| active_tab.set(NavTab::Recognition),
                                            "{s.setup_open_models}"
                                        }
                                    }
                                }

                                div { class: "grid grid-cols-1 md:grid-cols-3 gap-2.5 pt-1",
                                    for quick_file in ["en-fa.tzf", "en-ru-uk.tzf", "en-es-it-pt.tzf"] {
                                        if let Some(m) = cur_models.iter().find(|item| item.file == quick_file).cloned() {
                                            div {
                                                key: "{m.file}",
                                                class: if dark {
                                                    "rounded-lg border border-zinc-800 bg-zinc-950/70 p-3 flex items-center justify-between gap-2"
                                                } else {
                                                    "rounded-lg border border-zinc-200 bg-zinc-50 p-3 flex items-center justify-between gap-2"
                                                },
                                                div { class: "min-w-0",
                                                    div { class: "text-xs font-medium truncate", "{m.title}" }
                                                    div { dir: "ltr", class: "font-mono tabular-nums text-[11px] {subtle_txt}", "{m.file} · {m.size_mb:.1} MiB" }
                                                }
                                                button {
                                                    r#type: "button",
                                                    disabled: is_downloading,
                                                    class: "{btn_secondary} shrink-0",
                                                    onclick: {
                                                        let mut dl = start_model_download.clone();
                                                        let file = m.file.clone();
                                                        let mb = m.size_mb;
                                                        move |_| dl(file.clone(), mb)
                                                    },
                                                    IconDownload {}
                                                    span { "{s.download_btn}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // Primary Studio Deck + Focal Multi-Segment dBFS Meter
                        div { class: "{panel_cls}",
                            div { class: "flex flex-wrap items-center justify-between gap-4",
                                div { class: "space-y-0.5",
                                    h1 { class: "text-lg font-semibold tracking-tight", "{s.studio_title}" }
                                    p { class: "text-xs {muted_txt}", "{s.studio_desc}" }
                                }

                                div { class: "flex items-center gap-2.5",
                                    button {
                                        r#type: "button",
                                        disabled: is_loading,
                                        class: if main_active {
                                            "rounded-lg bg-red-600 hover:bg-red-500 px-4 py-2.5 text-xs font-semibold text-white flex items-center gap-2 cursor-pointer transition-colors duration-150"
                                        } else if !has_model_ready {
                                            "rounded-lg bg-amber-500 hover:bg-amber-400 px-4 py-2.5 text-xs font-semibold text-zinc-950 flex items-center gap-2 cursor-pointer transition-colors duration-150"
                                        } else {
                                            "rounded-lg bg-teal-600 hover:bg-teal-500 disabled:opacity-50 px-4 py-2.5 text-xs font-semibold text-white flex items-center gap-2 cursor-pointer transition-colors duration-150"
                                        },
                                        onclick: {
                                            let eng = engine.clone();
                                            move |_| {
                                                if main_active {
                                                    eng.send(EngineCommand::Stop);
                                                } else if !has_model_ready {
                                                    active_tab.set(NavTab::Recognition);
                                                } else {
                                                    let s_now = settings.read().clone();
                                                    if s_now.work_mode.writes_to_window()
                                                        && s_now.hide_on_start_writing
                                                    {
                                                        window().set_visible(false);
                                                    }
                                                    eng.send(EngineCommand::Start(start_session_mode));
                                                }
                                            }
                                        },
                                        span {
                                            class: if main_active {
                                                "h-2 w-2 rounded-[2px] bg-white"
                                            } else {
                                                "h-2 w-2 rounded-full bg-current"
                                            }
                                        }
                                        if main_active {
                                            "{s.btn_stop_writing}"
                                        } else if is_loading {
                                            "{s.btn_loading_model}"
                                        } else if !has_model_ready {
                                            "{s.btn_select_model_first}"
                                        } else {
                                            "{s.btn_start_writing}"
                                        }
                                    }

                                    button {
                                        r#type: "button",
                                        disabled: is_loading || !has_model_ready,
                                        class: if is_testing {
                                            "rounded-lg border border-teal-500 bg-teal-500/15 px-3.5 py-2.5 text-xs font-medium text-teal-400 cursor-pointer transition-colors duration-150"
                                        } else {
                                            format!("{btn_secondary} py-2.5 px-3.5")
                                        },
                                        onclick: {
                                            let eng = engine.clone();
                                            move |_| {
                                                if is_testing {
                                                    eng.send(EngineCommand::Stop);
                                                } else {
                                                    eng.send(EngineCommand::Start(SessionMode::TestPreviewOnly));
                                                }
                                            }
                                        },
                                        if is_testing { "{s.btn_stop_test}" } else { "{s.btn_test_mic}" }
                                    }
                                }
                            }

                            // Studio Focal Point: 24-Segment Signal Meter + Telemetry Strip
                            div { class: "mt-5 pt-4 border-t {divider_cls} grid grid-cols-1 lg:grid-cols-12 gap-5 items-start",
                                div { class: "lg:col-span-6 space-y-2",
                                    div { class: "flex items-center justify-between text-xs",
                                        span { class: "font-medium", "{s.meter_label}" }
                                        span { dir: "ltr", class: "font-mono tabular-nums text-[11px] {muted_txt}",
                                            if cur_snap.status.is_listening() {
                                                "{meter_db():.0} dBFS"
                                            } else {
                                                "{s.meter_idle}"
                                            }
                                        }
                                    }
                                    StudioSignalMeter {
                                        db: meter_db(),
                                        pct: meter_pct(),
                                        active: cur_snap.status.is_listening(),
                                        dark: dark,
                                    }
                                    div { class: "text-[11px] truncate {subtle_txt}",
                                        if !cur_snap.active_mic_name.is_empty() {
                                            "{s.input_active_prefix} {cur_snap.active_mic_name} ({cur_snap.active_mic_rate} Hz)"
                                        } else if let Some(sel) = &cur_settings.selected_mic {
                                            "{s.input_selected_prefix} {sel}"
                                        } else {
                                            "{s.input_selected_prefix} {s.input_sys_default}"
                                        }
                                    }
                                }

                                div { class: "lg:col-span-3 space-y-1",
                                    div { class: "text-xs {muted_txt}", "{s.active_lang_model_label}" }
                                    div { class: "text-sm font-medium truncate",
                                        if !has_model_ready {
                                            "{s.no_model_selected}"
                                        } else if !cur_snap.active_lang.is_empty() {
                                            "{language_display_name_i18n(&cur_snap.active_lang, ui_lang)}"
                                        } else {
                                            "{language_display_name_i18n(&cur_settings.language, ui_lang)}"
                                        }
                                    }
                                    div { class: "text-[11px] truncate {subtle_txt}",
                                        if cur_snap.loaded_model_file.is_some() {
                                            "{s.ready_model_prefix} {cur_settings.active_model_display_name()} ({cur_snap.model_load_ms} ms)"
                                        } else if !has_model_ready {
                                            "{s.open_models_hint}"
                                        } else {
                                            "{s.preparing_model_prefix} {cur_settings.active_model_display_name()}…"
                                        }
                                    }
                                }

                                div { class: "lg:col-span-3 space-y-1",
                                    div { class: "text-xs {muted_txt}", "{s.target_window_label}" }
                                    div { class: "text-sm font-medium truncate",
                                        "{cur_snap.active_window.display_label_i18n(ui_lang)}"
                                    }
                                    div { class: "text-[11px] tabular-nums {subtle_txt}",
                                        "{s.words_written_prefix} {cur_snap.words_written_count}"
                                    }
                                }
                            }
                        }

                        // Transcript Stream Panel
                        div { class: "{panel_cls}",
                            div { class: "flex items-center justify-between mb-3",
                                div { class: "flex items-center gap-2.5",
                                    h2 { class: "text-sm font-semibold", "{s.transcript_title}" }
                                    if let Some(eou) = cur_snap.last_eou_prob {
                                        span {
                                            dir: "ltr",
                                            class: if dark {
                                                "rounded bg-zinc-800 px-2 py-0.5 text-[11px] text-zinc-300 font-mono tabular-nums"
                                            } else {
                                                "rounded bg-zinc-100 px-2 py-0.5 text-[11px] text-zinc-600 font-mono tabular-nums"
                                            },
                                            "EOU {(eou * 100.0):.0}%"
                                        }
                                    }
                                }
                                div { class: "flex items-center gap-2",
                                    button {
                                        r#type: "button",
                                        class: "{btn_secondary}",
                                        onclick: {
                                            let segs = cur_snap.segments.clone();
                                            move |_| {
                                                let full: String = segs
                                                    .iter()
                                                    .map(|seg| seg.text.as_str())
                                                    .collect::<Vec<_>>()
                                                    .join(" ");
                                                if !full.is_empty()
                                                    && let Ok(mut cb) = arboard::Clipboard::new()
                                                    && cb.set_text(full).is_ok()
                                                {
                                                    let l = settings.read().ui_lang;
                                                    toast_msg.set(Some(tr(l).toast_copied.to_string()));
                                                }
                                            }
                                        },
                                        "{s.copy_all}"
                                    }
                                    button {
                                        r#type: "button",
                                        class: "{btn_secondary}",
                                        onclick: {
                                            let eng = engine.clone();
                                            move |_| {
                                                eng.send(EngineCommand::ClearTranscript);
                                            }
                                        },
                                        "{s.clear}"
                                    }
                                }
                            }

                            div {
                                dir: "auto",
                                class: if dark {
                                    "min-h-44 max-h-64 overflow-y-auto rounded-lg border border-zinc-800 bg-zinc-950 p-4 space-y-2 select-text text-sm leading-relaxed"
                                } else {
                                    "min-h-44 max-h-64 overflow-y-auto rounded-lg border border-zinc-200 bg-zinc-50 p-4 space-y-2 select-text text-sm leading-relaxed"
                                },
                                if cur_snap.segments.is_empty()
                                    && cur_snap.partial_open.is_empty()
                                    && cur_snap.partial_tail.is_empty()
                                {
                                    div { class: "h-32 flex flex-col items-center justify-center text-center {subtle_txt} text-xs",
                                        p { class: "font-medium", "{s.transcript_empty_title}" }
                                        p { class: "mt-1", "{s.transcript_empty_hint}" }
                                    }
                                } else {
                                    for (idx, seg) in cur_snap.segments.iter().enumerate() {
                                        div { key: "{idx}", class: "flex items-baseline gap-2.5",
                                            span {
                                                dir: "ltr",
                                                class: if dark {
                                                    "shrink-0 font-mono tabular-nums text-[11px] px-1.5 py-0.5 rounded bg-zinc-800 text-zinc-400"
                                                } else {
                                                    "shrink-0 font-mono tabular-nums text-[11px] px-1.5 py-0.5 rounded bg-zinc-200/80 text-zinc-600"
                                                },
                                                "{seg.timestamp_label} · {seg.lang}"
                                            }
                                            span { dir: "auto", "{seg.text}" }
                                        }
                                    }
                                    if !cur_snap.partial_open.is_empty() || !cur_snap.partial_tail.is_empty() {
                                        div { class: "flex items-baseline gap-2.5 pt-1",
                                            span { class: "shrink-0 font-mono text-[11px] px-1.5 py-0.5 rounded bg-teal-500/15 text-teal-400",
                                                "{s.live_tag}"
                                            }
                                            span { dir: "auto",
                                                span { class: "font-medium text-teal-400", "{cur_snap.partial_open}" }
                                                if !cur_snap.partial_open.is_empty() && !cur_snap.partial_tail.is_empty() {
                                                    span { " " }
                                                }
                                                span { class: muted_txt, "{cur_snap.partial_tail}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // Scratchpad Panel
                        div { class: "{panel_cls}",
                            div { class: "flex flex-wrap items-center justify-between gap-2 mb-2",
                                label { class: "text-xs font-medium", "{s.scratchpad_title}" }
                                span { class: "text-[11px] {subtle_txt}", "{s.scratchpad_hint}" }
                            }
                            textarea {
                                dir: "auto",
                                rows: "3",
                                placeholder: "{s.scratchpad_placeholder}",
                                class: "{input_cls} select-text resize-none",
                                value: "{scratchpad}",
                                oninput: move |ev| scratchpad.set(ev.value()),
                            }
                        }
                    },

                    NavTab::Microphone => rsx! {
                        div { class: "{panel_cls}",
                            div { class: "flex items-center justify-between gap-4 mb-5",
                                div {
                                    h2 { class: "text-base font-semibold", "{s.mic_title}" }
                                    p { class: "text-xs {muted_txt} mt-0.5", "{s.mic_desc}" }
                                }
                                button {
                                    r#type: "button",
                                    class: "{btn_secondary}",
                                    onclick: {
                                        let rebuild = rebuild_tray.clone();
                                        move |_| {
                                            let found = list_microphones();
                                            let s_cur = settings.read().clone();
                                            let mdls = models.read().clone();
                                            let writing = snap.read().status.is_writing_external();
                                            rebuild(&s_cur, &found, &mdls, writing);
                                            mics.set(found);
                                            toast_msg.set(Some(tr(s_cur.ui_lang).toast_mics_refreshed.to_string()));
                                        }
                                    },
                                    "{s.refresh_mics}"
                                }
                            }

                            div { class: "space-y-5",
                                div { class: "space-y-1.5",
                                    label { class: "block text-xs font-medium", "{s.mic_device_label}" }
                                    CustomSelect {
                                        options: mic_options,
                                        value: cur_settings.selected_mic.clone().unwrap_or_default(),
                                        dark: dark,
                                        is_rtl: is_rtl,
                                        placeholder: s.select_placeholder.to_string(),
                                        empty_label: s.no_options.to_string(),
                                        on_change: {
                                            let mut apply = apply_settings.clone();
                                            move |val: String| {
                                                let mut next = settings.read().clone();
                                                next.selected_mic = if val.is_empty() { None } else { Some(val) };
                                                apply(next);
                                            }
                                        },
                                    }
                                }

                                div { class: "space-y-1.5",
                                    div { class: "flex items-center justify-between text-xs",
                                        label { class: "font-medium", "{s.mic_gain_label}" }
                                        span { dir: "ltr", class: "font-mono tabular-nums text-teal-400 font-medium",
                                            "{(cur_settings.mic_gain * 100.0):.0}% ({cur_settings.mic_gain:.2}×)"
                                        }
                                    }
                                    input {
                                        dir: "ltr",
                                        r#type: "range",
                                        min: "25",
                                        max: "400",
                                        step: "5",
                                        class: "w-full accent-teal-500 cursor-pointer",
                                        value: "{(cur_settings.mic_gain * 100.0).round() as i32}",
                                        oninput: {
                                            let mut apply = apply_settings.clone();
                                            move |ev| {
                                                if let Ok(pct) = ev.value().parse::<f32>() {
                                                    let mut next = settings.read().clone();
                                                    next.mic_gain = (pct / 100.0).clamp(0.25, 4.0);
                                                    apply(next);
                                                }
                                            }
                                        },
                                    }
                                    p { class: "text-xs {subtle_txt}", "{s.mic_gain_hint}" }
                                }

                                div { class: "space-y-1.5",
                                    div { class: "flex items-center justify-between text-xs",
                                        label { class: "font-medium", "{s.noise_gate_label}" }
                                        span { dir: "ltr", class: "font-mono tabular-nums text-teal-400 font-medium",
                                            if cur_settings.noise_gate_db <= -79.0 {
                                                "{s.noise_gate_off}"
                                            } else {
                                                "{cur_settings.noise_gate_db:.0} dBFS"
                                            }
                                        }
                                    }
                                    input {
                                        dir: "ltr",
                                        r#type: "range",
                                        min: "-80",
                                        max: "-30",
                                        step: "1",
                                        class: "w-full accent-teal-500 cursor-pointer",
                                        value: "{cur_settings.noise_gate_db.round() as i32}",
                                        oninput: {
                                            let mut apply = apply_settings.clone();
                                            move |ev| {
                                                if let Ok(db) = ev.value().parse::<f32>() {
                                                    let mut next = settings.read().clone();
                                                    next.noise_gate_db = db.clamp(-80.0, -30.0);
                                                    apply(next);
                                                }
                                            }
                                        },
                                    }
                                    p { class: "text-xs {subtle_txt}", "{s.noise_gate_hint}" }
                                }
                            }
                        }
                    },

                    NavTab::Recognition => rsx! {
                        // Local User Models Panel (.tzf & .tzf.gz + Local/Remote Silero VAD)
                        div { class: "{panel_cls} space-y-4",
                            div { class: "flex flex-wrap items-start justify-between gap-3",
                                div {
                                    h2 { class: "text-base font-semibold", "{s.local_models_title}" }
                                    p { class: "text-xs {muted_txt} mt-0.5", "{s.local_models_desc}" }
                                }
                                div { class: "flex flex-wrap items-center gap-2",
                                    button {
                                        r#type: "button",
                                        class: "inline-flex items-center gap-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 px-3 py-2 text-xs font-medium text-white cursor-pointer transition-colors duration-150",
                                        onclick: pick_local_model_dialog.clone(),
                                        IconFilePlus {}
                                        span { "{s.btn_add_local_model}" }
                                    }
                                    button {
                                        r#type: "button",
                                        class: "{btn_secondary}",
                                        onclick: pick_models_folder_dialog,
                                        IconFolder {}
                                        span { "{s.btn_browse_models_dir}" }
                                    }
                                }
                            }

                            // Direct File Path Input (works everywhere even without portal dialog)
                            div { class: "flex gap-2",
                                input {
                                    dir: "ltr",
                                    r#type: "text",
                                    placeholder: "{s.local_path_placeholder}",
                                    class: "{input_cls} font-mono text-xs select-text",
                                    value: "{manual_local_path}",
                                    oninput: move |ev| manual_local_path.set(ev.value()),
                                }
                                button {
                                    r#type: "button",
                                    disabled: manual_local_path.read().trim().is_empty(),
                                    class: "{btn_secondary} shrink-0",
                                    onclick: {
                                        let mut reg = register_local_model_path.clone();
                                        move |_| {
                                            let p = manual_local_path.read().trim().to_string();
                                            if !p.is_empty() {
                                                reg(PathBuf::from(p));
                                                manual_local_path.set(String::new());
                                            }
                                        }
                                    },
                                    "{s.btn_add_path}"
                                }
                            }

                            // Silero VAD Status & Actions (essential for offline/local .tzf users)
                            div {
                                class: if dark {
                                    "rounded-lg border border-zinc-800 bg-zinc-950/70 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-3"
                                } else {
                                    "rounded-lg border border-zinc-200 bg-zinc-50 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-3"
                                },
                                div { class: "flex items-center gap-2 text-xs",
                                    span {
                                        class: if has_vad_ready {
                                            "h-2 w-2 rounded-full bg-teal-500"
                                        } else {
                                            "h-2 w-2 rounded-full bg-amber-400"
                                        }
                                    }
                                    span {
                                        class: if has_vad_ready { muted_txt } else { "text-amber-400 font-medium" },
                                        if has_vad_ready { "{s.vad_status_ready}" } else { "{s.vad_status_missing}" }
                                    }
                                }
                                div { class: "flex flex-wrap items-center gap-2",
                                    button {
                                        r#type: "button",
                                        class: "{btn_secondary}",
                                        onclick: pick_local_vad_dialog,
                                        "{s.btn_select_local_vad}"
                                    }
                                    if !has_vad_ready {
                                        button {
                                            r#type: "button",
                                            disabled: is_downloading,
                                            class: "inline-flex items-center gap-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:opacity-45 px-3 py-1.5 text-xs font-medium text-white cursor-pointer",
                                            onclick: start_vad_download,
                                            IconDownload {}
                                            span { "{s.btn_download_vad}" }
                                        }
                                    }
                                }
                            }

                            // Custom Models Directory row if customized
                            if !cur_settings.custom_models_dir.trim().is_empty() {
                                div { class: "flex items-center justify-between gap-2 text-xs {muted_txt}",
                                    span {
                                        "{s.custom_dir_label}: "
                                        span { dir: "ltr", class: "font-mono select-text", "{cur_settings.custom_models_dir}" }
                                    }
                                    button {
                                        r#type: "button",
                                        class: "{btn_secondary}",
                                        onclick: {
                                            let mut apply = apply_settings.clone();
                                            move |_| {
                                                let mut next = settings.read().clone();
                                                next.custom_models_dir.clear();
                                                apply(next);
                                            }
                                        },
                                        "{s.reset}"
                                    }
                                }
                            }
                        }

                        // Model Catalog & Installed Models Panel
                        div { class: "{panel_cls}",
                            div { class: "flex flex-wrap items-start justify-between gap-4 mb-4",
                                div {
                                    h2 { class: "text-base font-semibold", "{s.models_title}" }
                                    p { class: "text-xs {muted_txt} mt-0.5",
                                        "{s.models_desc_prefix} "
                                        span { dir: "ltr", class: "font-mono select-text", "{cur_settings.resolve_models_dir().display()}" }
                                    }
                                }
                                span {
                                    class: if dark {
                                        "rounded-md bg-zinc-800 px-2.5 py-1 text-xs font-mono tabular-nums text-zinc-300"
                                    } else {
                                        "rounded-md bg-zinc-100 px-2.5 py-1 text-xs font-mono tabular-nums text-zinc-700"
                                    },
                                    "{downloaded_count} / {cur_models.len()} {s.installed_suffix}"
                                }
                            }

                            // Repository URL input
                            div { class: "mb-4 space-y-1",
                                label { class: "block text-xs font-medium {muted_txt}", "{s.repo_url_label}" }
                                div { class: "flex gap-2",
                                    input {
                                        dir: "ltr",
                                        r#type: "text",
                                        class: "{input_cls} font-mono text-xs select-text",
                                        value: "{cur_settings.repo_url}",
                                        onchange: {
                                            let mut apply = apply_settings.clone();
                                            move |ev| {
                                                let mut next = settings.read().clone();
                                                let v = ev.value();
                                                next.repo_url = if v.trim().is_empty() {
                                                    DEFAULT_REPO_URL.to_string()
                                                } else {
                                                    v.trim().to_string()
                                                };
                                                apply(next);
                                            }
                                        },
                                    }
                                    if cur_settings.repo_url != DEFAULT_REPO_URL {
                                        button {
                                            r#type: "button",
                                            class: "{btn_secondary} shrink-0",
                                            onclick: {
                                                let mut apply = apply_settings.clone();
                                                move |_| {
                                                    let mut next = settings.read().clone();
                                                    next.repo_url = DEFAULT_REPO_URL.to_string();
                                                    apply(next);
                                                }
                                            },
                                            "{s.reset}"
                                        }
                                    }
                                }
                            }

                            // Grid of Local + Downloadable Models
                            div { class: "grid grid-cols-1 md:grid-cols-2 gap-3",
                                for m in cur_models.iter() {
                                    {
                                        let is_selected = cur_settings.model_file == m.file && m.available_on_disk;
                                        let this_downloading = dl_progress
                                            .read()
                                            .as_ref()
                                            .is_some_and(|p| p.model_file == m.file);
                                        let item_cls = if is_selected {
                                            if dark {
                                                "rounded-lg border border-teal-500 bg-teal-950/20 p-3.5 flex flex-col justify-between gap-3"
                                            } else {
                                                "rounded-lg border border-teal-600 bg-teal-50/50 p-3.5 flex flex-col justify-between gap-3"
                                            }
                                        } else if dark {
                                            "rounded-lg border border-zinc-800 bg-zinc-950/60 p-3.5 flex flex-col justify-between gap-3"
                                        } else {
                                            "rounded-lg border border-zinc-200 bg-zinc-50/70 p-3.5 flex flex-col justify-between gap-3"
                                        };

                                        rsx! {
                                            div { key: "{m.file}", class: item_cls,
                                                div { class: "space-y-1",
                                                    div { class: "flex items-start justify-between gap-2",
                                                        div { class: "text-sm font-medium", "{m.title}" }
                                                        div { class: "shrink-0 flex items-center gap-1.5",
                                                            if m.is_user_local {
                                                                span { class: "rounded bg-zinc-800 px-1.5 py-0.5 text-[10px] font-medium text-zinc-300",
                                                                    "{s.badge_local}"
                                                                }
                                                            }
                                                            if m.available_on_disk {
                                                                span { class: "rounded bg-teal-500/15 px-1.5 py-0.5 text-[10px] font-medium text-teal-400",
                                                                    "{s.badge_installed}"
                                                                }
                                                            } else if m.model_file_present {
                                                                span { class: "rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-amber-400",
                                                                    "{s.badge_needs_vad}"
                                                                }
                                                            } else {
                                                                span { dir: "ltr", class: "font-mono tabular-nums text-xs {subtle_txt}",
                                                                    "{m.size_mb:.1} MiB"
                                                                }
                                                            }
                                                        }
                                                    }
                                                    div { dir: "ltr", class: "text-[11px] font-mono truncate {subtle_txt}",
                                                        if m.langs.is_empty() {
                                                            "{m.display_file} · {m.size_mb:.1} MiB"
                                                        } else {
                                                            "{m.display_file} · [{m.langs.join(\", \")}]"
                                                        }
                                                    }
                                                }

                                                div { class: "flex items-center gap-2 pt-0.5",
                                                    if m.model_file_present {
                                                        button {
                                                            r#type: "button",
                                                            disabled: is_selected || !m.available_on_disk,
                                                            class: if is_selected {
                                                                "flex-1 rounded-lg border border-teal-500/40 bg-teal-500/15 px-3 py-1.5 text-xs font-medium text-teal-400 cursor-default"
                                                            } else {
                                                                "flex-1 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:opacity-45 px-3 py-1.5 text-xs font-medium text-white cursor-pointer transition-colors duration-150"
                                                            },
                                                            onclick: {
                                                                let mut apply = apply_settings.clone();
                                                                let file = m.file.clone();
                                                                move |_| {
                                                                    let mut next = settings.read().clone();
                                                                    next.model_file = file.clone();
                                                                    next.normalize_language();
                                                                    apply(next);
                                                                }
                                                            },
                                                            if is_selected { "✓ {s.btn_active_model}" } else { "{s.btn_use_model}" }
                                                        }
                                                        button {
                                                            r#type: "button",
                                                            disabled: is_downloading,
                                                            class: "{btn_secondary} hover:text-red-400",
                                                            onclick: {
                                                                let mut apply = apply_settings.clone();
                                                                let file = m.file.clone();
                                                                let is_ext = m.is_user_local && std::path::Path::new(&m.file).is_file();
                                                                move |_| {
                                                                    let mut next = settings.read().clone();
                                                                    if is_ext {
                                                                        // Unlink user's external local file from list without deleting their file on disk
                                                                        next.custom_model_paths.retain(|p| p != &file);
                                                                    } else {
                                                                        let dir = next.resolve_models_dir();
                                                                        if let Err(e) = delete_model_from_disk(&dir, &file) {
                                                                            error_banner.set(Some(format!("Failed deleting {file}: {e}")));
                                                                            return;
                                                                        }
                                                                    }
                                                                    if next.model_file == file {
                                                                        next.model_file = first_installed_model(&next).unwrap_or_default();
                                                                        next.normalize_language();
                                                                    }
                                                                    apply(next);
                                                                }
                                                            },
                                                            if m.is_user_local && std::path::Path::new(&m.file).is_file() {
                                                                "{s.btn_remove_local}"
                                                            } else {
                                                                "{s.btn_delete_model}"
                                                            }
                                                        }
                                                    } else {
                                                        button {
                                                            r#type: "button",
                                                            disabled: is_downloading,
                                                            class: "w-full inline-flex items-center justify-center gap-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:opacity-45 px-3 py-1.5 text-xs font-medium text-white cursor-pointer transition-colors duration-150",
                                                            onclick: {
                                                                let mut dl = start_model_download.clone();
                                                                let file = m.file.clone();
                                                                let mb = m.size_mb;
                                                                move |_| dl(file.clone(), mb)
                                                            },
                                                            if this_downloading {
                                                                "{s.btn_downloading}"
                                                            } else {
                                                                IconDownload {}
                                                                span { "{s.download_btn} ({m.size_mb:.1} MiB)" }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // Language & Decoder Parameters
                        div { class: "{panel_cls}",
                            h3 { class: "text-base font-semibold mb-4", "{s.decoder_title}" }
                            div { class: "space-y-4",
                                div { class: "space-y-1.5",
                                    label { class: "block text-xs font-medium", "{s.rec_lang_label}" }
                                    CustomSelect {
                                        options: lang_options,
                                        value: cur_settings.language.clone(),
                                        dark: dark,
                                        is_rtl: is_rtl,
                                        disabled: !has_model_ready,
                                        placeholder: s.rec_lang_placeholder.to_string(),
                                        empty_label: s.no_options.to_string(),
                                        on_change: {
                                            let mut apply = apply_settings.clone();
                                            move |val: String| {
                                                let mut next = settings.read().clone();
                                                next.language = val;
                                                apply(next);
                                            }
                                        },
                                    }
                                    p { class: "text-xs {subtle_txt}", "{s.rec_lang_hint}" }
                                }

                                div { class: "grid grid-cols-1 md:grid-cols-2 gap-4",
                                    div { class: "space-y-1.5",
                                        label { class: "block text-xs font-medium", "{s.beam_label}" }
                                        CustomSelect {
                                            options: beam_options,
                                            value: cur_settings.beam_size.to_string(),
                                            dark: dark,
                                            is_rtl: is_rtl,
                                            placeholder: s.select_placeholder.to_string(),
                                            empty_label: s.no_options.to_string(),
                                            on_change: {
                                                let mut apply = apply_settings.clone();
                                                move |val: String| {
                                                    if let Ok(b) = val.parse::<usize>() {
                                                        let mut next = settings.read().clone();
                                                        next.beam_size = b.clamp(1, 8);
                                                        apply(next);
                                                    }
                                                }
                                            },
                                        }
                                    }

                                    div { class: "space-y-1.5",
                                        div { class: "flex items-center justify-between text-xs",
                                            label { class: "font-medium", "{s.threads_label}" }
                                            span { class: "font-mono tabular-nums text-teal-400 font-medium",
                                                "{cur_settings.threads} {s.threads_unit}"
                                            }
                                        }
                                        input {
                                            dir: "ltr",
                                            r#type: "range",
                                            min: "1",
                                            max: "12",
                                            step: "1",
                                            class: "w-full accent-teal-500 cursor-pointer mt-2",
                                            value: "{cur_settings.threads}",
                                            oninput: {
                                                let mut apply = apply_settings.clone();
                                                move |ev| {
                                                    if let Ok(t) = ev.value().parse::<usize>() {
                                                        let mut next = settings.read().clone();
                                                        next.threads = t.clamp(1, 16);
                                                        apply(next);
                                                    }
                                                }
                                            },
                                        }
                                    }
                                }

                                label { class: "flex items-center justify-between rounded-lg border {divider_cls} p-3 cursor-pointer",
                                    div {
                                        div { class: "text-xs font-medium", "{s.low_cpu_title}" }
                                        div { class: "text-xs {muted_txt}", "{s.low_cpu_desc}" }
                                    }
                                    input {
                                        r#type: "checkbox",
                                        class: "h-4 w-4 accent-teal-500 cursor-pointer",
                                        checked: cur_settings.low_cpu,
                                        onchange: {
                                            let mut apply = apply_settings.clone();
                                            move |ev| {
                                                let mut next = settings.read().clone();
                                                next.low_cpu = ev.checked();
                                                apply(next);
                                            }
                                        },
                                    }
                                }
                            }
                        }

                    },

                    NavTab::Obs => rsx! {
                        // OBS Studio Subtitles Server (local HTTP + SSE for Browser Source)
                        div { class: "{panel_cls}",
                            div { class: "flex flex-wrap items-start justify-between gap-3 mb-4",
                                div {
                                    h2 { class: "text-base font-semibold", "{s.obs_title}" }
                                    p { class: "text-xs {muted_txt} mt-0.5", "{s.obs_enable_desc}" }
                                }
                                span {
                                    class: if obs_enabled_effective && obs_status.running {
                                        "rounded-md bg-teal-500/15 px-2.5 py-1 text-[11px] font-medium text-teal-400"
                                    } else if obs_enabled_effective {
                                        "rounded-md bg-amber-500/15 px-2.5 py-1 text-[11px] font-medium text-amber-400"
                                    } else {
                                        "rounded-md bg-zinc-800 px-2.5 py-1 text-[11px] font-medium text-zinc-400"
                                    },
                                    if obs_enabled_effective && obs_status.running {
                                        "ON — 127.0.0.1:{cur_settings.obs_port}"
                                    } else if obs_enabled_effective {
                                        "{s.obs_status_starting}"
                                    } else {
                                        "{s.obs_status_off}"
                                    }
                                }
                            }

                            div { class: "space-y-4",
                                label { class: "flex items-center justify-between gap-3 rounded-lg border {divider_cls} p-3 cursor-pointer",
                                    div {
                                        div { class: "text-xs font-medium", "{s.obs_enable_title}" }
                                        div {
                                            class: if obs_status.error.is_some() && obs_enabled_effective {
                                                "text-xs text-rose-400 break-all select-text"
                                            } else {
                                                "text-xs {muted_txt}"
                                            },
                                            if !obs_enabled_effective {
                                                "{s.obs_status_off}"
                                            } else if let Some(err) = obs_status.error.clone() {
                                                "{err}"
                                            } else if obs_status.running {
                                                "ON — 127.0.0.1:{cur_settings.obs_port}"
                                            } else {
                                                "{s.obs_status_starting}"
                                            }
                                        }
                                    }
                                    input {
                                        r#type: "checkbox",
                                        class: "h-4 w-4 accent-teal-500 cursor-pointer",
                                        checked: obs_enabled_effective,
                                        onchange: {
                                            let mut apply = apply_settings.clone();
                                            move |ev| {
                                                let mut next = settings.read().clone();
                                                next.obs_enabled = ev.checked();
                                                if !ev.checked()
                                                    && next.work_mode.publishes_obs()
                                                {
                                                    next.work_mode = WorkMode::Dictation;
                                                }
                                                apply(next);
                                            }
                                        },
                                    }
                                }

                                div { class: "grid grid-cols-1 md:grid-cols-2 gap-4",
                                    div { class: "space-y-1.5",
                                        label { class: "block text-xs font-medium", "{s.obs_port_label}" }
                                        input {
                                            r#type: "number",
                                            min: "1024",
                                            max: "65535",
                                            step: "1",
                                            dir: "ltr",
                                            class: "{input_cls} font-mono text-xs",
                                            value: "{cur_settings.obs_port}",
                                            onchange: {
                                                let mut apply = apply_settings.clone();
                                                move |ev| {
                                                    if let Ok(port) = ev.value().trim().parse::<u16>() {
                                                        let mut next = settings.read().clone();
                                                        let port = port.clamp(1024, 65535);
                                                        if next.obs_port != port {
                                                            next.obs_port = port;
                                                            apply(next);
                                                        }
                                                    }
                                                }
                                            },
                                        }
                                    }
                                    div { class: "space-y-1.5",
                                        label { class: "block text-xs font-medium", "{s.obs_url_label}" }
                                        div {
                                            dir: "ltr",
                                            class: "rounded-lg border {divider_cls} px-3 py-2 font-mono text-xs select-text truncate",
                                            "http://127.0.0.1:{cur_settings.obs_port}/"
                                        }
                                    }
                                }

                                p { class: "text-xs {subtle_txt}", "{s.obs_hint}" }
                            }
                        }
                    },

                    NavTab::Themes => rsx! {
                        div { class: "{panel_cls}",
                            h2 { class: "text-base font-semibold", "{s.themes_title}" }
                            p { class: "text-xs {muted_txt} mt-0.5", "{s.themes_desc}" }

                            div { class: "grid grid-cols-1 md:grid-cols-2 gap-4 mt-5",
                                for picked in Theme::ALL {
                                    {
                                        let active = theme == picked;
                                        let pv = theme_preview(picked);
                                        rsx! {
                                            button {
                                                key: "{picked.css_class()}",
                                                r#type: "button",
                                                class: if active {
                                                    "text-left rounded-xl border-2 border-teal-500 bg-teal-500/5 p-3.5 space-y-3 cursor-pointer transition-colors"
                                                } else {
                                                    "text-left rounded-xl border {divider_cls} hover:border-teal-500/60 p-3.5 space-y-3 cursor-pointer transition-colors"
                                                },
                                                onclick: {
                                                    let mut apply = apply_settings.clone();
                                                    move |_| {
                                                        let mut next = settings.read().clone();
                                                        next.theme = picked;
                                                        next.dark_mode = picked.is_dark();
                                                        apply(next);
                                                    }
                                                },
                                                div {
                                                    class: "h-28 rounded-lg border overflow-hidden flex",
                                                    style: "background: {pv.bg}; border-color: {pv.border};",
                                                    div {
                                                        class: "w-20 shrink-0 p-2.5 space-y-2",
                                                        style: "background: {pv.panel}; border-right: 1px solid {pv.border};",
                                                        div { class: "h-1.5 w-10 rounded-full", style: "background: {pv.accent};" }
                                                        div { class: "h-1.5 w-12 rounded-full", style: "background: {pv.muted}; opacity: 0.7;" }
                                                        div { class: "h-1.5 w-9 rounded-full", style: "background: {pv.muted}; opacity: 0.45;" }
                                                        div { class: "h-1.5 w-11 rounded-full", style: "background: {pv.muted}; opacity: 0.45;" }
                                                    }
                                                    div {
                                                        class: "flex-1 p-3 space-y-2.5",
                                                        div { class: "h-2 w-2/3 rounded-full", style: "background: {pv.text}; opacity: 0.9;" }
                                                        div { class: "h-1.5 w-full rounded-full", style: "background: {pv.muted}; opacity: 0.6;" }
                                                        div { class: "h-1.5 w-5/6 rounded-full", style: "background: {pv.muted}; opacity: 0.45;" }
                                                        div { class: "flex gap-1.5 pt-1",
                                                            span { class: "h-4 w-4 rounded-full", style: "background: {pv.accent};" }
                                                            span { class: "h-4 w-4 rounded-md", style: "background: {pv.accent}; opacity: 0.55;" }
                                                            span { class: "h-4 w-4 rounded-md", style: "background: {pv.panel}; border: 1px solid {pv.border};" }
                                                        }
                                                    }
                                                }
                                                div { class: "flex items-center justify-between gap-2",
                                                    div {
                                                        div { class: "text-sm font-semibold", "{picked.label(ui_lang)}" }
                                                        div { class: "text-xs {muted_txt} mt-0.5", "{picked.description(ui_lang)}" }
                                                    }
                                                    if active {
                                                        span { class: "shrink-0 rounded-md bg-teal-500/15 px-2 py-1 text-[11px] font-medium text-teal-400",
                                                            "✓ {s.theme_active}"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },

                    NavTab::WritingAndTray => rsx! {
                        div { class: "{panel_cls}",
                            h2 { class: "text-base font-semibold mb-0.5", "{s.writing_title}" }
                            p { class: "text-xs {muted_txt} mb-5", "{s.writing_desc}" }

                            div { class: "space-y-4",
                                div { class: "space-y-1.5",
                                    label { class: "block text-xs font-medium", "{s.work_mode_label}" }
                                    CustomSelect {
                                        options: work_mode_options,
                                        value: work_mode_id(cur_settings.work_mode).to_string(),
                                        dark: dark,
                                        is_rtl: is_rtl,
                                        placeholder: s.select_placeholder.to_string(),
                                        empty_label: s.no_options.to_string(),
                                        on_change: {
                                            let mut apply = apply_settings.clone();
                                            move |val: String| {
                                                let mut next = settings.read().clone();
                                                next.work_mode = match val.as_str() {
                                                    "obs" => WorkMode::Obs,
                                                    "both" => WorkMode::Both,
                                                    _ => WorkMode::Dictation,
                                                };
                                                if next.work_mode.publishes_obs() {
                                                    next.obs_enabled = true;
                                                }
                                                apply(next);
                                            }
                                        },
                                    }
                                    div { class: "text-[11px] leading-relaxed {muted_txt}",
                                        "{cur_settings.work_mode.description(ui_lang)}"
                                    }
                                }

                                div { class: "space-y-1.5",
                                    label { class: "block text-xs font-medium", "{s.typing_mode_label}" }
                                    CustomSelect {
                                        options: typing_mode_options,
                                        value: match cur_settings.typing_mode {
                                            TypingMode::CommittedPhrases => "commit".to_string(),
                                            TypingMode::LiveStreaming => "live".to_string(),
                                        },
                                        dark: dark,
                                        is_rtl: is_rtl,
                                        placeholder: s.select_placeholder.to_string(),
                                        empty_label: s.no_options.to_string(),
                                        on_change: {
                                            let mut apply = apply_settings.clone();
                                            move |val: String| {
                                                let mut next = settings.read().clone();
                                                next.typing_mode = if val == "live" {
                                                    TypingMode::LiveStreaming
                                                } else {
                                                    TypingMode::CommittedPhrases
                                                };
                                                apply(next);
                                            }
                                        },
                                    }
                                }

                                div { class: "space-y-1.5",
                                    label { class: "block text-xs font-medium", "{s.injection_label}" }
                                    CustomSelect {
                                        options: injection_options,
                                        value: match cur_settings.injection_method {
                                            InjectionMethod::UnicodeKeysym => "keysym".to_string(),
                                            InjectionMethod::ClipboardPaste => "paste".to_string(),
                                            InjectionMethod::ClipboardOnly => "clipboard".to_string(),
                                        },
                                        dark: dark,
                                        is_rtl: is_rtl,
                                        placeholder: s.select_placeholder.to_string(),
                                        empty_label: s.no_options.to_string(),
                                        on_change: {
                                            let mut apply = apply_settings.clone();
                                            move |val: String| {
                                                let mut next = settings.read().clone();
                                                next.injection_method = match val.as_str() {
                                                    "paste" => InjectionMethod::ClipboardPaste,
                                                    "clipboard" => InjectionMethod::ClipboardOnly,
                                                    _ => InjectionMethod::UnicodeKeysym,
                                                };
                                                apply(next);
                                            }
                                        },
                                    }
                                }

                                div { class: "space-y-1.5",
                                    div { class: "flex items-center justify-between text-xs",
                                        label { class: "font-medium", "{s.delay_label}" }
                                        span { dir: "ltr", class: "font-mono tabular-nums text-teal-400 font-medium",
                                            "{cur_settings.keystroke_delay_ms} ms"
                                        }
                                    }
                                    input {
                                        dir: "ltr",
                                        r#type: "range",
                                        min: "2",
                                        max: "25",
                                        step: "1",
                                        class: "w-full accent-teal-500 cursor-pointer",
                                        value: "{cur_settings.keystroke_delay_ms}",
                                        oninput: {
                                            let mut apply = apply_settings.clone();
                                            move |ev| {
                                                if let Ok(ms) = ev.value().parse::<u64>() {
                                                    let mut next = settings.read().clone();
                                                    next.keystroke_delay_ms = ms.clamp(2, 30);
                                                    apply(next);
                                                }
                                            }
                                        },
                                    }
                                }

                                div { class: "grid grid-cols-1 md:grid-cols-2 gap-2.5 pt-1",
                                    label { class: "flex items-center justify-between gap-3 rounded-lg border {divider_cls} p-3 cursor-pointer",
                                        div {
                                            div { class: "text-xs font-medium", "{s.opt_close_tray_title}" }
                                            div { class: "text-[11px] {muted_txt}", "{s.opt_close_tray_desc}" }
                                        }
                                        input {
                                            r#type: "checkbox",
                                            class: "h-4 w-4 accent-teal-500 cursor-pointer",
                                            checked: cur_settings.close_to_tray,
                                            onchange: {
                                                let mut apply = apply_settings.clone();
                                                move |ev| {
                                                    let mut next = settings.read().clone();
                                                    next.close_to_tray = ev.checked();
                                                    apply(next);
                                                }
                                            }
                                        }
                                    }

                                    label { class: "flex items-center justify-between gap-3 rounded-lg border {divider_cls} p-3 cursor-pointer",
                                        div {
                                            div { class: "text-xs font-medium", "{s.opt_hide_start_title}" }
                                            div { class: "text-[11px] {muted_txt}", "{s.opt_hide_start_desc}" }
                                        }
                                        input {
                                            r#type: "checkbox",
                                            class: "h-4 w-4 accent-teal-500 cursor-pointer",
                                            checked: cur_settings.hide_on_start_writing,
                                            onchange: {
                                                let mut apply = apply_settings.clone();
                                                move |ev| {
                                                    let mut next = settings.read().clone();
                                                    next.hide_on_start_writing = ev.checked();
                                                    apply(next);
                                                }
                                            }
                                        }
                                    }

                                    label { class: "flex items-center justify-between gap-3 rounded-lg border {divider_cls} p-3 cursor-pointer",
                                        div {
                                            div { class: "text-xs font-medium", "{s.opt_trailing_space_title}" }
                                            div { class: "text-[11px] {muted_txt}", "{s.opt_trailing_space_desc}" }
                                        }
                                        input {
                                            r#type: "checkbox",
                                            class: "h-4 w-4 accent-teal-500 cursor-pointer",
                                            checked: cur_settings.trailing_space,
                                            onchange: {
                                                let mut apply = apply_settings.clone();
                                                move |ev| {
                                                    let mut next = settings.read().clone();
                                                    next.trailing_space = ev.checked();
                                                    apply(next);
                                                }
                                            }
                                        }
                                    }

                                    label { class: "flex items-center justify-between gap-3 rounded-lg border {divider_cls} p-3 cursor-pointer",
                                        div {
                                            div { class: "text-xs font-medium", "{s.opt_strip_period_title}" }
                                            div { class: "text-[11px] {muted_txt}", "{s.opt_strip_period_desc}" }
                                        }
                                        input {
                                            r#type: "checkbox",
                                            class: "h-4 w-4 accent-teal-500 cursor-pointer",
                                            checked: cur_settings.strip_trailing_period,
                                            onchange: {
                                                let mut apply = apply_settings.clone();
                                                move |ev| {
                                                    let mut next = settings.read().clone();
                                                    next.strip_trailing_period = ev.checked();
                                                    apply(next);
                                                }
                                            }
                                        }
                                    }

                                    label { class: "flex items-center justify-between gap-3 rounded-lg border {divider_cls} p-3 cursor-pointer",
                                        div {
                                            div { class: "text-xs font-medium", "{s.opt_start_min_title}" }
                                            div { class: "text-[11px] {muted_txt}", "{s.opt_start_min_desc}" }
                                        }
                                        input {
                                            r#type: "checkbox",
                                            class: "h-4 w-4 accent-teal-500 cursor-pointer",
                                            checked: cur_settings.start_minimized,
                                            onchange: {
                                                let mut apply = apply_settings.clone();
                                                move |ev| {
                                                    let mut next = settings.read().clone();
                                                    next.start_minimized = ev.checked();
                                                    apply(next);
                                                }
                                            }
                                        }
                                    }

                                    label { class: "flex items-center justify-between gap-3 rounded-lg border {divider_cls} p-3 cursor-pointer",
                                        div {
                                            div { class: "text-xs font-medium", "{s.opt_hotkey_title}" }
                                            div { class: "text-[11px] {muted_txt}", "{s.opt_hotkey_desc}" }
                                        }
                                        input {
                                            r#type: "checkbox",
                                            class: "h-4 w-4 accent-teal-500 cursor-pointer",
                                            checked: cur_settings.global_hotkey_enabled,
                                            onchange: {
                                                let mut apply = apply_settings.clone();
                                                move |ev| {
                                                    let mut next = settings.read().clone();
                                                    next.global_hotkey_enabled = ev.checked();
                                                    apply(next);
                                                }
                                            }
                                        }
                                    }
                                }

                                if is_wayland {
                                    div {
                                        class: if dark {
                                            "rounded-lg border border-amber-500/35 bg-amber-500/5 p-3.5 space-y-2.5"
                                        } else {
                                            "rounded-lg border border-amber-300 bg-amber-50/70 p-3.5 space-y-2.5"
                                        },
                                        div { class: "flex flex-wrap items-center justify-between gap-2",
                                            div { class: "text-xs font-medium text-amber-400", "{s.wayland_hotkey_title}" }
                                            button {
                                                r#type: "button",
                                                class: "{btn_secondary}",
                                                onclick: move |_| {
                                                    if let Ok(mut cb) = arboard::Clipboard::new()
                                                        && cb.set_text("tinyasr-gui-dictate --toggle").is_ok()
                                                    {
                                                        let l = settings.read().ui_lang;
                                                        toast_msg.set(Some(tr(l).toast_cmd_copied.to_string()));
                                                    }
                                                },
                                                "{s.wayland_copy_cmd}"
                                            }
                                        }
                                        p { class: "text-xs leading-relaxed {muted_txt}", "{s.wayland_hotkey_desc}" }
                                        div {
                                            dir: "ltr",
                                            class: if dark {
                                                "rounded-md border border-zinc-800 bg-zinc-950 p-2.5 font-mono text-[11px] text-zinc-300 space-y-1 select-text"
                                            } else {
                                                "rounded-md border border-zinc-200 bg-white p-2.5 font-mono text-[11px] text-zinc-700 space-y-1 select-text"
                                            },
                                            div { "niri:     F9 {{ spawn \"tinyasr-gui-dictate\" \"--toggle\"; }}" }
                                            div { "Hyprland: bind = , F9, exec, tinyasr-gui-dictate --toggle" }
                                            div { "Sway:     bindsym F9 exec tinyasr-gui-dictate --toggle" }
                                        }
                                    }
                                } else if cur_settings.global_hotkey_enabled {
                                    div { class: "space-y-1.5 pt-1",
                                        label { class: "block text-xs font-medium", "{s.hotkey_select_label}" }
                                        CustomSelect {
                                            options: hotkey_options,
                                            value: cur_settings.global_hotkey.clone(),
                                            dark: dark,
                                            is_rtl: is_rtl,
                                            placeholder: s.select_placeholder.to_string(),
                                            empty_label: s.no_options.to_string(),
                                            on_change: {
                                                let mut apply = apply_settings.clone();
                                                move |val: String| {
                                                    let mut next = settings.read().clone();
                                                    next.global_hotkey = val;
                                                    apply(next);
                                                }
                                            },
                                        }
                                        if let Some(hk_err) = hotkey_reg_error() {
                                            div { class: "rounded-lg border border-red-500/40 bg-red-500/10 px-3 py-2 text-xs text-red-400 select-text",
                                                "{s.hotkey_error_prefix} {hk_err}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },

                    NavTab::About => rsx! {
                        div { class: "{panel_cls}",
                            div { class: "flex flex-wrap items-center gap-3.5 pb-4 border-b {divider_cls}",
                                div {
                                    class: if dark {
                                        "h-11 w-11 rounded-xl border border-zinc-700 bg-zinc-800 flex items-center justify-center text-teal-400"
                                    } else {
                                        "h-11 w-11 rounded-xl border border-zinc-200 bg-zinc-100 flex items-center justify-center text-teal-700"
                                    },
                                    IconMic { class: "w-5 h-5".to_string() }
                                }
                                div { class: "space-y-0.5",
                                    div { class: "flex items-center gap-2.5",
                                        h2 { class: "text-base font-semibold tracking-tight", "{s.app_name}" }
                                        span { dir: "ltr", class: "rounded bg-teal-500/15 px-2 py-0.5 text-[11px] font-mono text-teal-400",
                                            "v{env!(\"CARGO_PKG_VERSION\")} · tinyasr v{tinyasr::version()}"
                                        }
                                    }
                                    p { class: "text-xs {muted_txt}", "{s.about_tagline}" }
                                }
                            }

                            p { class: "mt-4 text-xs leading-relaxed {muted_txt}", "{s.about_body}" }

                            // Software Updates Control Row
                            div { class: "mt-4 pt-4 border-t {divider_cls} flex flex-wrap items-center justify-between gap-3",
                                label { class: "flex items-center gap-2.5 cursor-pointer",
                                    input {
                                        r#type: "checkbox",
                                        class: "h-4 w-4 accent-teal-500 cursor-pointer",
                                        checked: cur_settings.auto_check_updates,
                                        onchange: {
                                            let mut apply = apply_settings.clone();
                                            move |ev| {
                                                let mut next = settings.read().clone();
                                                next.auto_check_updates = ev.checked();
                                                apply(next);
                                            }
                                        }
                                    }
                                    div {
                                        div { class: "text-xs font-medium", "{s.update_auto_check_title}" }
                                        div { class: "text-[11px] {muted_txt}", "{s.update_auto_check_desc}" }
                                    }
                                }
                                div { class: "flex items-center gap-2.5",
                                    if update_up_to_date() {
                                        span { class: "text-xs text-teal-400 font-medium", "{s.update_up_to_date}" }
                                    }
                                    button {
                                        r#type: "button",
                                        disabled: update_checking() || update_progress.read().is_some(),
                                        class: "{btn_secondary}",
                                        onclick: trigger_update_check,
                                        if update_checking() { "{s.update_checking}" } else { "{s.update_check_btn}" }
                                    }
                                }
                            }
                        }

                        div { class: "grid grid-cols-1 md:grid-cols-2 gap-4",
                            div { class: "{panel_cls} flex flex-col justify-between gap-4",
                                div { class: "space-y-1",
                                    div { class: "text-xs font-medium text-teal-500", "{s.author_role}" }
                                    h3 { class: "text-base font-semibold", "Hr-ArshA" }
                                    p { class: "text-xs leading-relaxed {muted_txt}", "{s.author_desc}" }
                                }
                                a {
                                    href: "https://github.com/Hr-ArshA",
                                    dir: "ltr",
                                    class: "{btn_secondary} w-full",
                                    "github.com/Hr-ArshA ↗"
                                }
                            }

                            div { class: "{panel_cls} flex flex-col justify-between gap-4",
                                div { class: "space-y-1",
                                    div { class: "text-xs font-medium text-teal-500", "{s.engine_role}" }
                                    h3 { class: "text-base font-semibold", "dkaraush / tinyasr" }
                                    p { class: "text-xs leading-relaxed {muted_txt}", "{s.engine_desc}" }
                                }
                                a {
                                    href: "https://github.com/dkaraush/tinyasr",
                                    dir: "ltr",
                                    class: "{btn_secondary} w-full",
                                    "github.com/dkaraush/tinyasr ↗"
                                }
                            }
                        }

                        div { class: "{panel_cls}",
                            h3 { class: "text-xs font-medium {muted_txt} mb-3", "{s.stack_title}" }
                            div { class: "grid grid-cols-1 md:grid-cols-2 gap-2.5 text-xs",
                                div { class: "rounded-lg border {divider_cls} p-3",
                                    div { class: "font-medium", "{s.stack_gui_title}" }
                                    div { class: "{muted_txt} mt-0.5", "{s.stack_gui_desc}" }
                                }
                                div { class: "rounded-lg border {divider_cls} p-3",
                                    div { class: "font-medium", "{s.stack_audio_title}" }
                                    div { class: "{muted_txt} mt-0.5", "{s.stack_audio_desc}" }
                                }
                                div { class: "rounded-lg border {divider_cls} p-3 md:col-span-2",
                                    div { class: "font-medium", "{s.stack_license_title}" }
                                    div { class: "{muted_txt} mt-0.5", "{s.stack_license_desc}" }
                                }
                            }
                        }
                    },
                }
            }

            // Post-Update / Release Notes Pop-up Modal
            if let Some(cl) = changelog_modal() {
                div {
                    class: "fixed inset-0 z-50 bg-black/60 flex items-center justify-center p-5",
                    onclick: move |_| changelog_modal.set(None),
                    div {
                        class: if dark {
                            "w-full max-w-xl max-h-[82vh] flex flex-col rounded-xl border border-zinc-800 bg-zinc-900 text-zinc-100 shadow-2xl overflow-hidden"
                        } else {
                            "w-full max-w-xl max-h-[82vh] flex flex-col rounded-xl border border-zinc-200 bg-white text-zinc-900 shadow-2xl overflow-hidden"
                        },
                        onclick: move |ev| ev.stop_propagation(),

                        // Modal Header
                        div { class: "px-5 py-4 border-b {divider_cls} flex items-center justify-between gap-3",
                            div { class: "space-y-0.5",
                                div { class: "flex items-center gap-2",
                                    h2 { class: "text-base font-semibold tracking-tight", "{s.changelog_modal_title}" }
                                    span { dir: "ltr", class: "rounded bg-teal-500/15 px-2 py-0.5 font-mono text-xs text-teal-400",
                                        "v{cl.version}"
                                    }
                                }
                                p { class: "text-xs {muted_txt}", "{s.changelog_modal_subtitle}" }
                            }
                            button {
                                r#type: "button",
                                class: "{btn_secondary}",
                                onclick: move |_| changelog_modal.set(None),
                                "{s.dismiss}"
                            }
                        }

                        // Scrollable Release Notes Body (supports mixed English & Persian RTL lines cleanly)
                        div { class: "flex-1 overflow-y-auto px-5 py-4 space-y-2 select-text text-xs leading-relaxed",
                            for (idx, line) in cl.notes.lines().enumerate() {
                                {
                                    let trimmed = line.trim();
                                    if trimmed.is_empty() {
                                        rsx! { div { key: "{idx}", class: "h-1" } }
                                    } else if let Some(h) = trimmed.strip_prefix("### ") {
                                        rsx! { h4 { key: "{idx}", dir: "auto", class: "text-xs font-semibold pt-2 text-teal-400", "{h}" } }
                                    } else if let Some(h) = trimmed.strip_prefix("## ") {
                                        rsx! { h3 { key: "{idx}", dir: "auto", class: "text-sm font-semibold pt-2 border-b {divider_cls} pb-1", "{h}" } }
                                    } else if let Some(h) = trimmed.strip_prefix("# ") {
                                        rsx! { h2 { key: "{idx}", dir: "auto", class: "text-sm font-bold pt-1", "{h}" } }
                                    } else if trimmed == "---" {
                                        rsx! { hr { key: "{idx}", class: "my-2 border-t {divider_cls}" } }
                                    } else if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
                                        rsx! {
                                            div { key: "{idx}", dir: "auto", class: "flex items-start gap-2 {muted_txt}",
                                                span { class: "text-teal-500 mt-0.5", "•" }
                                                span { "{item}" }
                                            }
                                        }
                                    } else {
                                        rsx! { p { key: "{idx}", dir: "auto", class: "{muted_txt}", "{trimmed}" } }
                                    }
                                }
                            }
                        }

                        // Modal Footer
                        div { class: "px-5 py-3.5 border-t {divider_cls} flex items-center justify-between gap-3",
                            a {
                                href: "{cl.release_url}",
                                dir: "ltr",
                                class: "{btn_secondary}",
                                "{s.changelog_modal_github}"
                            }
                            button {
                                r#type: "button",
                                class: "rounded-lg bg-teal-600 hover:bg-teal-500 px-4 py-2 text-xs font-medium text-white cursor-pointer transition-colors duration-150",
                                onclick: move |_| changelog_modal.set(None),
                                "{s.changelog_modal_close}"
                            }
                        }
                    }
                }
            }
        }
    }
}
