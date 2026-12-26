//! Profile Menu — avatar dropdown with identity, admin link, and logout.

use super::role_identity::RoleIdentity;
use crate::api::profil::fetch_foto_profil;
use crate::components::feature_access::use_features;
use crate::components::session_authz::use_authz;
use crate::features::auth::{AuthService, UserSession};
use crate::routes;
use leptos::prelude::*;
use leptos_node_ref::AnyNodeRef;
use leptos_router::components::A;
use lib_core::authz::{Capability, Feature, FeatureSet};
use lib_ui::components::floating::Popover;
use lib_ui::components::foto_pegawai_url;
use lib_ui::components::icon::AppIcon;
use lib_ui::components::optimized_image::{Avatar, AvatarSize};
use phosphor_leptos::{GEAR, SIGN_OUT, USER};

/// Pengaturan opens Master Data. It is shown only when the role can open that
/// page, not merely because it is an administrator: the feature matrix can
/// disable Master Data for an admin role while keeping Audit or Workflow.
fn pengaturan_allowed(can_admin: bool, features: &FeatureSet) -> bool {
    can_admin && features.contains(Feature::AdminMaster)
}

/// Profile avatar button + dropdown showing identity, roles, and logout.
///
/// Positioning, outside-click dismiss, and Escape-key dismiss come from
/// [`Popover`] (backed by `floating-ui-leptos`). The avatar trigger and
/// the panel content stay declarative — no manual z-index, no manual
/// click-outside handler, no opacity-transform open/close trickery.
#[component]
pub fn ProfileMenu() -> impl IntoView {
    let is_open = RwSignal::new(false);
    let trigger_ref = AnyNodeRef::new();
    let authz = use_authz();
    let features = use_features();

    // Read user info from the global session context (provided in App root).
    let session = use_context::<ReadSignal<Option<UserSession>>>();
    let display_name = move || {
        session
            .and_then(|s| s.get())
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Pengguna".to_string())
    };
    let display_email = move || {
        session
            .and_then(|s| s.get())
            .and_then(|s| s.email.clone())
            .unwrap_or_else(|| "-".to_string())
    };

    // Foto pegawai (data kepegawaian yang sama dengan yang ditampilkan Portal); ikon bila tak ada atau gagal dimuat.
    let foto = LocalResource::new(|| async { fetch_foto_profil().await.ok().flatten() });
    let foto_url = move || {
        foto.get()
            .flatten()
            .and_then(|nama_berkas| foto_pegawai_url(Some(nama_berkas.as_str())))
    };

    view! {
        // ── Avatar trigger ────────────────────────────────────
        <button
            node_ref=trigger_ref
            on:click=move |_| is_open.update(|o| *o = !*o)
            type="button"
            class="ml-1 inline-flex h-9 w-9 shrink-0 items-center justify-center overflow-hidden rounded-full border border-garis-kuat bg-surface-muted text-slate-300 transition-colors hover:text-slate-50"
            title="Profil"
            aria-haspopup="menu"
            aria-expanded=move || is_open.get().to_string()
        >
            {move || match foto_url() {
                Some(url) => {
                    view! {
                        <Avatar
                            src=url
                            name=display_name()
                            size=AvatarSize::Small
                            class="block h-full w-full".to_string()
                        />
                    }
                        .into_any()
                }
                None => {
                    view! {
                        <AppIcon icon=USER size=16 />
                    }
                        .into_any()
                }
            }}
        </button>

        // ── Floating panel ────────────────────────────────────
        <Popover
            open=is_open.read_only()
            set_open=is_open.write_only()
            trigger_ref=trigger_ref
            offset=10.0
            role="menu"
            class="menu-melayang w-[288px]".to_string()
        >
            // ── User info header ─────────────────────────────
            <div class="flex items-center gap-3 border-b border-garis p-4">
                    <div class="flex h-10 w-10 shrink-0 items-center justify-center overflow-hidden rounded-full bg-surface-muted text-slate-300">
                        {move || match foto_url() {
                            Some(url) => {
                                view! {
                                    <Avatar
                                        src=url
                                        name=display_name()
                                        size=AvatarSize::Large
                                        class="block h-full w-full".to_string()
                                    />
                                }
                                    .into_any()
                            }
                            None => {
                                view! {
                                    <AppIcon icon=USER size=20 />
                                }
                                    .into_any()
                            }
                        }}
                    </div>
                    <div class="min-w-0">
                        <p class="truncate text-sm font-medium text-slate-50">{display_name}</p>
                        <p class="mt-0.5 truncate text-xs text-slate-400">{display_email}</p>
                    </div>
            </div>

            // ── Identity: roles as granted by the token ──────
            // Displayed from the token. Selectable only when the issuer enforces a
            // single active role (see `RoleIdentity`): the server then replaces the
            // tokens, so the pick is what is enforced, not a label the UI made up.
            <div class="border-b border-garis p-2">
                <p class="px-2.5 pb-1 pt-1.5 text-xs text-slate-500">"Peran Anda"</p>
                <RoleIdentity />
            </div>

            // ── Actions ──────────────────────────────────────
            <div class="p-2">
                <Show when=move || pengaturan_allowed(authz.get().can(Capability::Administer), &features.get())>
                <A
                    href=routes::path::ADMIN_MASTER
                    attr:class="menu-baris"
                >
                    <AppIcon icon=GEAR size=16 />
                    <span>"Pengaturan"</span>
                </A>
                </Show>
                <button
                    type="button"
                    class="menu-baris"
                    on:click=move |_| {
                        #[cfg(target_arch = "wasm32")]
                        {
                            AuthService::logout();
                            // Straight to the Portal login (Perlengkapan's own login page is only a
                            // link to it), with the dashboard as the way back.
                            if let Some(window) = web_sys::window() {
                                let origin = window
                                    .location()
                                    .origin()
                                    .unwrap_or_else(|_| String::new());
                                let _ = window.location().set_href(&format!(
                                    "{}{}",
                                    origin,
                                    crate::routes::path::PORTAL_LOGIN_WITH_REDIRECT
                                ));
                            }
                        }
                        #[cfg(not(target_arch = "wasm32"))] AuthService::clear_session();
                    }
                >
                    <AppIcon icon=SIGN_OUT size=16 />
                    <span>"Keluar"</span>
                </button>
            </div>
        </Popover>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pengaturan_follows_the_master_data_grant() {
        let master = FeatureSet::from_keys([Feature::AdminMaster.key()]);
        let audit = FeatureSet::from_keys([Feature::AdminAudit.key()]);
        assert!(pengaturan_allowed(true, &master));
        assert!(!pengaturan_allowed(true, &audit));
        assert!(!pengaturan_allowed(false, &master));
    }
}
