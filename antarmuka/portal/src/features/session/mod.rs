//! Session synchronization and token refresh monitor.

use crate::features::auth::UserSession;
use leptos::prelude::*;

/// Setup cross-tab storage listener to sync logout/login state.
pub fn setup_cross_tab_session_sync(
    _set_user_session: WriteSignal<Option<UserSession>>,
    _set_show_timeout_warning: WriteSignal<bool>,
    _set_timeout_countdown: WriteSignal<i64>,
) {
    #[cfg(target_arch = "wasm32")]
    {
        use crate::features::auth::AuthService;

        let set_user_session = _set_user_session;
        let set_show_timeout_warning = _set_show_timeout_warning;
        let set_timeout_countdown = _set_timeout_countdown;

        Effect::new(move |_| {
            AuthService::setup_storage_listener(move |session| {
                let is_session_none = session.is_none();
                set_user_session.set(session);

                if is_session_none {
                    set_show_timeout_warning.set(false);
                    set_timeout_countdown.set(0);
                }
            });
        });
    }
}

/// Setup automatic token refresh and session timeout monitoring.
pub fn setup_session_refresh_monitor(
    _user_session: ReadSignal<Option<UserSession>>,
    _timeout_countdown: ReadSignal<i64>,
    _set_user_session: WriteSignal<Option<UserSession>>,
    _set_show_timeout_warning: WriteSignal<bool>,
    _set_timeout_countdown: WriteSignal<i64>,
) {
    #[cfg(target_arch = "wasm32")]
    {
        use crate::features::auth::AuthService;
        use gloo_timers::future::TimeoutFuture;
        use leptos::task::spawn_local;
        use lib_core::token_renewal::{AfterFailedRenewal, after_failed_renewal};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let user_session = _user_session;
        let timeout_countdown = _timeout_countdown;
        let set_user_session = _set_user_session;
        let set_show_timeout_warning = _set_show_timeout_warning;
        let set_timeout_countdown = _set_timeout_countdown;

        Effect::new(move |_| {
            if let Some(_session) = user_session.get() {
                let is_active = Arc::new(AtomicBool::new(true));
                let is_active_clone = is_active.clone();

                on_cleanup(move || {
                    is_active_clone.store(false, Ordering::SeqCst);
                });

                spawn_local(async move {
                    'monitor: loop {
                        if !is_active.load(Ordering::SeqCst) {
                            break;
                        }

                        if let Some(mut current_session) = AuthService::load_session() {
                            if !AuthService::is_session_valid(&current_session) {
                                AuthService::broadcast_logout();
                                AuthService::logout();
                                set_user_session.set(None);
                                set_show_timeout_warning.set(false);
                                set_timeout_countdown.set(0);
                                break;
                            }

                            if AuthService::should_refresh_token(&current_session)
                                && let Some(refresh_token) = &current_session.refresh_token
                            {
                                match AuthService::refresh_token(refresh_token).await {
                                    Ok(token_response) => {
                                        AuthService::update_session_token(&token_response);
                                        set_user_session.set(AuthService::load_session());
                                        if let Some(refreshed_session) = AuthService::load_session()
                                        {
                                            current_session = refreshed_session;
                                        }
                                    }
                                    Err(err) => {
                                        // Perlengkapan may have replaced the shared refresh token while this
                                        // request was in flight (role switch: the old one is revoked), and a
                                        // 429/5xx/network error says nothing about the session. Logging out
                                        // here revokes the WHOLE server session, the other tab's fresh tokens
                                        // included, so only a refused token that is still the stored one ends it.
                                        let stored_now = AuthService::read_shared_refresh_token();
                                        match after_failed_renewal(
                                            refresh_token,
                                            stored_now.as_deref(),
                                            err.status,
                                            AuthService::is_session_valid(&current_session),
                                        ) {
                                            AfterFailedRenewal::RetryWithStoredToken => {
                                                continue 'monitor;
                                            }
                                            AfterFailedRenewal::KeepSession => {}
                                            AfterFailedRenewal::EndSession => {
                                                AuthService::broadcast_logout();
                                                AuthService::logout();
                                                set_user_session.set(None);
                                                set_show_timeout_warning.set(false);
                                                set_timeout_countdown.set(0);
                                                break;
                                            }
                                        }
                                    }
                                }
                            }

                            if let Some(expires_at) = current_session.expires_at {
                                let now = chrono::Utc::now().timestamp();
                                let time_until_expiry = expires_at - now;

                                if time_until_expiry > 0 && time_until_expiry <= 120 {
                                    set_show_timeout_warning.set(true);
                                    set_timeout_countdown.set(time_until_expiry);
                                } else {
                                    set_show_timeout_warning.set(false);
                                    set_timeout_countdown.set(0);
                                }
                            }
                        } else {
                            break;
                        }

                        if !is_active.load(Ordering::SeqCst) {
                            break;
                        }

                        for _ in 0..30 {
                            if !is_active.load(Ordering::SeqCst) {
                                break;
                            }
                            TimeoutFuture::new(1_000).await;

                            let current = timeout_countdown.get_untracked();
                            if current > 0 {
                                set_timeout_countdown.set(current - 1);
                                if current - 1 <= 0 {
                                    AuthService::broadcast_logout();
                                    AuthService::logout();
                                    set_user_session.set(None);
                                    set_show_timeout_warning.set(false);
                                    break 'monitor;
                                }
                            }
                        }
                    }
                });
            }
        });
    }
}

// ---- F0-B: sessions management page ----
pub mod sessions;
pub use sessions::*;
