//! Sidebar tree navigation for authenticated portal pages.
//!
//! Reads session from context (provided by App root) when no prop is given.
//! [`DaftarMenu`] is the list itself: the sidebar shows it on wide screens, the navbar's drawer on
//! narrow ones, so both carry the same entries and mark the same page as the current one.

use crate::components::navigation::menu::{
    PortalMenuItem, PortalMenuSection, resolve_menu_sections,
};
use crate::features::auth::UserSession;
use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{
    BELL, DEVICES, FINGERPRINT, GEAR, HOUSE, IconData, LOCK_KEY, SHIELD_CHECK, SQUARES_FOUR,
    USER_CIRCLE,
};

#[component]
pub fn SidebarNavigation(
    #[prop(default = None)] user_session: Option<UserSession>,
) -> impl IntoView {
    // Fall back to context if no prop provided
    let user_session = user_session.or_else(|| {
        use_context::<ReadSignal<Option<UserSession>>>().and_then(|sig| sig.get_untracked())
    });
    let sections = resolve_menu_sections(user_session.as_ref());

    view! {
        <aside
            class="sticky top-14 hidden h-[calc(100vh-3.5rem)] w-[248px] shrink-0 overflow-y-auto border-r border-garis bg-surface px-3 pb-6 lg:block"
            aria-label="Menu portal"
        >
            <DaftarMenu sections=sections />
        </aside>
    }
}

/// The menu entries, section by section.
#[component]
pub fn DaftarMenu(sections: Vec<PortalMenuSection>) -> impl IntoView {
    view! {
        {sections
            .into_iter()
            .map(|section| {
                view! {
                    <section>
                        <h2 class="nav-bagian">{section.title}</h2>
                        <ul class="flex flex-col gap-0.5">
                            {section
                                .items
                                .into_iter()
                                .map(|item| {
                                    let anak = item.children.clone();
                                    view! {
                                        <li>
                                            <ButirMenu item=item />
                                        </li>
                                        {anak
                                            .into_iter()
                                            .map(|a| {
                                                view! {
                                                    <li>
                                                        <ButirMenu item=a anak=true />
                                                    </li>
                                                }
                                            })
                                            .collect_view()}
                                    }
                                })
                                .collect_view()}
                        </ul>
                    </section>
                }
            })
            .collect_view()}
    }
}

#[component]
fn ButirMenu(item: PortalMenuItem, #[prop(optional)] anak: bool) -> impl IntoView {
    // Dihitung ulang tiap rute berubah: dulu sekali saat render, jadi yang tampak aktif adalah
    // butir dari halaman SEBELUMNYA (layout tetap terpasang antar-rute).
    let pathname = leptos_router::hooks::use_location().pathname;
    let href = item.href;
    let label = item.label;
    let ikon = (!anak).then(|| ikon_menu(item.id));
    let aktif = Memo::new(move |_| sedang_dibuka(&pathname.get(), &item));
    let kelas = if anak {
        "nav-baris nav-anak"
    } else {
        "nav-baris"
    };

    view! {
        <a
            href=href
            class=kelas
            data-active=move || aktif.get().to_string()
            aria-current=move || aktif.get().then_some("page")
        >
            {ikon
                .map(|i| {
                    view! {
                        <span class="nav-ikon">
                            <AppIcon icon=i size=16 />
                        </span>
                    }
                })}
            <span class="truncate">{label}</span>
        </a>
    }
}

/// Is `path` this entry's page or a page below it? An entry whose child is open is not itself the
/// current page: two highlighted rows say nothing about where you are.
fn sedang_dibuka(path: &str, item: &PortalMenuItem) -> bool {
    let path = path.trim_end_matches('/');
    let di_dalam = |href: &str| {
        path == href
            || path
                .strip_prefix(href)
                .is_some_and(|sisa| sisa.starts_with('/'))
    };
    di_dalam(item.href) && !item.children.iter().any(|a| di_dalam(a.href))
}

fn ikon_menu(id: &str) -> IconData {
    match id {
        "dashboard" => HOUSE,
        "apps" => SQUARES_FOUR,
        "notifications" => BELL,
        "settings" => GEAR,
        "profile" => USER_CIRCLE,
        "passkeys" => FINGERPRINT,
        "password" => LOCK_KEY,
        "sessions" => DEVICES,
        _ => SHIELD_CHECK,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::navigation::menu::MenuVisibility;

    fn butir(href: &'static str, children: Vec<PortalMenuItem>) -> PortalMenuItem {
        PortalMenuItem {
            id: "x",
            label: "x",
            href,
            visibility: MenuVisibility::Public,
            children,
        }
    }

    #[test]
    fn only_the_deepest_open_entry_is_current() {
        let admin = butir("/portal/admin", vec![butir("/portal/admin/users", vec![])]);
        assert!(sedang_dibuka("/portal/admin", &admin));
        assert!(!sedang_dibuka("/portal/admin/users/7", &admin));
        assert!(sedang_dibuka("/portal/admin/users/7", &admin.children[0]));
    }

    #[test]
    fn a_path_that_only_starts_like_the_entry_is_not_below_it() {
        let apps = butir("/portal/apps", vec![]);
        assert!(sedang_dibuka("/portal/apps/", &apps));
        assert!(!sedang_dibuka("/portal/apps-lama", &apps));
    }
}
