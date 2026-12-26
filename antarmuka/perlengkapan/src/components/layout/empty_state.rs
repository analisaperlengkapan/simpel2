use leptos::prelude::*;
use lib_ui::components::icon::{AppIcon, icon_from_fa_class};

/// Empty state block with an icon, headline, helper message, and an
/// optional call-to-action. Every page that renders a list must mount this
/// when the list is empty — contract tests forbid `list.is_empty() { <></> }`
/// patterns that used to leave pages looking broken.
#[component]
pub fn EmptyState(
    #[prop(into)] title: String,
    #[prop(optional, into)] description: Option<String>,
    #[prop(default = "fas fa-inbox".to_string(), into)] icon: String,
    #[prop(optional)] action: Option<Children>,
) -> impl IntoView {
    view! {
        <div class="flex flex-col items-center justify-center rounded-xl border border-dashed border-garis-kuat px-6 py-12 text-center">
            <span class="text-slate-500">
                <AppIcon icon=icon_from_fa_class(&icon) size=24 />
            </span>
            <h3 class="mt-3 text-base font-semibold text-slate-50">{title}</h3>
            {description
                .map(|d| {
                    view! {
                        <p class="mt-1 max-w-md text-sm text-slate-400">{d}</p>
                    }
                })}
            {action
                .map(|a| {
                    view! {
                        <div class="mt-5 flex flex-wrap items-center justify-center gap-2">
                            {a()}
                        </div>
                    }
                })}
        </div>
    }
}
