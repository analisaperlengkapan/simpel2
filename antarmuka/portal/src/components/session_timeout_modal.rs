//! Session timeout warning modal component.

use crate::features::auth::{AuthService, UserSession};
use leptos::prelude::*;
use leptos::task::spawn_local;

#[component]
pub fn SessionTimeoutModal(
    show: ReadSignal<bool>,
    countdown: ReadSignal<i64>,
    user_session: ReadSignal<Option<UserSession>>,
    set_user_session: WriteSignal<Option<UserSession>>,
    set_show: WriteSignal<bool>,
    set_countdown: WriteSignal<i64>,
) -> impl IntoView {
    move || {
        if show.get() {
            let secs = countdown.get();
            let minutes = secs / 60;
            let seconds = secs % 60;

            Some(view! {
                <div
                    class="tirai"
                    role="dialog"
                    aria-modal="true"
                    aria-label="Peringatan sesi akan berakhir"
                >
                    <div class="dialog max-w-md">
                        <h3 class="text-lg font-semibold text-slate-50">"Sesi akan berakhir"</h3>
                        <p class="mb-6 mt-2 text-sm leading-6 text-slate-300">
                            "Sesi Anda berakhir dalam "
                            <span class="font-semibold tabular-nums text-danger-300">
                                {format!("{:02}:{:02}", minutes, seconds)}
                            </span> ". Perpanjang sesi supaya pekerjaan yang belum disimpan tidak hilang."
                        </p>

                        <div class="flex justify-end gap-2">
                            <button
                                on:click=move |_| set_show.set(false)
                                class="tombol tombol-garis"
                            >
                                "Tutup"
                            </button>
                            <button
                                on:click=move |_| {
                                    if let Some(session) = user_session.get()
                                        && let Some(refresh_token) = &session.refresh_token
                                    {
                                        let refresh_token = refresh_token.clone();
                                        spawn_local(async move {
                                            if let Ok(token_response) = AuthService::refresh_token(
                                                    &refresh_token,
                                                )
                                                .await
                                            {
                                                AuthService::update_session_token(&token_response);
                                                set_user_session.set(AuthService::load_session());
                                                set_show.set(false);
                                                set_countdown.set(0);
                                            }
                                        });
                                    }
                                }
                                class="tombol tombol-utama"
                            >
                                "Perpanjang sesi"
                            </button>
                        </div>
                    </div>
                </div>
            })
        } else {
            None
        }
    }
}
