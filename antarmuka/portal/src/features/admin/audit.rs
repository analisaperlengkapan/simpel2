//! Audit Logs Page (Admin)
//!
//! View, search, and filter security and activity audit logs.
//! REQ-PORTAL-015

use crate::components::feedback::{EmptyPanel, ErrorBanner, LoadingPanel};
use crate::components::halaman::Halaman;
use crate::components::layout::{KepalaHalaman, MainLayout, RemahAdmin};
use crate::utils::app_state::{use_api_client, use_main_layout_session_and_logout};
use crate::utils::authenc_api::{AuditLogEntry, AuditLogQuery};
use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::MAGNIFYING_GLASS;

/// Human-readable label for an audit `event_type`.
///
/// The backend emits SCREAMING_SNAKE enum tags (`AUTH_SUCCESS`, `TOKEN_REVOKE`,
/// …). Printing the tag straight into the table meant operators read raw wire
/// values — a defect the screenshot sweep flagged as `enum-mentah`. Unknown
/// values fall through unchanged so a newly added server event is still legible
/// rather than silently blanked.
fn event_label(event_type: &str) -> String {
    let label = match event_type {
        "AUTH_SUCCESS" | "LOGIN_SUCCESS" | "login" => "Login berhasil",
        "AUTH_FAILURE" | "LOGIN_FAILURE" | "login_failure" => "Login gagal",
        "AUTH_ATTEMPT" => "Percobaan login",
        "LOGOUT" | "logout" => "Logout",
        "TOKEN_REFRESH" => "Token diperbarui",
        "TOKEN_REVOKE" => "Token dicabut",
        "PASSWORD_CHANGE" => "Ganti kata sandi",
        "PASSWORD_RESET" => "Reset kata sandi",
        "MFA_ENROLL" => "MFA diaktifkan",
        "MFA_VERIFY" => "Verifikasi MFA",
        "USER_CREATE" | "user_create" => "Pengguna dibuat",
        "USER_UPDATE" => "Pengguna diubah",
        "USER_DELETE" | "user_delete" => "Pengguna dihapus",
        "USER_LOOKUP" => "Data pegawai MySIMKARI dilihat",
        "USER_SYNC" => "Akun diperbarui dari MySIMKARI",
        "ROLE_ASSIGN" => "Peran ditetapkan",
        "ROLE_REVOKE" => "Peran dicabut",
        "CLIENT_CREATE" => "Klien dibuat",
        "CLIENT_UPDATE" => "Klien diubah",
        "CLIENT_DELETE" => "Klien dihapus",
        "SESSION_TERMINATE" => "Sesi diakhiri",
        // Events added with the IAM audit trail and the security monitor. Without
        // labels these read as raw wire tags — and they are the ones an incident
        // reviewer most needs to read at a glance.
        "AUTHZ_FAILURE" => "Akses ditolak",
        "SUSPICIOUS_ACTIVITY" => "Aktivitas mencurigakan",
        "MFA_SETUP" => "MFA disiapkan",
        "PASSKEY_REGISTER" => "Passkey didaftarkan",
        "MFA_DISABLE" => "MFA dinonaktifkan",
        "MFA_BACKUP_CODES" => "Kode cadangan MFA dibuka",
        "ROLE_SWITCH" => "Peran aktif diganti",
        "MFA_ENABLE" => "MFA pengguna diaktifkan admin",
        other => return other.to_string(),
    };
    label.to_string()
}

/// A JSON value as plain text: nested objects become `a=1, b=2`, arrays become
/// comma-separated lists, and `null` (and anything made only of nulls) is dropped.
/// The payload used to print nested objects as raw JSON, braces, quotes and
/// `"satker_code":null` included.
fn plain_value(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Object(m) => {
            let parts: Vec<String> = m
                .iter()
                .filter_map(|(k, v)| plain_value(v).map(|text| format!("{k}={text}")))
                .collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        }
        serde_json::Value::Array(a) => {
            let parts: Vec<String> = a.iter().filter_map(plain_value).collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        }
        other => Some(other.to_string()),
    }
}

/// Render the audit `details` payload for a human.
///
/// The column holds a JSON object (`{"duration_ms":133,"ip":"…","method":"POST"}`)
/// rendered verbatim, which filled the table with punctuation and pushed the
/// meaningful fields off-screen. Flattened to `key: value` pairs separated by a
/// bullet, with the noise keys (byte-level request internals an operator does
/// not act on) dropped. Unparseable payloads are returned unchanged — the audit
/// trail is evidence, so nothing may be silently discarded.
fn event_details(details: Option<&str>) -> String {
    let Some(raw) = details.map(str::trim).filter(|s| !s.is_empty()) else {
        return "—".to_string();
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw) else {
        return raw.to_string();
    };
    // Keys already shown in a dedicated column, or addressable only to a
    // machine. `user_id` is the UUID the USER cell resolves to a username, so
    // repeating it here is the same identifier twice in one row; `ip` likewise
    // has its own column. `suspicious_indicators` is retained for the risk
    // engine's own consumers, not for this table.
    const NOISE: &[&str] = &[
        "suspicious_indicators",
        "user_agent",
        "request_id",
        "user_id",
        "ip",
        // The actor is the USER column. Their whole role list (six names for an
        // admin) sat in every admin-action row and was the widest thing in it.
        "actor",
    ];
    // Di layar hanya awalnya yang tampak sebelum barisnya dibuka, jadi isi perubahannya didahulukan
    // dan rincian permintaan HTTP menyusul.
    const TEKNIS: &[&str] = &["duration_ms", "method", "path", "status_code"];
    let (teknis, isi): (Vec<_>, Vec<_>) = map
        .iter()
        .filter(|(k, _)| !NOISE.contains(&k.as_str()))
        .partition(|(k, _)| TEKNIS.contains(&k.as_str()));
    let parts: Vec<String> = isi
        .into_iter()
        .chain(teknis)
        .filter_map(|(k, v)| plain_value(v).map(|value| format!("{k}: {value}")))
        .collect();
    if parts.is_empty() {
        return "—".to_string();
    }
    parts.join(" · ")
}

/// Name the actor behind an audit row.
///
/// The table rendered `user_id` — a UUID — which is unique but tells an
/// operator nothing; the API already joins `users` and ships `username`
/// alongside it. The id is kept only as a fallback for events whose user row
/// has since been deleted, where a UUID still beats an empty cell.
fn audit_actor(username: Option<&str>, user_id: Option<&str>) -> String {
    username
        .filter(|s| !s.trim().is_empty())
        .or(user_id)
        .unwrap_or("-")
        .to_string()
}

/// Audit logs page
#[component]
pub fn AuditLogsPage() -> impl IntoView {
    let api = use_api_client();

    let (logs, set_logs) = signal(Vec::<AuditLogEntry>::new());
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal(Option::<String>::None);
    let (event_type_filter, set_event_type_filter) = signal(String::new());
    let (user_filter, set_user_filter) = signal(String::new());
    let (page, set_page) = signal(1u32);
    let (total_pages, set_total_pages) = signal(1u32);

    let load_logs = {
        let api = api.clone();
        move || {
            let api = api.clone();
            set_loading.set(true);
            spawn_local(async move {
                let query = AuditLogQuery {
                    event_type: if event_type_filter.get().is_empty() {
                        None
                    } else {
                        Some(event_type_filter.get())
                    },
                    // Satu kotak cari akun: username atau ID, pelaku maupun akun yang terkena (peristiwa
                    // otomatis tak punya pelaku, jadi filter `user_id` tak menemukannya).
                    user_id: None,
                    akun: if user_filter.get().trim().is_empty() {
                        None
                    } else {
                        Some(user_filter.get().trim().to_string())
                    },
                    from_date: None,
                    to_date: None,
                    page: Some(page.get()),
                    per_page: Some(50),
                };

                match api.iam_query_audit_logs(&query).await {
                    Ok(paginated) => {
                        set_logs.set(paginated.data);
                        set_total_pages.set(paginated.total_pages);
                    }
                    Err(e) => set_error.set(Some(format!("Jejak audit tidak dapat dimuat: {}", e))),
                }
                set_loading.set(false);
            });
        }
    };

    {
        let load = load_logs.clone();
        Effect::new(move || {
            let _ = page.get();
            load();
        });
    }

    let handle_filter = {
        let load = load_logs.clone();
        move |ev: web_sys::SubmitEvent| {
            ev.prevent_default();

            // Only explicitly load if we are already on page 1.
            // If page > 1, setting page to 1 will trigger the Effect above.
            if page.get() == 1 {
                load();
            } else {
                set_page.set(1);
            }
        }
    };

    let (session, on_logout) = use_main_layout_session_and_logout();

    view! {
        <MainLayout user_session=session.clone() on_logout=on_logout>
            <RemahAdmin halaman="Jejak audit" />
            <KepalaHalaman
                judul="Jejak audit"
                keterangan="Riwayat login, perubahan akun, dan tindakan administrator."
            />

            {move || error.get().map(|msg| view! { <ErrorBanner message=msg /> })}

            // Filters
            <form on:submit=handle_filter class="mb-4 flex flex-wrap items-end gap-3">
                <div class="w-full sm:w-64">
                    <label class="label-isian mb-1" for="audit-akun">
                        "Akun"
                    </label>
                    <input
                        id="audit-akun"
                        type="text"
                        prop:value=user_filter
                        on:input=move |ev| set_user_filter.set(event_target_value(&ev))
                        data-testid="audit-akun-filter"
                        placeholder="Nama pengguna atau ID"
                        class="isian w-full"
                    />
                </div>
                <div class="w-full sm:w-56">
                    <label class="label-isian mb-1" for="audit-peristiwa">
                        "Peristiwa"
                    </label>
                    <select
                        id="audit-peristiwa"
                        on:change=move |ev| set_event_type_filter.set(event_target_value(&ev))
                        class="isian w-full"
                    >
                        <option value="">"Semua peristiwa"</option>
                        <option value="login">"Login berhasil"</option>
                        <option value="login_failure">"Login gagal"</option>
                        <option value="logout">"Logout"</option>
                        <option value="token_refresh">"Token diperbarui"</option>
                        <option value="password_change">"Ganti kata sandi"</option>
                        <option value="mfa_enable">"MFA diaktifkan"</option>
                        <option value="mfa_disable">"MFA dinonaktifkan"</option>
                        <option value="user_create">"Pengguna dibuat"</option>
                        <option value="user_update">"Pengguna diubah"</option>
                        <option value="user_delete">"Pengguna dihapus"</option>
                        <option value="webauthn_register">"Passkey didaftarkan"</option>
                    </select>
                </div>
                <button type="submit" class="tombol tombol-garis">
                    <AppIcon icon=MAGNIFYING_GLASS />
                    "Cari"
                </button>
            </form>

            // Logs table
            <div class="kartu overflow-hidden">
                <Show
                    when=move || !loading.get()
                    fallback=|| view! { <LoadingPanel message="Memuat jejak audit…" /> }
                >
                    <div class="overflow-x-auto">
                        <table class="tabel">
                            <thead>
                                <tr>
                                    <th scope="col">"Waktu"</th>
                                    <th scope="col">"Peristiwa"</th>
                                    <th scope="col">"Pelaku"</th>
                                    <th scope="col">"Akun terkena"</th>
                                    <th scope="col">"IP"</th>
                                    <th scope="col">"Detail"</th>
                                </tr>
                            </thead>
                            <tbody>
                                <For
                                    each=move || logs.get()
                                    key=|l| l.id.clone()
                                    children=move |log_entry| {
                                        let event_class = match log_entry.event_type.as_str() {
                                            "AUTH_FAILURE" | "LOGIN_FAILURE" | "login_failure"
                                            | "USER_DELETE" | "user_delete" | "AUTHZ_FAILURE"
                                            | "SUSPICIOUS_ACTIVITY" | "MFA_DISABLE" => {
                                                "lencana-bahaya"
                                            }
                                            "AUTH_SUCCESS" | "LOGIN_SUCCESS" | "login" | "USER_CREATE"
                                            | "user_create" => "lencana-baik",
                                            "LOGOUT" | "logout" => "",
                                            _ => "lencana-info",
                                        };
                                        view! {
                                            <tr>
                                                <td class="whitespace-nowrap tabular-nums text-slate-400">
                                                    {lib_ui::utils::format_iso_local(&log_entry.timestamp)}
                                                </td>
                                                <td>
                                                    <span class=format!(
                                                        "lencana {}",
                                                        event_class,
                                                    )>{event_label(&log_entry.event_type)}</span>
                                                </td>
                                                <td>
                                                    {audit_actor(
                                                        log_entry.username.as_deref(),
                                                        log_entry.user_id.as_deref(),
                                                    )}
                                                </td>
                                                <td
                                                    data-testid="audit-target"
                                                >
                                                    {audit_actor(
                                                        log_entry.target_username.as_deref(),
                                                        log_entry.target_user_id.as_deref(),
                                                    )}
                                                </td>
                                                <td class="font-mono text-xs text-slate-400">
                                                    {log_entry
                                                        .ip_address
                                                        .clone()
                                                        .unwrap_or_else(|| "-".to_string())}
                                                </td>
                                                <td class="text-xs text-slate-400">
                                                    <details class="group w-56 sm:w-72">
                                                        <summary class="cursor-pointer list-none truncate group-open:whitespace-normal group-open:break-words">
                                                            {event_details(log_entry.details.as_deref())}
                                                        </summary>
                                                    </details>
                                                </td>
                                            </tr>
                                        }
                                    }
                                />
                            </tbody>
                        </table>
                    </div>

                    <Show when=move || logs.get().is_empty()>
                        <div class="m-4">
                            <EmptyPanel
                                title="Tidak ada peristiwa"
                                message="Tidak ada peristiwa yang cocok dengan saringan ini."
                            />
                        </div>
                    </Show>

                    <Show when=move || { total_pages.get() > 1 }>
                        <Halaman page=page total=total_pages on_page=set_page />
                    </Show>
                </Show>
            </div>
        </MainLayout>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_objects_read_as_plain_text_and_the_actor_is_left_to_the_user_column() {
        let raw = r#"{"actor":{"roles":["admin","operator_satker"],"username":"199203142014031001"},
                      "change":{"enabled":false,"satker_code":null,"fields":["enabled"]},
                      "method":"PUT","status_code":200}"#;
        let text = event_details(Some(raw));
        assert!(!text.contains("actor"), "{text}");
        assert!(
            !text.contains('{') && !text.contains('"'),
            "no raw JSON: {text}"
        );
        assert!(!text.contains("null"), "{text}");
        assert!(
            text.contains("change: enabled=false, fields=enabled"),
            "{text}"
        );
        assert!(
            text.contains("method: PUT") && text.contains("status_code: 200"),
            "{text}"
        );
    }

    #[test]
    fn an_object_of_only_nulls_disappears() {
        assert_eq!(event_details(Some(r#"{"change":{"a":null}}"#)), "—");
    }

    #[test]
    fn unparseable_and_empty_payloads_are_kept_or_dashed() {
        assert_eq!(
            event_details(Some("plain text, not json")),
            "plain text, not json"
        );
        assert_eq!(event_details(Some("  ")), "—");
        assert_eq!(event_details(None), "—");
    }
}
