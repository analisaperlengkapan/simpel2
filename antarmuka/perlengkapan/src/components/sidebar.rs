//! Sidebar — dark navy Kejaksaan-branded navigation.
//!
//! Menu structure:
//!   Dashboard (single link)
//!   Bank Aset (Daftar Aset, Cetak QR)
//!   Kebutuhan BMN (Daftar, Buat Baru, Laporan)
//!   Pakaian Dinas (Jenis, Pengajuan, Ukuran, Laporan)
//!   Pengelolaan BMN (Pemakaian BMN, Penghapusan)
//!   Analitik (Analisis Kebutuhan)
//!   Admin (Pengguna, Otorisasi, Audit Log, Master Data, Template Dokumen,
//!          Konfigurasi/Monitoring Workflow) — admin role only
//!   Bantuan (Panduan, FAQ, Helpdesk)

use crate::components::session_authz::use_authz;
use crate::{navigation, routes};
use leptos::prelude::*;
use leptos_router::components::A;
use leptos_router::hooks::use_location;
use lib_core::authz::Capability;
use lib_ui::components::icon::{AppIcon, icon_from_fa_class};
use phosphor_leptos::CARET_RIGHT;

// ══════════════════════════════════════════════════════════════════════
// Helper: section header
// ══════════════════════════════════════════════════════════════════════

#[component]
fn SectionHeader(label: &'static str) -> impl IntoView {
    view! {
        <div style="padding: 16px 18px 6px; font-size: 0.6rem; font-weight: 700; color: #475569; text-transform: uppercase; letter-spacing: 0.1em;">
            {label}
        </div>
    }
}

// ══════════════════════════════════════════════════════════════════════
// Helper: single nav link
// ══════════════════════════════════════════════════════════════════════

/// Does `path` belong to the menu entry at `href`? The entry's own page and everything below it:
/// `/pakaian-dinas/pengajuan/<id>/satker` is part of "Pengajuan". A bare prefix test would also
/// claim `/pakaian-dinas/pengajuan-lama`, so the next character must be a `/`.
fn belongs_to(path: &str, href: &str) -> bool {
    let path = path.trim_end_matches('/');
    path == href
        || path
            .strip_prefix(href)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// The entry of `items` that `path` is on, if any. The LONGEST matching `href` wins, so
/// `/kebutuhan-bmn/laporan` marks "Laporan" and not also "Daftar" (`/kebutuhan-bmn`).
fn active_item(path: &str, items: &'static [navigation::NavItem]) -> Option<&'static str> {
    items
        .iter()
        .filter(|item| belongs_to(path, item.href))
        .max_by_key(|item| item.href.len())
        .map(|item| item.href)
}

#[component]
fn NavLink(
    href: &'static str,
    icon: &'static str,
    label: &'static str,
    #[prop(default = false)] gold: bool,
    /// Whether this entry is the page being shown. Drives the highlight.
    #[prop(into, default = Signal::stored(false))]
    active: Signal<bool>,
) -> impl IntoView {
    let icon_color = if gold { "#d4a843" } else { "#64748b" };
    view! {
        <A
            href=href
            attr:style=move || {
                // Inline, not utility classes: the base style is inline too, and an inline
                // declaration beats any class, so a `hover:`/`text-white` class could not
                // restyle it.
                let (color, border, background) = if active.get() {
                    ("#ffffff", "#d4a843", "rgba(255,255,255,0.06)")
                } else {
                    ("#94a3b8", "transparent", "transparent")
                };
                format!(
                    "display: flex; align-items: center; gap: 10px; padding: 8px 18px; text-decoration: none; font-size: 0.8rem; color: {color}; background: {background}; transition: all 0.15s; border-left: 2px solid {border};",
                )
            }
            attr:class="hover:bg-white/[0.04] hover:text-white"
        >
            <span style=format!(
                "color: {}; width: 18px; display: inline-flex; justify-content: center;",
                icon_color,
            )>
                <AppIcon icon=icon_from_fa_class(icon) size=12 />
            </span>
            <span>{label}</span>
        </A>
    }
}

// ══════════════════════════════════════════════════════════════════════
// Helper: collapsible section with sub-links
// ══════════════════════════════════════════════════════════════════════

#[component]
fn NavSection(group: navigation::NavGroup) -> impl IntoView {
    let location = use_location();
    // Which entry of this group the current page is, if any. A `Memo`, so what follows runs when
    // the page moves to another entry, not on every navigation inside the same one.
    let active = Memo::new(move |_| active_item(&location.pathname.get(), group.items));
    // The group holding the page being shown starts open: a reload, or a link from another app,
    // would otherwise land on a fully collapsed menu with no hint of where the page lives.
    let is_open = RwSignal::new(active.get_untracked().is_some());
    // Moving INTO this group (from a link in the page, the browser's back button, a notification)
    // opens it too. Closing it by hand sticks until the page moves to another entry.
    Effect::new(move |_| {
        if active.get().is_some() {
            is_open.set(true);
        }
    });

    view! {
        <div>
            <button
                on:click=move |_| is_open.update(|o| *o = !*o)
                style="width: 100%; display: flex; align-items: center; gap: 10px; padding: 9px 18px; border: none; background: none; color: #94a3b8; font-size: 0.8rem; cursor: pointer; transition: all 0.15s; text-align: left;"
                class="hover:bg-white/[0.04] hover:text-white"
            >
                <span style=format!(
                    "color: {}; width: 18px; display: inline-flex; justify-content: center;",
                    group.accent,
                )>
                    <AppIcon icon=icon_from_fa_class(group.icon) size=12 />
                </span>
                <span style="flex: 1;">{group.label}</span>
                <span style=move || {
                    format!(
                        "color: #475569; transition: transform 0.2s; transform: rotate({}deg); display: inline-flex;",
                        if is_open.get() { 90 } else { 0 },
                    )
                }>
                    <AppIcon icon=CARET_RIGHT size=10 />
                </span>
            </button>
            <div style=move || {
                format!(
                    "overflow: hidden; transition: max-height 0.25s ease; max-height: {};",
                    if is_open.get() { "500px" } else { "0" },
                )
            }>
                <div style="padding-left: 14px; border-left: 1px solid rgba(255,255,255,0.05); margin-left: 27px;">
                    {group
                        .items
                        .iter()
                        .map(|item| {
                            view! {
                                <NavLink
                                    href=item.href
                                    icon=item.icon
                                    label=item.label
                                    active=Signal::derive(move || active.get() == Some(item.href))
                                />
                            }
                        })
                        .collect_view()}
                </div>
            </div>
        </div>
    }
}

// ══════════════════════════════════════════════════════════════════════
// Sidebar component
// ══════════════════════════════════════════════════════════════════════

#[component]
pub fn Sidebar(sidebar_open: RwSignal<bool>) -> impl IntoView {
    let location = use_location();
    view! {
        <div
            class=move || {
                format!(
                    "transition-transform duration-300 transform lg:translate-x-0 lg:static lg:inset-0 {}",
                    if sidebar_open.get() { "translate-x-0" } else { "-translate-x-full" },
                )
            }
            style="position: fixed; inset-y: 0; left: 0; z-index: 40; width: 250px; background: linear-gradient(180deg, #0c1425 0%, #0f172a 40%, #0c1425 100%); border-right: 1px solid rgba(255,255,255,0.06); display: flex; flex-direction: column; overflow: hidden;"
        >
            // ── Brand ────────────────────────────────────────────
            <div style="padding: 20px 18px 16px; border-bottom: 1px solid rgba(255,255,255,0.05);">
                <A
                    href=routes::path::DASHBOARD
                    attr:style="display: flex; align-items: center; gap: 12px; text-decoration: none;"
                >
                    <img
                        src=crate::assets::LOGO
                        alt="Kejaksaan RI"
                        style="width: 36px; height: 36px; object-fit: contain;"
                    />
                    <div>
                        <div style="font-size: 1rem; font-weight: 800; color: #ffffff; letter-spacing: 0.03em; line-height: 1;">
                            "SIMPEL"
                        </div>
                        <div style="font-size: 0.6rem; color: #7b8ba1; margin-top: 2px; letter-spacing: 0.05em; text-transform: uppercase;">
                            "Manajemen Perlengkapan"
                        </div>
                    </div>
                </A>
            </div>

            // ── Navigation ───────────────────────────────────────
            <nav style="flex: 1; overflow-y: auto; padding: 8px 0;">

                // Dashboard (single link, gold accent)
                <div style="padding: 2px 0 6px;">
                    <NavLink
                        href=navigation::DASHBOARD_ITEM.href
                        icon=navigation::DASHBOARD_ITEM.icon
                        label=navigation::DASHBOARD_ITEM.label
                        gold=true
                        active=Signal::derive(move || {
                            belongs_to(&location.pathname.get(), navigation::DASHBOARD_ITEM.href)
                        })
                    />
                </div>

                {navigation::SIDEBAR_SECTIONS
                    .iter()
                    .enumerate()
                    .map(|(idx, section)| {
                        view! {
                            <div style=if idx == 0 {
                                "border-bottom: 1px solid rgba(255,255,255,0.04); margin: 4px 18px;"
                                    .to_string()
                            } else {
                                "border-bottom: 1px solid rgba(255,255,255,0.04); margin: 6px 18px;"
                                    .to_string()
                            }></div>
                            <SectionHeader label=section.title />
                            {section
                                .groups
                                .iter()
                                .map(|group| {
                                    let group = *group;
                                    let authz = use_authz();
                                    // admin_only declutters nav for non-admin
                                    // roles; the pages stay guarded by
                                    // AdminLayout + server-side RBAC. The
                                    // predicate is a capability, not a role
                                    // name, so it cannot drift from the
                                    // backend's own definition of "admin".
                                    view! {
                                        <Show when=move || {
                                            !group.admin_only
                                                || authz.get().can(Capability::Administer)
                                        }>
                                            <NavSection group=group />
                                        </Show>
                                    }
                                })
                                .collect_view()}
                        }
                    })
                    .collect_view()}

            </nav>

            // ── Footer ───────────────────────────────────────────
            <div style="padding: 12px 18px; border-top: 1px solid rgba(255,255,255,0.05); font-size: 0.6rem; color: #475569;">
                "v" {crate::APP_VERSION}
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEMS: &[navigation::NavItem] = &[
        navigation::NavItem {
            href: "/perlengkapan/simpel/kebutuhan-bmn",
            icon: "",
            label: "Daftar",
        },
        navigation::NavItem {
            href: "/perlengkapan/simpel/kebutuhan-bmn/laporan",
            icon: "",
            label: "Laporan",
        },
    ];

    #[test]
    fn a_page_belongs_to_its_entry_and_to_what_is_below_it() {
        let h = "/perlengkapan/simpel/pakaian-dinas/pengajuan";
        assert!(belongs_to(h, h));
        assert!(belongs_to(&format!("{h}/"), h));
        assert!(belongs_to(&format!("{h}/4f28/satker/0200010/isi"), h));
    }

    #[test]
    fn a_name_that_only_starts_like_the_entry_is_not_below_it() {
        let h = "/perlengkapan/simpel/pakaian-dinas/pengajuan";
        assert!(!belongs_to(&format!("{h}-lama"), h));
        assert!(!belongs_to("/perlengkapan/simpel/pakaian-dinas", h));
    }

    #[test]
    fn the_longest_matching_entry_is_the_active_one() {
        assert_eq!(
            active_item("/perlengkapan/simpel/kebutuhan-bmn/laporan", ITEMS),
            Some("/perlengkapan/simpel/kebutuhan-bmn/laporan")
        );
        assert_eq!(
            active_item("/perlengkapan/simpel/kebutuhan-bmn/abc-123", ITEMS),
            Some("/perlengkapan/simpel/kebutuhan-bmn")
        );
        assert_eq!(active_item("/perlengkapan/simpel/dashboard", ITEMS), None);
    }
}
