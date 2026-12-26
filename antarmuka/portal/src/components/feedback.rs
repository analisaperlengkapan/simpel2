//! Shared feedback components for admin pages.

use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{CHECK_CIRCLE, CIRCLE_NOTCH, WARNING_CIRCLE};

#[component]
pub fn ErrorBanner(#[prop(into)] message: String) -> impl IntoView {
    view! {
        <div class="pesan pesan-bahaya mb-4" role="alert">
            <AppIcon icon=WARNING_CIRCLE />
            <span>{message}</span>
        </div>
    }
}

#[component]
pub fn SuccessBanner(#[prop(into)] message: String) -> impl IntoView {
    view! {
        <div class="pesan pesan-baik mb-4" role="status" aria-live="polite">
            <AppIcon icon=CHECK_CIRCLE />
            <span>{message}</span>
        </div>
    }
}

/// Tanda "sedang diproses" berputar, setinggi teks di sebelahnya.
#[component]
pub fn Pemutar() -> impl IntoView {
    view! {
        <span class="inline-flex animate-spin" aria-hidden="true">
            <AppIcon icon=CIRCLE_NOTCH />
        </span>
    }
}

#[component]
pub fn LoadingPanel(#[prop(optional, into)] message: String) -> impl IntoView {
    let text = if message.is_empty() {
        "Memuat data…".to_string()
    } else {
        message
    };

    view! {
        <div
            class="flex items-center justify-center gap-2.5 px-6 py-12 text-sm text-slate-400"
            role="status"
            aria-live="polite"
        >
            <Pemutar />
            {text}
        </div>
    }
}

#[component]
pub fn EmptyPanel(#[prop(into)] title: String, #[prop(into)] message: String) -> impl IntoView {
    view! {
        <div class="rounded-xl border border-dashed border-garis-kuat px-6 py-12 text-center">
            <p class="text-base font-semibold text-slate-50">{title}</p>
            <p class="mt-1 text-sm text-slate-400">{message}</p>
        </div>
    }
}

/// Satu angka dengan keterangannya, setara `StatCard` di Perlengkapan.
#[component]
pub fn AngkaRingkas(label: &'static str, #[prop(into)] value: String) -> impl IntoView {
    view! {
        <div class="kartu p-4">
            <p class="text-sm text-slate-400">{label}</p>
            <p class="mt-1 text-2xl font-semibold tabular-nums text-slate-50">{value}</p>
        </div>
    }
}

/// Satu baris label dan nilai di dalam `<dl class="kartu divide-y divide-garis text-sm">`.
#[component]
pub fn Rincian(label: &'static str, children: Children) -> impl IntoView {
    view! {
        <div class="grid gap-x-6 gap-y-0.5 px-4 py-3 text-sm sm:grid-cols-[14rem_1fr]">
            <dt class="text-slate-400">{label}</dt>
            <dd class="min-w-0 break-words text-slate-50">{children()}</dd>
        </div>
    }
}
