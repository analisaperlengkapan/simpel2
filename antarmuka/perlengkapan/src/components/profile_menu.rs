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
            style="width: 36px; height: 36px; border-radius: 50%; border: 2px solid rgb(var(--gold-400) / 0.5); background: rgb(var(--tinta) / 0.06); display: flex; align-items: center; justify-content: center; cursor: pointer; transition: all 0.2s;"
            class="hover:border-gold-400"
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
                        <span style="color: rgb(var(--gold-400)); display: inline-flex;">
                            <AppIcon icon=USER size=14 />
                        </span>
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
            class="w-[300px] rounded-[18px] border border-tinta/10 bg-surface-panel overflow-hidden shadow-panel"
                .to_string()
        >
            // ── User info header ─────────────────────────────
            <div style="padding: 20px; border-bottom: 1px solid rgb(var(--tinta) / 0.06);">
                <div style="display: flex; align-items: center; gap: 14px;">
                    <div style="width: 48px; height: 48px; border-radius: 50%; background: linear-gradient(135deg, #d4a843, #facc15); display: flex; align-items: center; justify-content: center; flex-shrink: 0;">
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
                                    <span style="color: #0f172a; display: inline-flex;">
                                        <AppIcon icon=USER size=20 />
                                    </span>
                                }
                                    .into_any()
                            }
                        }}
                    </div>
                    <div>
                        <div style="font-size: 0.9rem; font-weight: 700; color: rgb(var(--slate-200));">
                            {display_name}
                        </div>
                        <div style="font-size: 0.72rem; color: var(--text-dim); margin-top: 2px;">
                            {display_email}
                        </div>
                    </div>
                </div>
            </div>

            // ── Identity: roles as granted by the token ──────
            // Displayed from the token. Selectable only when the issuer enforces a
            // single active role (see `RoleIdentity`): the server then replaces the
            // tokens, so the pick is what is enforced, not a label the UI made up.
            <div style="padding: 10px 12px; border-bottom: 1px solid rgb(var(--tinta) / 0.06);">
                <div style="font-size: 0.68rem; font-weight: 600; color: var(--text-dim); text-transform: uppercase; letter-spacing: 0.08em; padding: 4px 8px; margin-bottom: 4px;">
                    "Role Anda"
                </div>
                <RoleIdentity />
            </div>

            // ── Actions ──────────────────────────────────────
            <div style="padding: 8px;">
                <Show when=move || pengaturan_allowed(authz.get().can(Capability::Administer), &features.get())>
                <A
                    href=routes::path::ADMIN_MASTER
                    attr:style="display: flex; align-items: center; gap: 10px; padding: 10px 12px; border-radius: 10px; text-decoration: none; color: rgb(var(--slate-400)); font-size: 0.82rem; transition: all 0.15s;"
                    attr:class="hover:bg-tinta/[0.04] hover:text-slate-50"
                >
                    <span style="width: 18px; display: inline-flex; justify-content: center;">
                        <AppIcon icon=GEAR size=14 />
                    </span>
                    <span>"Pengaturan"</span>
                </A>
                </Show>
                <button
                    style="width: 100%; display: flex; align-items: center; gap: 10px; padding: 10px 12px; border-radius: 10px; border: none; background: none; color: rgb(var(--danger-400)); font-size: 0.82rem; cursor: pointer; transition: all 0.15s; text-align: left;"
                    class="hover:bg-red-500/[0.1]"
                    on:click=move |_| {
                        #[cfg(target_arch = "wasm32")]
                        {
                            AuthService::logout();
                            // Back to the Portal login WITH the way back here: without `redirect_uri`
                            // the next login landed on the Portal, not in Perlengkapan. The target is a
                            // fixed same-origin path (Portal only follows `/perlengkapan...`), and the
                            // dashboard rather than the page left, which the next account may not see.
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
                    <span style="width: 18px; display: inline-flex; justify-content: center;">
                        <AppIcon icon=SIGN_OUT size=14 />
                    </span>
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
