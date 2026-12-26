use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::CIRCLE_NOTCH;

/// Loading placeholder used while an async resource is pending. Always
/// includes a message so the UI never looks frozen — unlike the old
/// patterns that rendered an empty `<div></div>` during `.flatten()` chains.
#[component]
pub fn LoadingState(
    #[prop(optional, into)] message: Option<String>,
    #[prop(default = false)] inline: bool,
) -> impl IntoView {
    let label = message.unwrap_or_else(|| "Memuat data…".to_string());
    let container_class = if inline {
        "flex items-center gap-2.5 py-3 text-sm text-slate-400"
    } else {
        "flex items-center justify-center gap-2.5 px-6 py-12 text-sm text-slate-400"
    };

    view! {
        <div class=container_class role="status" aria-live="polite">
            <span class="animate-spin text-lg">
                <AppIcon icon=CIRCLE_NOTCH />
            </span>
            <span>{label}</span>
        </div>
    }
}
