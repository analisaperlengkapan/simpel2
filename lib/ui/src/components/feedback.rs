//! Feedback components: Toast, Modal, Alert, Loading

use crate::components::icon::AppIcon;
use crate::core::types::{AlertVariant, ToastType};
use leptos::prelude::*;
use phosphor_leptos::{CHECK_CIRCLE, CIRCLE_NOTCH, INFO, IconData, WARNING, WARNING_CIRCLE, X};

/// Ikon dan kelas warnanya untuk satu jenis pemberitahuan.
fn ikon_toast(jenis: ToastType) -> (IconData, &'static str) {
    match jenis {
        ToastType::Success => (CHECK_CIRCLE, "text-success-400"),
        ToastType::Error => (WARNING_CIRCLE, "text-danger-400"),
        ToastType::Warning => (WARNING, "text-warning-400"),
        ToastType::Info => (INFO, "text-info-400"),
    }
}

// ============================================================================
// TOAST COMPONENT
// ============================================================================

#[component]
pub fn Toast(
    #[prop(into)] message: String,
    #[prop(default = ToastType::Info)] toast_type: ToastType,
    #[prop(default = true)] show: bool,
    #[prop(optional)] on_close: Option<Box<dyn Fn()>>,
) -> impl IntoView {
    let handle_close = move |_| {
        if let Some(ref callback) = on_close {
            callback();
        }
    };

    let (ikon, kelas_ikon) = ikon_toast(toast_type);

    view! {
        <div class=format!(
            "menu-melayang fixed right-4 top-4 z-toast w-full max-w-sm p-4 transition-opacity {}",
            if show { "opacity-100" } else { "pointer-events-none opacity-0" },
        )>
            <div class="flex items-start">
                <div class="mt-0.5 shrink-0">
                    <span class=format!("inline-flex {kelas_ikon}")>
                        <AppIcon icon=ikon size=18 />
                    </span>
                </div>
                <div class="ml-3 flex-1">
                    <p class="text-sm font-medium text-slate-50">{message}</p>
                </div>
                <div class="ml-4 flex-shrink-0 flex">
                    <button
                        type="button"
                        class="tombol tombol-hantu tombol-ikon tombol-kecil"
                        on:click=handle_close
                    >
                        <span class="sr-only">"Tutup"</span>
                        <AppIcon icon=X />
                    </button>
                </div>
            </div>
        </div>
    }
}

// ============================================================================
// MODAL COMPONENT
// ============================================================================

#[component]
pub fn Modal(
    #[prop(into)] title: String,
    #[prop(default = true)] show: bool,
    #[prop(default = true)] show_close: bool,
    #[prop(optional, into)] width: Option<String>,
    #[prop(optional)] on_close: Option<Box<dyn Fn()>>,
    children: Children,
) -> impl IntoView {
    use std::rc::Rc;

    let width = width.unwrap_or_else(|| "max-w-lg".to_string());
    let on_close = Rc::new(on_close);

    let handle_close = {
        let on_close = Rc::clone(&on_close);
        move |_| {
            if let Some(ref callback) = *on_close {
                callback();
            }
        }
    };

    let handle_backdrop_click = {
        let on_close = Rc::clone(&on_close);
        move |_| {
            if let Some(ref callback) = *on_close {
                callback();
            }
        }
    };

    view! {
        <div class=format!(
            "fixed inset-0 z-modal overflow-y-auto transition-opacity {}",
            if show { "opacity-100 pointer-events-auto" } else { "opacity-0 pointer-events-none" },
        )>
            // Backdrop
            <div
                class="fixed inset-0 bg-navy-950/55"
                on:click=handle_backdrop_click
            ></div>

            // Modal content
            <div class="flex min-h-full items-center justify-center p-4">
                <div class=format!(
                    "dialog relative !p-0 {}",
                    width,
                )>
                    // Header
                    <div class="flex items-center justify-between border-b border-garis px-5 py-3">
                        <h3 class="text-lg font-semibold text-slate-50">
                            {title}
                        </h3>
                        {show_close
                            .then(|| {
                                view! {
                                    <button
                                        type="button"
                                        class="tombol tombol-hantu tombol-ikon"
                                        on:click=handle_close
                                    >
                                        <span class="sr-only">"Tutup"</span>
                                        <AppIcon icon=X />
                                    </button>
                                }
                            })}
                    </div>

                    // Body
                    <div class="p-5">{children()}</div>
                </div>
            </div>
        </div>
    }
}

// ============================================================================
// ALERT COMPONENT
// ============================================================================

#[component]
pub fn Alert(
    #[prop(into)] message: String,
    #[prop(default = AlertVariant::Info)] variant: AlertVariant,
    #[prop(optional, into)] title: Option<String>,
    #[prop(default = true)] dismissible: bool,
    #[prop(default = true)] show: bool,
    #[prop(optional)] on_dismiss: Option<Box<dyn Fn()>>,
) -> impl IntoView {
    let handle_dismiss = move |_| {
        if let Some(ref callback) = on_dismiss {
            callback();
        }
    };

    let kelas = match variant {
        AlertVariant::Info => "pesan-info",
        AlertVariant::Success => "pesan-baik",
        AlertVariant::Warning => "pesan-awas",
        AlertVariant::Error => "pesan-bahaya",
    };

    view! {
        <div class=format!("pesan {kelas}") class:hidden=!show>
            <div class="flex">
                <div class="flex-1">
                    {title.map(|t| view! { <h3 class="text-sm font-medium mb-1">{t}</h3> })}
                    <p class="text-sm">{message}</p>
                </div>
                {dismissible
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                class="ml-3 inline-flex shrink-0"
                                on:click=handle_dismiss
                            >
                                <span class="sr-only">"Tutup"</span>
                                <AppIcon icon=X />
                            </button>
                        }
                    })}
            </div>
        </div>
    }
}

// ============================================================================
// LOADING SPINNER
// ============================================================================

#[component]
pub fn Loading(
    #[prop(optional, into)] class: Option<String>,
    #[prop(optional, into)] text: Option<String>,
    #[prop(default = "md".to_string(), into)] size: String,
) -> impl IntoView {
    let class = class.unwrap_or_default();
    let ukuran = match size.as_str() {
        "sm" => 16,
        "lg" => 40,
        _ => 28,
    };

    view! {
        <div class=format!("flex flex-col items-center justify-center {}", class)>
            <span class="inline-flex animate-spin text-slate-500">
                <AppIcon icon=CIRCLE_NOTCH size=ukuran />
            </span>
            {text
                .map(|t| {
                    view! { <p class="mt-2 text-sm text-slate-300">{t}</p> }
                })}
        </div>
    }
}

// ============================================================================
// PROGRESS BAR
// ============================================================================

#[component]
pub fn ProgressBar(
    #[prop(default = 0)] value: u32,
    #[prop(default = 100)] max: u32,
    #[prop(optional, into)] class: Option<String>,
    #[prop(default = false)] show_label: bool,
) -> impl IntoView {
    let class = class.unwrap_or_default();
    let percentage = ((value as f32 / max as f32) * 100.0).min(100.0);

    view! {
        <div class=format!(
            "w-full {}",
            class,
        )>
            {show_label
                .then(|| {
                    view! {
                        <div class="flex justify-between mb-1">
                            <span class="text-sm font-medium text-slate-200">
                                {format!("{}%", percentage as u32)}
                            </span>
                        </div>
                    }
                })} <div class="h-2 w-full rounded-sm bg-grafik-jalur">
                <div
                    class="h-full rounded-sm bg-grafik"
                    style=format!("width: {}%", percentage)
                ></div>
            </div>
        </div>
    }
}

// ============================================================================
// SKELETON LOADER
// ============================================================================

#[component]
pub fn Skeleton(
    #[prop(optional, into)] class: Option<String>,
    #[prop(default = "rectangle".to_string(), into)] variant: String,
    #[prop(optional, into)] width: Option<String>,
    #[prop(optional, into)] height: Option<String>,
) -> impl IntoView {
    let class = class.unwrap_or_default();

    let (base_class, style) = match variant.as_str() {
        "circle" => {
            let size = width.unwrap_or_else(|| "48px".to_string());
            ("rounded-full", format!("width: {}; height: {}", size, size))
        }
        "text" => {
            let h = height.unwrap_or_else(|| "1rem".to_string());
            let w = width.unwrap_or_else(|| "100%".to_string());
            ("rounded", format!("width: {}; height: {}", w, h))
        }
        _ => {
            let h = height.unwrap_or_else(|| "4rem".to_string());
            let w = width.unwrap_or_else(|| "100%".to_string());
            ("rounded-md", format!("width: {}; height: {}", w, h))
        }
    };

    view! {
        <div
            class=format!("bg-tinta/10 {base_class} {class}")
            style=style
            role="status"
            aria-label="Memuat"
        ></div>
    }
}

// ============================================================================
// NOTIFICATION/SNACKBAR COMPONENT
// ============================================================================

#[component]
pub fn Notification(
    #[prop(into)] message: String,
    #[prop(optional, into)] title: Option<String>,
    #[prop(default = ToastType::Info)] notification_type: ToastType,
    #[prop(default = true)] show: bool,
    #[prop(default = "top-right".to_string(), into)] position: String,
    #[prop(default = false)] auto_dismiss: bool,
    #[prop(default = 5000)] dismiss_after: u32,
    #[prop(optional)] on_close: Option<Box<dyn Fn()>>,
) -> impl IntoView {
    use std::rc::Rc;
    let on_close_rc = Rc::new(on_close);

    // Auto-dismiss logic
    if auto_dismiss && show {
        let on_close = Rc::clone(&on_close_rc);
        leptos::task::spawn_local(async move {
            gloo_timers::future::TimeoutFuture::new(dismiss_after).await;
            if let Some(ref callback) = *on_close {
                callback();
            }
        });
    }

    let position_class = match position.as_str() {
        "top-left" => "top-4 left-4",
        "top-center" => "top-4 left-1/2 -translate-x-1/2",
        "top-right" => "top-4 right-4",
        "bottom-left" => "bottom-4 left-4",
        "bottom-center" => "bottom-4 left-1/2 -translate-x-1/2",
        "bottom-right" => "bottom-4 right-4",
        _ => "top-4 right-4",
    };

    let handle_close = {
        let on_close = Rc::clone(&on_close_rc);
        move |_| {
            if let Some(ref callback) = *on_close {
                callback();
            }
        }
    };

    let (ikon, kelas_ikon) = ikon_toast(notification_type);

    view! {
        <div
            class=format!(
                "menu-melayang fixed {} z-toast w-full max-w-sm p-4 transition-opacity {}",
                position_class,
                if show { "opacity-100" } else { "pointer-events-none opacity-0" },
            )
            role="alert"
            aria-live="polite"
        >
            <div class="flex items-start">
                <div class="mt-0.5 shrink-0">
                    <span class=format!("inline-flex {kelas_ikon}")>
                        <AppIcon icon=ikon size=18 />
                    </span>
                </div>
                <div class="ml-3 flex-1">
                    {title
                        .map(|t| {
                            view! {
                                <h3 class="text-sm font-medium text-slate-50 mb-1">
                                    {t}
                                </h3>
                            }
                        })} <p class="text-sm text-slate-200">{message}</p>
                </div>
                <div class="ml-4 flex-shrink-0 flex">
                    <button
                        type="button"
                        class="tombol tombol-hantu tombol-ikon tombol-kecil"
                        on:click=handle_close
                        aria-label="Tutup pemberitahuan"
                    >
                        <AppIcon icon=X />
                    </button>
                </div>
            </div>
        </div>
    }
}

// ============================================================================
// SPINNER COMPONENT (Alternative to Loading)
// ============================================================================

#[component]
pub fn Spinner(
    #[prop(optional, into)] class: Option<String>,
    #[prop(default = "md".to_string(), into)] size: String,
    #[prop(optional, into)] color: Option<String>,
) -> impl IntoView {
    let class = class.unwrap_or_default();
    let ukuran = match size.as_str() {
        "sm" => 16,
        "lg" => 40,
        "xl" => 56,
        _ => 28,
    };
    let color_class = color.unwrap_or_else(|| "text-slate-500".to_string());

    view! {
        <span
            class=format!("inline-flex animate-spin {color_class} {class}")
            role="status"
            aria-label="Memuat"
        >
            <AppIcon icon=CIRCLE_NOTCH size=ukuran />
        </span>
    }
}
