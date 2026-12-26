//! Sidebar — the application menu. Rows are the shared `nav-*` classes (lib/ui/styles/komponen.css).
//!
//! Menu structure:
//!   Dashboard (single link)
//!   Bank Aset (Daftar Aset, Cetak QR)
//!   Kebutuhan BMN (Daftar, Buat Baru, Laporan)
//!   Pakaian Dinas (Jenis, Pengajuan, Referensi Ukuran, Laporan)
//!   Pengelolaan BMN (Pemakaian BMN, Penghapusan)
//!   Analitik (Analisis Kebutuhan)
//!   Admin (Pengguna, Otorisasi, Audit Log, Master Data, Template Dokumen,
//!          Konfigurasi/Monitoring Workflow) — admin role only
//!   Bantuan (Panduan, FAQ, Helpdesk)

use crate::components::feature_access::use_features;
use crate::components::session_authz::use_authz;
use crate::{navigation, routes};
use leptos::prelude::*;
use leptos_router::components::A;
use leptos_router::hooks::use_location;
use lib_core::authz::Capability;
use lib_ui::components::icon::{AppIcon, icon_from_fa_class};
use phosphor_leptos::CARET_RIGHT;

// ═══════════════════════════════════════
// Sembunyikan / tampilkan sidebar (layar lebar)
// ═══════════════════════════════════════

/// Kunci localStorage pilihan "sidebar disembunyikan". Hanya kenyamanan per peramban: bila
/// penyimpanan tak bisa dibaca atau ditulis (jendela pribadi, data situs diblokir), sidebar tetap
/// bekerja dan pilihannya hanya berlaku selama halaman terbuka.
pub const KUNCI_SIDEBAR_TERSEMBUNYI: &str = "simpel_sidebar_tersembunyi";

/// Nilai tersimpan menjadi pilihan. Hanya `"1"` berarti tersembunyi: nilai kosong, rusak, atau
/// bukan dari kita membuat sidebar tampil, keadaan yang selalu bisa dipakai.
pub fn tersembunyi_dari(nilai: Option<&str>) -> bool {
    nilai == Some("1")
}

#[cfg(target_arch = "wasm32")]
fn penyimpanan() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

/// Pilihan terakhir pengguna, atau tampil bila tak ada atau tak terbaca.
pub fn muat_sidebar_tersembunyi() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let nilai =
            penyimpanan().and_then(|p| p.get_item(KUNCI_SIDEBAR_TERSEMBUNYI).ok().flatten());
        tersembunyi_dari(nilai.as_deref())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}

/// Simpan pilihan; kegagalan menulis diabaikan (lihat `KUNCI_SIDEBAR_TERSEMBUNYI`).
pub fn simpan_sidebar_tersembunyi(tersembunyi: bool) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(p) = penyimpanan() {
            let _ = p.set_item(
                KUNCI_SIDEBAR_TERSEMBUNYI,
                if tersembunyi { "1" } else { "0" },
            );
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = tersembunyi;
    }
}

/// Does `path` belong to the menu entry at `href`? The entry's own page and everything below it:
/// `/pakaian-dinas/pengajuan/<id>/satker` is part of "Pengajuan". A bare prefix test would also
/// claim `/pakaian-dinas/pengajuan-lama`, so the next character must be a `/`.
fn belongs_to(path: &str, href: &str) -> bool {
    navigation::belongs_to(path, href)
}

/// The entry of `items` that `path` is on, if any. The LONGEST matching `href` wins, so
/// `/pakaian-dinas/jenis/<id>/spesifikasi` marks "Jenis" and `/kebutuhan-bmn/laporan` marks
/// "Laporan", never two entries at once.
///
/// A page can belong to an entry without sitting under its URL: the Kebutuhan BMN detail, edit
/// and satker pages are reached from "Daftar" but live at `/kebutuhan-bmn/detail/<id>`,
/// `/kebutuhan-bmn/<id>/edit` and `/kebutuhan-bmn/satker/<id>`, none of which starts with
/// `/kebutuhan-bmn/daftar`. Those are mapped here, from the real route constants, so a deep link
/// to one of them still lands on a menu that shows where it is.
fn active_item(path: &str, items: &[navigation::NavItem]) -> Option<&'static str> {
    items
        .iter()
        .filter(|item| belongs_to(path, item.href))
        .max_by_key(|item| item.href.len())
        .map(|item| item.href)
        .or_else(|| turunan_daftar(path).filter(|d| items.iter().any(|i| i.href == *d)))
}

/// The "Daftar" entry of Kebutuhan BMN, for the pages that are reached from it and do not sit
/// under its URL. `None` for everything else.
fn turunan_daftar(path: &str) -> Option<&'static str> {
    let daftar = routes::path::KEBUTUHAN_DAFTAR;
    let (modul, _) = daftar.rsplit_once('/')?;
    let rest = path
        .trim_end_matches('/')
        .strip_prefix(modul)?
        .strip_prefix('/')?;
    let bagian: Vec<&str> = rest.split('/').collect();
    matches!(
        bagian.as_slice(),
        ["detail", _] | ["satker", _] | [_, "edit"]
    )
    .then_some(daftar)
}

/// Is `path` anywhere inside the module this group's entries live in (the parent of their URLs)?
/// A page of the module that is no entry of the menu (`/kebutuhan-bmn/periode`) still opens its
/// group, with no entry highlighted.
fn dalam_modul(path: &str, items: &[navigation::NavItem]) -> bool {
    let Some(modul) = items
        .first()
        .and_then(|i| i.href.rsplit_once('/'))
        .map(|(m, _)| m)
    else {
        return false;
    };
    items
        .iter()
        .all(|i| i.href.rsplit_once('/').map(|(m, _)| m) == Some(modul))
        && belongs_to(path, modul)
}

/// Style of the collapsible body of a group. A collapsed group is clipped to zero height AND taken
/// out of the layout tree (`visibility: hidden`, once the slide has finished): a clipped link is
/// still focusable and still has a box, so Tab walked into links nobody could see and assistive
/// technology read them out.
fn gaya_isi_grup(terbuka: bool) -> &'static str {
    if terbuka {
        "overflow: hidden; max-height: 500px; visibility: visible; \
         transition: max-height 0.2s ease-out, visibility 0s;"
    } else {
        "overflow: hidden; max-height: 0; visibility: hidden; \
         transition: max-height 0.2s ease-out, visibility 0s linear 0.2s;"
    }
}

/// One link of the menu. With an `icon` it is a top-level entry; without one it sits under its
/// group, its label lined up with the group's (`nav-anak`).
#[component]
fn NavLink(
    href: &'static str,
    label: &'static str,
    #[prop(optional, into)] icon: Option<String>,
    /// Whether this entry is the page being shown, or the entry a page below it belongs to. Drives
    /// the highlight and is exposed as `data-active` (the router's own `aria-current` only follows
    /// an exact URL match, so a detail page that belongs to "Daftar" has none).
    #[prop(into, default = Signal::stored(false))]
    active: Signal<bool>,
) -> impl IntoView {
    let kelas = if icon.is_some() {
        "nav-baris"
    } else {
        "nav-baris nav-anak"
    };
    view! {
        <A
            href=href
            attr:class=kelas
            attr:data-active=move || active.get().to_string()
        >
            {icon
                .map(|i| {
                    view! {
                        <span class="nav-ikon">
                            <AppIcon icon=icon_from_fa_class(&i) size=16 />
                        </span>
                    }
                })}
            <span class="truncate">{label}</span>
        </A>
    }
}

// ══════════════════════════════════════════════════════════════════════
// Helper: collapsible section with sub-links
// ══════════════════════════════════════════════════════════════════════

#[component]
fn NavSection(group: navigation::NavGroup) -> impl IntoView {
    let location = use_location();
    let features = use_features();
    // Entries the caller may see. The group disappears when this is empty, so a
    // role with only Pakaian Dinas does not get a long menu of empty folders.
    let visible = Memo::new(move |_| {
        group
            .items
            .iter()
            .copied()
            .filter(|item| {
                item.feature
                    .is_none_or(|feature| features.get().contains(feature))
            })
            .collect::<Vec<_>>()
    });
    // Which entry of this group the current page is, if any. A `Memo`, so what follows runs when
    // the page moves to another entry, not on every navigation inside the same one.
    let active = Memo::new(move |_| {
        let items = visible.get();
        active_item(&location.pathname.get(), &items)
    });
    // Is the page anywhere in this group's module? True for an entry's own pages and also for a
    // module page that is no menu entry.
    let inside = Memo::new(move |_| {
        let items = visible.get();
        active.get().is_some() || dalam_modul(&location.pathname.get(), &items)
    });
    // The group holding the page being shown starts open: a reload, or a link from another app,
    // would otherwise land on a fully collapsed menu with no hint of where the page lives.
    let is_open = RwSignal::new(inside.get_untracked());
    // Moving INTO this group (from a link in the page, the browser's back button, a notification)
    // opens it too. Closing it by hand sticks until the page moves to another entry.
    Effect::new(move |_| {
        // `active` is read as well as `inside`: `inside` stays true across every page of the
        // module, so on its own it never notices a move to ANOTHER entry of the group — collapse
        // the group, press Back to a sibling entry, and the new current link stayed hidden.
        // `active` is a memo of the current entry: it changes on that move and not on a move
        // within one entry (a detail page of the same list), so a manual collapse still holds
        // until the page really goes somewhere else.
        let entri = active.get();
        if entri.is_some() || inside.get() {
            is_open.set(true);
        }
    });

    view! {
        {move || {
            let items = visible.get();
            if items.is_empty() {
                return ().into_any();
            }
            view! {
                <div>
                    <button
                        type="button"
                        on:click=move |_| is_open.update(|o| *o = !*o)
                        class="nav-baris"
                        aria-expanded=move || is_open.get().to_string()
                    >
                        <span class="nav-ikon">
                            <AppIcon icon=icon_from_fa_class(group.icon) size=16 />
                        </span>
                        <span class="flex-1 truncate">{group.label}</span>
                        <span class=move || {
                            if is_open.get() {
                                "inline-flex rotate-90 text-slate-500 transition-transform"
                            } else {
                                "inline-flex text-slate-500 transition-transform"
                            }
                        }>
                            <AppIcon icon=CARET_RIGHT size=12 />
                        </span>
                    </button>
                    <div style=move || gaya_isi_grup(is_open.get())>
                        <div class="flex flex-col gap-0.5 py-0.5">
                            {items
                                .iter()
                                .map(|item| {
                                    let href = item.href;
                                    let label = item.label;
                                    view! {
                                        <NavLink
                                            href=href
                                            label=label
                                            active=Signal::derive(move || active.get() == Some(href))
                                        />
                                    }
                                })
                                .collect_view()}
                        </div>
                    </div>
                </div>
            }
                .into_any()
        }}
    }
}

// ══════════════════════════════════════════════════════════════════════
// Sidebar component
// ══════════════════════════════════════════════════════════════════════

#[component]
pub fn Sidebar(sidebar_open: RwSignal<bool>, tersembunyi: RwSignal<bool>) -> impl IntoView {
    let location = use_location();
    let features = use_features();
    // Layar lebar: kolom yang menempel di bawah header. Layar sempit: laci di atas isi halaman, dengan
    // tabir yang menutupnya bila ditekan. Header (z-50) tetap di atas keduanya, jadi tombol menu selalu
    // terjangkau.
    view! {
        <Show when=move || sidebar_open.get()>
            <button
                type="button"
                aria-label="Tutup menu"
                on:click=move |_| sidebar_open.set(false)
                class="fixed inset-0 z-30 cursor-default bg-navy-950/40 lg:hidden"
            ></button>
        </Show>
        <aside
            id="sidebar-utama"
            class=move || {
                format!(
                    "fixed bottom-0 left-0 top-14 z-40 w-[272px] shrink-0 overflow-y-auto border-r border-garis bg-surface px-3 pb-6 pt-3 transition-transform lg:sticky lg:z-10 lg:h-[calc(100vh-3.5rem)] lg:w-[248px] lg:translate-x-0 {} {}",
                    if sidebar_open.get() { "translate-x-0" } else { "-translate-x-full" },
                    // Hanya di layar lebar: di layar kecil sidebar adalah laci yang dibuka tombol menu.
                    if tersembunyi.get() { "lg:hidden" } else { "" },
                )
            }
        >
            <nav class="flex flex-col gap-0.5" aria-label="Menu utama">
                // A configurable entry like the others: it shows only for a role the matrix grants
                // `dashboard`.
                <Show when=move || {
                    navigation::DASHBOARD_ITEM
                        .feature
                        .is_none_or(|feature| features.get().contains(feature))
                }>
                    <NavLink
                        href=navigation::DASHBOARD_ITEM.href
                        label=navigation::DASHBOARD_ITEM.label
                        icon="fas fa-home"
                        active=Signal::derive(move || {
                            belongs_to(&location.pathname.get(), navigation::DASHBOARD_ITEM.href)
                        })
                    />
                </Show>

                {navigation::SIDEBAR_SECTIONS
                    .iter()
                    .map(|section| {
                        view! {
                            <p class="nav-bagian">{section.title}</p>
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
        </aside>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEMS: &[navigation::NavItem] = &[
        navigation::NavItem {
            href: "/perlengkapan/simpel/kebutuhan-bmn",
            label: "Daftar",
            feature: None,
        },
        navigation::NavItem {
            href: "/perlengkapan/simpel/kebutuhan-bmn/laporan",
            label: "Laporan",
            feature: None,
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

    fn grup(label: &str) -> navigation::NavGroup {
        *navigation::SIDEBAR_SECTIONS
            .iter()
            .flat_map(|s| s.groups.iter())
            .find(|g| g.label == label)
            .unwrap_or_else(|| panic!("no sidebar group {label}"))
    }

    #[test]
    fn kebutuhan_detail_edit_and_satker_pages_belong_to_daftar() {
        // The URLs are the ones the app generates and the router serves, not a hand-written
        // prefix: a hand-written one is how this went wrong (none of them starts with `/daftar`).
        let g = grup("Kebutuhan BMN");
        for url in [
            routes::url::kebutuhan_detail("4f28e352"),
            routes::url::kebutuhan_edit("4f28e352"),
            routes::url::kebutuhan_satker_detail("SKR001"),
        ] {
            assert_eq!(
                active_item(&url, g.items),
                Some(routes::path::KEBUTUHAN_DAFTAR),
                "{url}"
            );
            assert!(dalam_modul(&url, g.items), "{url}");
        }
    }

    #[test]
    fn the_other_entries_of_kebutuhan_are_not_swallowed_by_the_daftar_rule() {
        let g = grup("Kebutuhan BMN");
        assert_eq!(
            active_item(routes::path::KEBUTUHAN_LAPORAN, g.items),
            Some(routes::path::KEBUTUHAN_LAPORAN)
        );
        assert_eq!(
            active_item(routes::path::KEBUTUHAN_BUAT, g.items),
            Some(routes::path::KEBUTUHAN_BUAT)
        );
        // Another module's pages never match.
        assert_eq!(active_item(routes::path::PAKAIAN_JENIS, g.items), None);
        assert!(!dalam_modul(routes::path::PAKAIAN_JENIS, g.items));
    }

    #[test]
    fn a_module_page_with_no_menu_entry_still_opens_its_group() {
        let g = grup("Kebutuhan BMN");
        let periode = "/perlengkapan/simpel/kebutuhan-bmn/periode";
        assert_eq!(active_item(periode, g.items), None, "no entry to highlight");
        assert!(
            dalam_modul(periode, g.items),
            "but the group is where it lives"
        );
    }

    #[test]
    fn the_detail_pages_of_every_other_module_are_found_by_prefix() {
        for (label, url) in [
            ("Bank aset", routes::url::bank_aset_detail("abc")),
            ("Pengelolaan BMN", routes::url::pemakaian_detail("abc")),
            ("Pengelolaan BMN", routes::url::penghapusan_detail("abc")),
            ("Pakaian dinas", routes::url::pakaian_satker_list("abc")),
            (
                "Pakaian dinas",
                routes::url::pakaian_pengisian("abc", "SKR001"),
            ),
            ("Pakaian dinas", routes::url::pakaian_spesifikasi("abc")),
        ] {
            let g = grup(label);
            assert!(active_item(&url, g.items).is_some(), "{label}: {url}");
        }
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

    #[test]
    fn a_collapsed_group_is_hidden_from_focus_and_an_open_one_is_not() {
        assert!(gaya_isi_grup(false).contains("visibility: hidden"));
        assert!(gaya_isi_grup(false).contains("max-height: 0"));
        assert!(gaya_isi_grup(true).contains("visibility: visible"));
        assert!(!gaya_isi_grup(true).contains("visibility: hidden"));
    }

    #[test]
    fn only_the_stored_one_hides_the_sidebar() {
        assert!(tersembunyi_dari(Some("1")));
        for lain in [
            None,
            Some(""),
            Some("0"),
            Some("true"),
            Some("2"),
            Some(" 1"),
        ] {
            assert!(!tersembunyi_dari(lain), "{lain:?} menyembunyikan sidebar");
        }
    }
}
