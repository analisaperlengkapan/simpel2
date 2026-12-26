use leptos::prelude::*;

/// A panel containing one logical group of content inside a page. Owns its
/// own header row so callers can declare a title/description/actions tuple
/// without re-declaring the surface treatment for each usage.
#[component]
pub fn SectionCard(
    #[prop(optional, into)] title: Option<String>,
    #[prop(optional, into)] description: Option<String>,
    #[prop(optional)] actions: Option<Children>,
    #[prop(default = false)] dense: bool,
    #[prop(optional, into)] class: Option<String>,
    children: Children,
) -> impl IntoView {
    let padding = if dense { "p-4" } else { "p-4 sm:p-5" };
    let extra = class.unwrap_or_default();
    let has_header = title.is_some() || description.is_some() || actions.is_some();

    view! {
        <section class=format!("kartu min-w-0 {padding} {extra}")>
            {has_header
                .then(|| {
                    view! {
                        <header class="mb-4 flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
                            <div class="min-w-0">
                                {title
                                    .map(|t| {
                                        view! {
                                            <h2 class="text-base font-semibold leading-6 text-slate-50">
                                                {t}
                                            </h2>
                                        }
                                    })}
                                {description
                                    .map(|d| {
                                        view! {
                                            <p class="mt-0.5 max-w-2xl text-sm text-slate-400">{d}</p>
                                        }
                                    })}
                            </div>
                            {actions
                                .map(|a| {
                                    view! {
                                        <div class="flex shrink-0 flex-wrap items-center gap-2">
                                            {a()}
                                        </div>
                                    }
                                })}
                        </header>
                    }
                })}
            {children()}
        </section>
    }
}
