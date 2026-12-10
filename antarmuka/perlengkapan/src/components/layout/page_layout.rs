use leptos::prelude::*;
use leptos_router::components::A;
use lib_core::authz::Feature;
use lib_ui::components::icon::{AppIcon, icon_from_fa_class};
use phosphor_leptos::CARET_RIGHT;

use crate::components::feature_access::use_features;

#[derive(Clone, Debug)]
pub struct PageBreadcrumb {
    pub label: String,
    pub href: Option<String>,
    /// When set, the crumb is a link only if the caller has this feature;
    /// otherwise it renders as plain text. Prevents breadcrumbs from pointing
    /// at a page the route guard will refuse.
    pub required_feature: Option<Feature>,
}

impl PageBreadcrumb {
    pub fn new(label: impl Into<String>, href: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            href: Some(href.into()),
            required_feature: None,
        }
    }

    pub fn gated(label: impl Into<String>, href: impl Into<String>, feature: Feature) -> Self {
        Self {
            label: label.into(),
            href: Some(href.into()),
            required_feature: Some(feature),
        }
    }

    pub fn leaf(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            href: None,
            required_feature: None,
        }
    }
}

/// Top-level wrapper every page mounts inside. Provides the navy surface,
/// the standard heading row (title + description + actions), optional
/// breadcrumbs, and a scrollable content region that pages fill with
/// `SectionCard`s.
#[component]
pub fn PageLayout(
    #[prop(into)] title: String,
    #[prop(optional, into)] description: Option<String>,
    #[prop(optional, into)] icon: Option<String>,
    #[prop(default = vec![])] breadcrumbs: Vec<PageBreadcrumb>,
    #[prop(optional)] actions: Option<Children>,
    children: Children,
) -> impl IntoView {
    let has_breadcrumbs = !breadcrumbs.is_empty();
    let features = use_features();
    let breadcrumb_items = breadcrumbs
        .into_iter()
        .map(|crumb| {
            let label = crumb.label.clone();
            match crumb.href {
                Some(href) => {
                    let required = crumb.required_feature;
                    let href_for_link = href.clone();
                    let label_for_link = label.clone();
                    let label_for_text = label.clone();
                    view! {
                        <li class="flex items-center gap-2">
                            {move || {
                                if required.is_none_or(|feature| features.get().contains(feature)) {
                                    let href = href_for_link.clone();
                                    let label = label_for_link.clone();
                                    view! {
                                        <A
                                            href=href
                                            attr:class="text-xs font-medium text-slate-400 transition hover:text-gold-300"
                                        >
                                            {label}
                                        </A>
                                    }
                                        .into_any()
                                } else {
                                    let label = label_for_text.clone();
                                    view! {
                                        <span class="text-xs font-semibold text-slate-200">
                                            {label}
                                        </span>
                                    }
                                        .into_any()
                                }
                            }}
                            <span class="text-[0.55rem] text-slate-600">
                                <AppIcon icon=CARET_RIGHT />
                            </span>
                        </li>
                    }
                    .into_any()
                }
                None => view! { <li class="text-xs font-semibold text-slate-200">{label.clone()}</li> }
                    .into_any(),
            }
        })
        .collect_view();

    view! {
        <section class="mx-auto flex w-full max-w-[1440px] flex-col gap-6">
            {has_breadcrumbs
                .then(|| {
                    view! {
                        <nav aria-label="breadcrumb">
                            <ol class="flex flex-wrap items-center gap-2">{breadcrumb_items}</ol>
                        </nav>
                    }
                })}
            <header class="flex flex-col gap-4 border-b border-tinta/5 pb-6 lg:flex-row lg:items-start lg:justify-between">
                <div class="flex items-start gap-4">
                    {icon
                        .map(|i| {
                            view! {
                                <span class="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-gold-500/10 text-gold-400 ring-1 ring-gold-500/20">
                                    <AppIcon icon=icon_from_fa_class(&i) size=18 />
                                </span>
                            }
                        })} <div>
                        <h1 class="text-2xl font-bold tracking-tight text-slate-50">{title}</h1>
                        {description
                            .map(|d| {
                                view! {
                                    <p class="mt-1 max-w-3xl text-sm leading-relaxed text-slate-400">
                                        {d}
                                    </p>
                                }
                            })}
                    </div>
                </div>
                {actions
                    .map(|a| view! { <div class="flex flex-wrap items-center gap-2">{a()}</div> })}
            </header> <div class="flex flex-col gap-6">{children()}</div>
        </section>
    }
}
