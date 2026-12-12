//! Role identity for the profile dropdown, with a real role switch when the issuer enforces one.
//!
//! # What this replaced, and why
//!
//! This module was a **role switcher**: a "Ganti Role" list in the profile
//! menu where any authenticated user could pick `admin`, `validator_pusat`, or
//! any other role, and the choice was persisted to `localStorage` under
//! `ui_active_role`. The sidebar then showed the admin section based on that
//! value, the helpdesk rendered staff triage based on it, and the dashboard
//! chose its scope wording from it.
//!
//! The previous module docstring defended this as harmless because "the real
//! authoritative role comes from the JWT … the backend re-derives every scope
//! from the token". That reasoning is correct about *authorization* and wrong
//! about the *product*. A dropdown that lets an operator select "Administrator"
//! tells them they hold a role they do not hold. They then meet `403` on every
//! admin link — or, in the other direction, an administrator who selects
//! "Operator Satker" is told they lack access they actually have. Either way
//! the UI is lying about identity, and the fix is not to document the lie but
//! to stop offering the choice.
//!
//! Roles are **displayed** from the JWT via
//! [`crate::components::session_authz::use_authz`], so what the badge shows is
//! what the server will enforce. They can be **chosen** only when that is real:
//! with `AUTHENC_ACTIVE_ROLE_ENFORCEMENT` on, the token holds exactly one role
//! (`active_role`) although the user is assigned several (`assigned_roles`), and
//! picking another role asks authenc for new tokens
//! (`POST /api/v1/auth/session/active-role`). The page then reloads, so the menu,
//! the guards and the data are those of the role the server now enforces. A user
//! can only pick a role they are assigned, and the server checks that again.

use crate::components::session_authz::use_session;
use crate::features::auth::{AuthService, UserSession};
use leptos::prelude::*;
use lib_core::authz::{is_admin_role, role_label};
use lib_ui::components::icon::{AppIcon, icon_from_fa_class};

/// Accent colour per role family, so identity reads at a glance.
fn accent_for(role: &str) -> &'static str {
    let r = role.trim().to_lowercase();
    if is_admin_role(&r) {
        "rgb(var(--danger-400))"
    } else if r.starts_with("validator_") {
        "rgb(var(--warning-400))"
    } else if r.starts_with("operator") {
        "rgb(var(--info-400))"
    } else if r.contains("pusat") {
        "rgb(var(--success-400))"
    } else {
        "rgb(var(--slate-400))"
    }
}

/// Icon per role family.
fn icon_for(role: &str) -> &'static str {
    let r = role.trim().to_lowercase();
    if is_admin_role(&r) {
        "fas fa-user-shield"
    } else if r.starts_with("validator_") {
        "fas fa-check-double"
    } else if r.starts_with("operator") {
        "fas fa-keyboard"
    } else {
        "fas fa-user"
    }
}

/// One row of the role list: the role, whether it is the role this session acts
/// as, and (when switching is offered) that it may be picked.
///
/// Pure, so the rule "which roles are shown and which one is active" is tested
/// without a DOM.
pub fn role_rows(session: &UserSession) -> Vec<(String, bool)> {
    match session.switchable_roles() {
        // Enforced single active role: list everything the user is assigned,
        // mark the one the token holds.
        Some(assigned) => {
            let acting = session.acting_role().map(str::to_ascii_lowercase);
            assigned
                .iter()
                .map(|r| {
                    (
                        r.clone(),
                        acting.as_deref() == Some(r.to_ascii_lowercase().as_str()),
                    )
                })
                .collect()
        }
        // Every role in the token applies at once; the primary one is only a label.
        None => session
            .roles
            .iter()
            .map(|r| (r.clone(), *r == session.role))
            .collect(),
    }
}

/// The caller's roles, as granted by the token.
///
/// When the issuer enforces a single active role and the user holds several,
/// each role is a button that switches the session to it: the server replaces
/// the tokens, so what the page then shows is what the server enforces. In every
/// other case the roles are only displayed: nothing is offered that the server
/// would ignore or refuse (the reason the old localStorage picker was removed).
///
/// Renders nothing when there is no session — the profile menu only appears
/// for authenticated callers, and an empty badge would be noise.
#[component]
pub fn RoleIdentity() -> impl IntoView {
    let session = use_session();
    let (busy, set_busy) = signal(false);
    let (error, set_error) = signal(None::<String>);

    view! {
        <div>
            {move || {
                let Some(s) = session.and_then(|sig| sig.get()) else {
                    return view! { <div /> }.into_any();
                };
                if s.roles.is_empty() {
                    return view! {
                        <div style="padding: 6px 10px; font-size: 0.72rem; color: var(--text-dim);">
                            "Tidak ada role pada token."
                        </div>
                    }
                    .into_any();
                }
                let can_switch = s.switchable_roles().is_some();
                let rows = role_rows(&s)
                    .into_iter()
                    .map(|(role, is_active)| {
                        let accent = accent_for(&role);
                        let icon = icon_for(&role);
                        let style = format!(
                            "display: flex; align-items: center; gap: 10px; padding: 7px 10px; border-radius: 8px; width: 100%; border: none; text-align: left; border-left: 2px solid {}; background: {}; cursor: {};",
                            if is_active { accent } else { "transparent" },
                            if is_active { "rgb(var(--tinta) / 0.05)" } else { "transparent" },
                            if can_switch && !is_active { "pointer" } else { "default" },
                        );
                        let inner = view! {
                            <span style=format!(
                                "color: {}; width: 16px; display: inline-flex; justify-content: center;",
                                accent,
                            )>
                                <AppIcon icon=icon_from_fa_class(icon) size=12 />
                            </span>
                            <span style=format!(
                                "font-size: 0.78rem; font-weight: {}; color: {};",
                                if is_active { "600" } else { "400" },
                                if is_active { "rgb(var(--slate-200))" } else { "rgb(var(--slate-300))" },
                            )>{role_label(&role)}</span>
                        };
                        if can_switch {
                            let target = role.clone();
                            view! {
                                <button
                                    type="button"
                                    role="menuitemradio"
                                    aria-checked=is_active.to_string()
                                    data-testid=format!("role-pilihan-{role}")
                                    title=role.clone()
                                    style=style
                                    class="hover:bg-tinta/[0.04]"
                                    prop:disabled=move || busy.get() || is_active
                                    on:click=move |_| {
                                        if is_active || busy.get_untracked() {
                                            return;
                                        }
                                        set_busy.set(true);
                                        set_error.set(None);
                                        let role = target.clone();
                                        leptos::task::spawn_local(async move {
                                            match AuthService::switch_active_role(&role).await {
                                                Ok(()) => {
                                                    // Menu, guards and every page's data were
                                                    // resolved for the role being left.
                                                    #[cfg(target_arch = "wasm32")]
                                                    if let Some(window) = web_sys::window() {
                                                        let _ = window.location().reload();
                                                    }
                                                }
                                                Err(message) => {
                                                    set_error.set(Some(message));
                                                    set_busy.set(false);
                                                }
                                            }
                                        });
                                    }
                                >
                                    {inner}
                                </button>
                            }
                                .into_any()
                        } else {
                            view! {
                                <div style=style title=role.clone()>
                                    {inner}
                                </div>
                            }
                                .into_any()
                        }
                    })
                    .collect_view();
                view! {
                    <div data-testid="daftar-role" role=if can_switch { "menu" } else { "list" }>{rows}</div>
                    {move || {
                        error
                            .get()
                            .map(|message| {
                                view! {
                                    <p
                                        role="alert"
                                        data-testid="role-galat"
                                        style="padding: 6px 10px; font-size: 0.72rem; color: rgb(var(--danger-400));"
                                    >
                                        {message}
                                    </p>
                                }
                            })
                    }}
                }
                    .into_any()
            }}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(assigned: &[&str], roles: &[&str], active: Option<&str>) -> UserSession {
        UserSession {
            assigned_roles: assigned.iter().map(|r| r.to_string()).collect(),
            roles: roles.iter().map(|r| r.to_string()).collect(),
            role: roles.first().copied().unwrap_or("").to_string(),
            active_role: active.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn with_a_single_active_role_every_assigned_role_is_listed_and_the_active_one_marked() {
        let s = session(
            &["admin", "validator_pusat"],
            &["validator_pusat"],
            Some("validator_pusat"),
        );
        assert_eq!(
            role_rows(&s),
            vec![
                ("admin".to_string(), false),
                ("validator_pusat".to_string(), true)
            ]
        );
        assert!(s.switchable_roles().is_some());
    }

    #[test]
    fn with_every_role_in_the_token_they_are_shown_but_nothing_is_offered() {
        let s = session(
            &["admin", "validator_pusat"],
            &["admin", "validator_pusat"],
            None,
        );
        assert!(s.switchable_roles().is_none());
        assert_eq!(
            role_rows(&s),
            vec![
                ("admin".to_string(), true),
                ("validator_pusat".to_string(), false)
            ]
        );
    }

    #[test]
    fn the_active_role_is_matched_ignoring_case() {
        let s = session(&["Admin", "validator_pusat"], &["admin"], Some("admin"));
        assert_eq!(role_rows(&s)[0], ("Admin".to_string(), true));
    }
}
