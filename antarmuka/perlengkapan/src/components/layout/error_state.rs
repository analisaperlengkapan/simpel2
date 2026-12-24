use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{ARROW_CLOCKWISE, WARNING_CIRCLE};

use crate::api::AppError;

/// Error block for failed fetches. Takes an `AppError` directly so every
/// page surfaces the user-friendly Bahasa Indonesia message without
/// re-implementing the mapping.
#[component]
pub fn ErrorState(
    #[prop(into)] error: AppError,
    #[prop(optional, into)] title: Option<String>,
    #[prop(optional)] on_retry: Option<Box<dyn Fn()>>,
) -> impl IntoView {
    let headline = title.unwrap_or_else(|| "Gagal memuat data".to_string());
    let message = error.user_message();

    use std::rc::Rc;
    let on_retry_rc = Rc::new(on_retry);
    let handler = {
        let on_retry = Rc::clone(&on_retry_rc);
        move |_| {
            if let Some(ref f) = *on_retry {
                f();
            }
        }
    };
    let has_retry = on_retry_rc.is_some();

    view! {
        <div class="kartu flex items-start gap-3 p-5" role="alert">
            <span class="mt-0.5 shrink-0 text-danger-400">
                <AppIcon icon=WARNING_CIRCLE size=20 />
            </span>
            <div class="min-w-0">
                <h3 class="text-base font-semibold leading-6 text-slate-50">{headline}</h3>
                <p class="mt-1 text-sm text-slate-300">{message}</p>
                {has_retry
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                on:click=handler
                                class="tombol tombol-garis tombol-kecil mt-3"
                            >
                                <AppIcon icon=ARROW_CLOCKWISE />
                                "Coba lagi"
                            </button>
                        }
                    })}
            </div>
        </div>
    }
}
