//! Pemakaian BMN detail — permit lifecycle surface.

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::use_params_map;
use lib_ui::components::DateInput;
use lib_ui::components::icon::AppIcon;
use lib_ui::hooks::LatestOnly;
use lib_ui::utils::formatters::format_rentang_tanggal;
use phosphor_leptos::{ARROW_LEFT, FILE_PDF, PROHIBIT, REPEAT, WARNING, X};
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlTextAreaElement};

use crate::api::error::AppError;
use crate::api::pemakaian_bmn::{
    self, IzinPemakaianDetailResponse, PemakaianWorkflowTransitionInfo, RenewPermitRequest,
    RevokePermitRequest,
};
use crate::components::layout::{
    EmptyState, ErrorState, InfoField, LoadingState, PageBreadcrumb, PageLayout, SectionCard,
};
use crate::components::status_badge::status_tone_classes;
use crate::routes::path;

#[component]
pub fn PemakaianBmnDetailPage() -> impl IntoView {
    let params = use_params_map();
    let id_signal = Signal::derive(move || params.with(|p| p.get("id").unwrap_or_default()));

    let (detail, set_detail) = signal::<Option<IzinPemakaianDetailResponse>>(None);
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal::<Option<AppError>>(None);
    let (reload_tick, set_reload_tick) = signal(0_u32);
    let (action_msg, set_action_msg) = signal::<Option<(bool, String)>>(None);
    let (show_revoke, set_show_revoke) = signal(false);
    let (show_renew, set_show_renew) = signal(false);
    let (revoke_reason, set_revoke_reason) = signal::<String>(String::new());
    let (renew_start, set_renew_start) = signal::<String>(String::new());
    let (renew_end, set_renew_end) = signal::<String>(String::new());
    let (renew_keperluan, set_renew_keperluan) = signal::<String>(String::new());
    let (submitting, set_submitting) = signal(false);
    // Pindah dari satu id ke id lain selagi permintaan pertama belum selesai tak boleh
    // menampilkan record pertama di bawah URL yang kedua. Tiket diambil di AWAL efek,
    // sebelum cabang id kosong, supaya cabang itu pun membatalkan jawaban yang tertunda.
    // Lihat `lib_ui::hooks::use_latest`.
    let latest = LatestOnly::new();

    Effect::new(move |_| {
        let _ = reload_tick.get();
        let id = id_signal.get();
        let ticket = latest.ticket();
        if id.is_empty() {
            set_loading.set(false);
            set_error.set(Some(AppError::not_found("Id izin tidak diberikan.")));
            return;
        }
        set_loading.set(true);
        set_error.set(None);
        spawn_local(async move {
            let result = pemakaian_bmn::fetch_pemakaian_bmn_detail(&id).await;
            if !latest.is_current(ticket) {
                return;
            }
            match result {
                Ok(resp) => set_detail.set(Some(resp.data)),
                Err(e) => set_error.set(Some(e)),
            }
            set_loading.set(false);
        });
    });

    let reload = move || set_reload_tick.update(|t| *t += 1);

    let open_revoke = move |_| {
        set_revoke_reason.set(String::new());
        set_show_revoke.set(true);
    };
    let close_revoke = move |_| set_show_revoke.set(false);

    let submit_revoke = move |_| {
        let id = id_signal.get();
        let reason = revoke_reason.get();
        if reason.trim().is_empty() {
            set_action_msg.set(Some((false, "Alasan pencabutan wajib diisi.".to_string())));
            return;
        }
        set_submitting.set(true);
        spawn_local(async move {
            match pemakaian_bmn::revoke_pemakaian_bmn(&id, RevokePermitRequest { alasan: reason })
                .await
            {
                Ok(_) => {
                    set_action_msg.set(Some((true, "Izin berhasil dicabut.".to_string())));
                    set_show_revoke.set(false);
                    set_reload_tick.update(|t| *t += 1);
                }
                Err(e) => {
                    set_action_msg.set(Some((false, e.user_message())));
                }
            }
            set_submitting.set(false);
        });
    };

    let open_renew = move |_| {
        set_renew_start.set(String::new());
        set_renew_end.set(String::new());
        set_renew_keperluan.set(String::new());
        set_show_renew.set(true);
    };
    let close_renew = move |_| set_show_renew.set(false);

    let submit_renew = move |_| {
        let id = id_signal.get();
        let start = renew_start.get();
        let end = renew_end.get();
        let keperluan = renew_keperluan.get();
        if start.is_empty() || end.is_empty() || keperluan.trim().is_empty() {
            set_action_msg.set(Some((
                false,
                "Tanggal mulai, selesai, dan keperluan wajib diisi.".to_string(),
            )));
            return;
        }
        set_submitting.set(true);
        spawn_local(async move {
            match pemakaian_bmn::renew_pemakaian_bmn(
                &id,
                RenewPermitRequest {
                    tanggal_mulai: start,
                    tanggal_selesai: end,
                    keperluan,
                },
            )
            .await
            {
                Ok(_) => {
                    set_action_msg.set(Some((true, "Izin berhasil diperpanjang.".to_string())));
                    set_show_renew.set(false);
                    set_reload_tick.update(|t| *t += 1);
                }
                Err(e) => {
                    set_action_msg.set(Some((false, e.user_message())));
                }
            }
            set_submitting.set(false);
        });
    };

    let breadcrumbs = vec![
        PageBreadcrumb::new("Dasbor", path::DASHBOARD),
        PageBreadcrumb::new("Pemakaian BMN", path::PENGELOLAAN_PEMAKAIAN),
        PageBreadcrumb::leaf("Detail"),
    ];

    view! {
        <PageLayout
            title="Detail izin pemakaian"
            description="Data izin, sisa waktu, dan tindakan yang tersedia."
            breadcrumbs=breadcrumbs
            actions=Box::new(move || {
                view! {
                    <A
                        href=path::PENGELOLAAN_PEMAKAIAN
                        attr:class="tombol tombol-garis tombol-kecil"
                    >
                        <AppIcon icon=ARROW_LEFT />
                        "Kembali"
                    </A>
                }
                    .into_any()
            })
        >
            {move || {
                if let Some((ok, msg)) = action_msg.get() {
                    let tone = if ok {
                        "pesan-baik"
                    } else {
                        "pesan-bahaya"
                    };
                    view! {
                        <div class=format!("pesan {tone}") role="status">
                            {msg}
                        </div>
                    }
                        .into_any()
                } else {
                    view! { <div class="hidden"></div> }.into_any()
                }
            }}

            {move || {
                if loading.get() && detail.get().is_none() {
                    view! { <LoadingState message="Memuat detail izin…" /> }.into_any()
                } else if let Some(err) = error.get() {
                    view! { <ErrorState error=err on_retry=Box::new(move || reload()) /> }
                        .into_any()
                } else if let Some(d) = detail.get() {
                    view! {
                        <DetailBody
                            detail=d
                            set_action_msg=set_action_msg
                            set_reload_tick=set_reload_tick
                            on_renew=open_renew
                            on_revoke=open_revoke
                        />
                    }
                        .into_any()
                } else {
                    view! {
                        <EmptyState
                            title="Izin tidak ditemukan"
                            description="Permohonan izin tidak tersedia dalam basis data."
                            icon="fas fa-folder-open"
                        />
                    }
                        .into_any()
                }
            }}

            <Show when=move || show_revoke.get()>
                <RevokeModal
                    reason=revoke_reason
                    set_reason=set_revoke_reason
                    submitting=submitting
                    on_close=close_revoke
                    on_submit=submit_revoke
                />
            </Show>

            <Show when=move || show_renew.get()>
                <RenewModal
                    start=renew_start
                    end=renew_end
                    keperluan=renew_keperluan
                    set_start=set_renew_start
                    set_end=set_renew_end
                    set_keperluan=set_renew_keperluan
                    submitting=submitting
                    on_close=close_renew
                    on_submit=submit_renew
                />
            </Show>
        </PageLayout>
    }
}

#[component]
fn DetailBody(
    detail: IzinPemakaianDetailResponse,
    set_action_msg: WriteSignal<Option<(bool, String)>>,
    set_reload_tick: WriteSignal<u32>,
    on_renew: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
    on_revoke: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
) -> impl IntoView {
    let izin = detail.izin.clone();
    let transitions = detail.allowed_transitions.clone();
    let permit_id = izin.id.clone();
    let permit_version = izin.version;
    let status = izin.status.clone();
    let id_sk = permit_id.clone();
    let is_active = status == "ACTIVE" || status == "APPROVED";
    // The SK is for a permit in force. An APPROVED one has its number but may never go live (a
    // renewal whose predecessor another renewal already replaced is approved and then refused
    // activation), and a numbered SK for it would read as a valid one.
    let sk_terbit = status == "ACTIVE";
    let can_revoke = is_active;
    let can_renew = is_active;

    // A permit has no number until it is issued: a draft read "Izin #-", which looks like a
    // number that failed to load.
    let judul_izin = match izin.nomor_izin.as_deref().filter(|n| !n.trim().is_empty()) {
        Some(n) => format!("Izin #{n}"),
        None => "Izin (belum bernomor)".to_string(),
    };
    let periode = format_rentang_tanggal(&izin.tanggal_mulai, &izin.tanggal_selesai);
    let pemohon_nama = izin.pegawai_nama.clone();
    let pemohon_nip = izin.pegawai_nip.clone();
    let pemohon_satker = izin.pegawai_satker_nama.clone();
    let keperluan = izin.keperluan.clone();
    let items = izin.bmn_items.clone();
    let jumlah_bmn = items.len();
    let diganti_oleh = izin.superseded_by_id.clone();

    let days = detail.days_until_expiry;
    let expiring_soon = detail.is_expiring_soon;

    view! {
        <LifecycleSummary
            status_label=izin.status_label.clone()
            status_tone=izin.status_tone.clone()
            days=days
            expiring_soon=expiring_soon
            periode=periode.clone()
            can_renew=can_renew
            can_revoke=can_revoke
            on_renew=on_renew
            on_revoke=on_revoke
        />

        <SatkerApprovalActions
            id=permit_id
            from_state=status.clone()
            version=permit_version
            transitions=transitions
            set_action_msg=set_action_msg
            set_reload_tick=set_reload_tick
        />

        <SectionCard
            title=judul_izin
            description="Informasi umum permohonan."
        >
            {sk_terbit
                .then(|| {
                    let id_sk = id_sk.clone();
                    view! {
                        <div class="mb-4">
                            <button
                                type="button"
                                data-testid="unduh-sk-izin"
                                class="tombol tombol-garis tombol-kecil"
                                on:click=move |_| unduh_sk_izin(id_sk.clone(), set_action_msg)
                            >
                                <AppIcon icon=FILE_PDF />
                                "Unduh SK izin (PDF)"
                            </button>
                        </div>
                    }
                })}
            <dl class="rincian">
                <InfoField label="Pemohon" value=pemohon_nama />
                <InfoField label="NIP" value=pemohon_nip />
                <InfoField label="Satker" value=pemohon_satker />
                <InfoField label="Periode izin" value=periode.clone() />
                <InfoField label="Jumlah BMN" value=jumlah_bmn.to_string() />
                <InfoField label="Keperluan" value=keperluan lebar=true />
            </dl>
            {diganti_oleh
                .map(|id| {
                    let href = crate::routes::url::pemakaian_detail(&id);
                    view! {
                        // A renewal that became ACTIVE revoked this permit as
                        // replaced (V014). Say so, and point at the one in force.
                        <p
                            data-testid="izin-digantikan"
                            class="pesan pesan-awas mt-4"
                        >
                            "Izin ini telah digantikan oleh perpanjangannya. "
                            <a href=href class="underline">"Lihat izin yang berlaku"</a>
                        </p>
                    }
                })}
        </SectionCard>

        // Every BMN on the permit, in SK order. It used to be three fields
        // naming the first asset only — the rest were held with nothing on
        // screen, the same way the SK printed only the first.
        <SectionCard
            title="Daftar BMN".to_string()
            description="BMN yang diizinkan, dengan urutan yang sama seperti di halaman 2 SK."
        >
            <div class="overflow-x-auto">
                <table data-testid="tabel-bmn-izin" class="tabel">
                    <thead>
                        <tr>
                            <th>"No"</th>
                            <th>"BMN"</th>
                            <th>"Jenis"</th>
                            <th>"Kode barang / NUP"</th>
                            <th>"Keterangan"</th>
                            <th>"Jangka waktu"</th>
                        </tr>
                    </thead>
                    <tbody>
                        {items
                            .into_iter()
                            .map(|it| {
                                let keterangan = keterangan_item(&it);
                                view! {
                                    <tr>
                                        <td class="tabular-nums">{it.urutan}</td>
                                        <td>
                                            <div>{it.bmn_nama_barang.clone()}</div>
                                            {it.bmn_merk.clone().map(|m| view! {
                                                <div class="text-xs text-slate-500">{m}</div>
                                            })}
                                        </td>
                                        <td>
                                            {lib_perlengkapan::jenis_bmn::label_jenis_bmn(&it.jenis_bmn)}
                                        </td>
                                        <td class="tabular-nums">
                                            {format!("{} / {}", it.bmn_kode_barang, it.bmn_nup)}
                                        </td>
                                        <td class="text-slate-400">{keterangan}</td>
                                        <td class="tabular-nums">
                                            {format_rentang_tanggal(&it.tanggal_mulai, &it.tanggal_selesai)}
                                        </td>
                                    </tr>
                                }
                            })
                            .collect_view()}
                    </tbody>
                </table>
            </div>
        </SectionCard>
    }
}

/// The kind-specific identifiers of one item, as one line: plate and BPKB for a
/// vehicle, address and area for housing, serial number for IT, then where it
/// is used. Blank parts are skipped rather than printed as "-".
fn keterangan_item(it: &crate::api::pemakaian_bmn::PemakaianBmnItem) -> String {
    let mut bagian: Vec<String> = Vec::new();
    if let Some(v) = &it.no_polisi {
        bagian.push(format!("No. Polisi {v}"));
    }
    if let Some(v) = &it.no_bpkb {
        bagian.push(format!("BPKB {v}"));
    }
    if let Some(v) = &it.alamat {
        bagian.push(v.clone());
    }
    if let Some(v) = it.luas_tanah {
        bagian.push(format!("Tanah {v} m²"));
    }
    if let Some(v) = it.luas_bangunan {
        bagian.push(format!("Bangunan {v} m²"));
    }
    if let Some(v) = &it.serial_number {
        bagian.push(format!("SN {v}"));
    }
    if let Some(v) = &it.lokasi_pemakaian {
        bagian.push(format!("Lokasi: {v}"));
    }
    if bagian.is_empty() {
        "-".to_string()
    } else {
        bagian.join(" · ")
    }
}

/// The satker-internal approval chain, rendered from what the backend says
/// this caller may do next.
///
/// `allowed_transitions` arrives already narrowed twice — by the workflow
/// config, then by `PemakaianBmnPolicy` against the caller's role — and each
/// entry carries its own imperative label. So there is deliberately no role
/// check here: duplicating the policy in the browser is how a UI ends up
/// offering a button the API answers 403 to.
///
/// Revoke and renew keep their own controls on [`LifecycleSummary`]; they are
/// lifecycle operations on an already-active permit, not approval steps.
#[component]
fn SatkerApprovalActions(
    id: String,
    from_state: String,
    version: i32,
    transitions: Vec<PemakaianWorkflowTransitionInfo>,
    set_action_msg: WriteSignal<Option<(bool, String)>>,
    set_reload_tick: WriteSignal<u32>,
) -> impl IntoView {
    let actionable: Vec<PemakaianWorkflowTransitionInfo> = transitions
        .into_iter()
        .filter(|t| t.status != "REVOKED")
        .collect();

    if actionable.is_empty() {
        return ().into_any();
    }

    let (catatan, set_catatan) = signal(String::new());
    let (submitting, set_submitting) = signal(false);
    let needs_comment = actionable.iter().any(|t| t.requires_comment);

    view! {
        <SectionCard
            title="Tindakan persetujuan"
            description="Alur persetujuan internal satuan kerja."
        >
            <Show when=move || needs_comment>
                <div class="mb-3">
                    <label
                        for="catatan-satker"
                        class="text-xs text-slate-500"
                    >
                        "Catatan revisi"
                    </label>
                    <textarea
                        id="catatan-satker"
                        rows="2"
                        placeholder="Jelaskan apa yang perlu diperbaiki operator (minimal 10 karakter)"
                        prop:value=move || catatan.get()
                        on:input=move |ev| {
                            let el = ev.target().unwrap().unchecked_into::<HtmlTextAreaElement>();
                            set_catatan.set(el.value());
                        }
                        class="isian mt-1 w-full"
                    />
                </div>
            </Show>

            <div class="flex flex-wrap gap-2">
                <For
                    each=move || actionable.clone()
                    key=|t| t.status.clone()
                    let:transition
                >
                    {
                        let id = id.clone();
                        let from_state = from_state.clone();
                        let to_state = transition.status.clone();
                        let requires_comment = transition.requires_comment;
                        let on_click = move |_| {
                            let catatan_now = catatan.get();
                            // The backend enforces a 10-char minimum; checking here
                            // turns a 400 round-trip into immediate feedback. The
                            // server stays the authority either way.
                            if requires_comment && catatan_now.trim().len() < 10 {
                                set_action_msg
                                    .set(
                                        Some((
                                            false,
                                            "Catatan revisi wajib diisi, minimal 10 karakter."
                                                .to_string(),
                                        )),
                                    );
                                return;
                            }
                            let catatan_opt = if catatan_now.trim().is_empty() {
                                None
                            } else {
                                Some(catatan_now)
                            };
                            let (id, from_state, to_state) = (
                                id.clone(),
                                from_state.clone(),
                                to_state.clone(),
                            );
                            set_submitting.set(true);
                            spawn_local(async move {
                                let result = dispatch_satker_action(
                                        &id,
                                        &from_state,
                                        &to_state,
                                        version,
                                        catatan_opt,
                                    )
                                    .await;
                                match result {
                                    Ok(msg) => {
                                        set_action_msg.set(Some((true, msg)));
                                        set_catatan.set(String::new());
                                        set_reload_tick.update(|t| *t += 1);
                                    }
                                    Err(e) => set_action_msg.set(Some((false, e.user_message()))),
                                }
                                set_submitting.set(false);
                            });
                        };
                        view! {
                            <button
                                type="button"
                                on:click=on_click
                                disabled=move || submitting.get()
                                class="tombol tombol-utama tombol-kecil"
                            >
                                {transition.action_label.clone()}
                            </button>
                        }
                    }
                </For>
            </div>
        </SectionCard>
    }
        .into_any()
}

/// Fetch the permit's SK Izin PDF with the JWT and hand the bytes to the browser as a download.
/// A failure is said on the page's banner, not only in the console.
#[cfg(target_arch = "wasm32")]
fn unduh_sk_izin(id: String, set_action_msg: WriteSignal<Option<(bool, String)>>) {
    use web_sys::{Blob, BlobPropertyBag, Url};

    spawn_local(async move {
        let bytes = match pemakaian_bmn::unduh_sk_izin_pdf(&id).await {
            Ok(b) => b,
            Err(e) => {
                set_action_msg.set(Some((false, e.user_message())));
                return;
            }
        };
        let array = js_sys::Uint8Array::from(bytes.as_slice());
        let parts = js_sys::Array::new();
        parts.push(&array);
        let opts = BlobPropertyBag::new();
        opts.set_type("application/pdf");
        let Ok(blob) = Blob::new_with_u8_array_sequence_and_options(&parts, &opts) else {
            set_action_msg.set(Some((
                false,
                "Berkas SK tidak dapat disiapkan.".to_string(),
            )));
            return;
        };
        let Ok(url) = Url::create_object_url_with_blob(&blob) else {
            set_action_msg.set(Some((
                false,
                "Berkas SK tidak dapat disiapkan.".to_string(),
            )));
            return;
        };
        if let Some(doc) = web_sys::window().and_then(|w| w.document())
            && let Ok(a) = doc.create_element("a")
        {
            let a: web_sys::HtmlAnchorElement = a.unchecked_into();
            a.set_href(&url);
            a.set_download(&format!("SK-Izin-Pemakaian-BMN-{id}.pdf"));
            a.click();
        }
        let _ = Url::revoke_object_url(&url);
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn unduh_sk_izin(_id: String, _set_action_msg: WriteSignal<Option<(bool, String)>>) {}

/// Route a satker approval move to the endpoint that owns it.
///
/// Keyed on the (from, to) pair, mirroring `PemakaianBmnAction::for_transition`
/// on the server. The target alone is not enough: BOTH return paths land in
/// `REVISI_OPERATOR`, and it is the SOURCE state that says which role is
/// returning — validator from `SUBMITTED`, approver from
/// `SUBMITTED_APPROVER_SATKER`. Deciding from the pair keeps every error
/// meaningful; calling one endpoint and retrying the other on failure would
/// swallow a real rejection (a stale `expected_version`, say) and report it as
/// the wrong thing.
async fn dispatch_satker_action(
    id: &str,
    from_state: &str,
    to_state: &str,
    version: i32,
    catatan: Option<String>,
) -> Result<String, AppError> {
    match (from_state, to_state) {
        ("SUBMITTED", "SUBMITTED_APPROVER_SATKER") => {
            pemakaian_bmn::validator_satker_action(id, "forward", version, catatan).await?;
            Ok("Izin diteruskan ke Approver Satker.".to_string())
        }
        ("SUBMITTED", "REVISI_OPERATOR") => {
            pemakaian_bmn::validator_satker_action(id, "return", version, catatan).await?;
            Ok("Izin dikembalikan ke Operator untuk revisi.".to_string())
        }
        ("SUBMITTED_APPROVER_SATKER", "APPROVED") => {
            pemakaian_bmn::approver_satker_action(id, "approve", version, catatan).await?;
            Ok("Izin pemakaian BMN disetujui.".to_string())
        }
        ("SUBMITTED_APPROVER_SATKER", "REVISI_OPERATOR") => {
            pemakaian_bmn::approver_satker_action(id, "return", version, catatan).await?;
            Ok("Izin dikembalikan ke Operator untuk revisi.".to_string())
        }
        ("REVISI_OPERATOR", "SUBMITTED") => {
            pemakaian_bmn::resubmit_pemakaian_bmn(id, version).await?;
            Ok("Izin diajukan ulang ke Validator Satker.".to_string())
        }
        // The two moves with no endpoint of their own, which the server serves through the
        // generic transition and checks against the same policy.
        ("DRAFT", "SUBMITTED") => {
            pemakaian_bmn::transisi_pemakaian_bmn(id, to_state).await?;
            Ok("Izin diajukan ke Validator Satker.".to_string())
        }
        ("DRAFT" | "REVISI_OPERATOR", "CANCELLED") => {
            pemakaian_bmn::transisi_pemakaian_bmn(id, to_state).await?;
            Ok("Usulan izin dibatalkan.".to_string())
        }
        (from, to) => Err(AppError::Unknown(format!(
            "Transisi '{}' → '{}' tidak dikenali oleh antarmuka.",
            from, to
        ))),
    }
}

#[component]
fn LifecycleSummary(
    status_label: String,
    status_tone: String,
    days: Option<i64>,
    expiring_soon: bool,
    periode: String,
    can_renew: bool,
    can_revoke: bool,
    on_renew: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
    on_revoke: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
) -> impl IntoView {
    let status_tone = status_tone_classes(&status_tone);

    let countdown = match days {
        Some(d) if d < 0 => (format!("Lewat {} hari", -d), "text-danger-300"),
        Some(0) => ("Berakhir hari ini".to_string(), "text-warning-300"),
        Some(d) if d <= 7 => (format!("{} hari lagi", d), "text-warning-300"),
        Some(d) => (format!("{} hari lagi", d), "text-slate-300"),
        None => ("—".to_string(), "text-slate-500"),
    };

    // Angkanya diambil dari `days`, bukan ditulis tetap: backend menyalakan
    // `expiring_soon` untuk jendela 30 hari, dan kalimat "dalam 7 hari" yang
    // dulu tertulis di sini keliru bagi izin yang masih 20 hari lagi.
    let warning_banner = expiring_soon.then(|| {
        let kalimat = match days {
            Some(0) => "Izin berakhir hari ini.".to_string(),
            Some(d) => format!("Izin akan berakhir dalam {d} hari."),
            None => "Izin akan segera berakhir.".to_string(),
        };
        view! {
            <div class="pesan pesan-awas mt-3">
                <span class="mt-0.5 text-warning-300">
                    <AppIcon icon=WARNING />
                </span>
                <span data-testid="banner-akan-berakhir">
                    {kalimat}
                    " Pertimbangkan perpanjangan sebelum masa aktif habis."
                </span>
            </div>
        }
    });

    view! {
        <SectionCard
            title="Masa berlaku"
            description="Status dan sisa waktu izin."
            actions=Box::new(move || {
                view! {
                    <button
                        type="button"
                        on:click=on_renew
                        disabled=!can_renew
                        class="tombol tombol-utama tombol-kecil"
                    >
                        <AppIcon icon=REPEAT />
                        "Perpanjang"
                    </button>
                    <button
                        type="button"
                        on:click=on_revoke
                        disabled=!can_revoke
                        class="tombol tombol-bahaya tombol-kecil"
                    >
                        <AppIcon icon=PROHIBIT />
                        "Cabut izin"
                    </button>
                }
                    .into_any()
            })
        >
            <dl class="rincian">
                <div>
                    <dt>"Status"</dt>
                    <dd>
                        <span class=format!("lencana {status_tone}")>{status_label}</span>
                    </dd>
                </div>
                <div>
                    <dt>"Periode"</dt>
                    <dd class="tabular-nums">{periode}</dd>
                </div>
                <div>
                    <dt>"Sisa waktu"</dt>
                    <dd class=format!("font-semibold {}", countdown.1)>{countdown.0}</dd>
                </div>
            </dl>
            {warning_banner}
        </SectionCard>
    }
}

#[component]
fn RevokeModal(
    reason: ReadSignal<String>,
    set_reason: WriteSignal<String>,
    submitting: ReadSignal<bool>,
    on_close: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
    on_submit: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
) -> impl IntoView {
    let on_reason = move |ev: Event| {
        if let Some(target) = ev
            .target()
            .and_then(|t| t.dyn_into::<HtmlTextAreaElement>().ok())
        {
            set_reason.set(target.value());
        }
    };
    view! {
        <div class="tirai">
            <div class="dialog max-w-md">
                <header class="flex items-start justify-between gap-3">
                    <div>
                        <h2 class="text-base font-semibold text-slate-50">"Cabut izin pemakaian"</h2>
                        <p class="mt-1 text-xs text-slate-400">
                            "Berikan alasan pencabutan. Aksi ini mengubah status izin menjadi REVOKED."
                        </p>
                    </div>
                    <button
                        type="button"
                        on:click=on_close
                        class="tombol tombol-garis tombol-kecil"
                    >
                        <AppIcon icon=X />
                    </button>
                </header>
                <textarea
                    class="isian mt-4 w-full"
                    rows="4"
                    placeholder="Tuliskan alasan pencabutan…"
                    on:input=on_reason
                    prop:value=move || reason.get()
                ></textarea>
                <div class="mt-4 flex justify-end gap-2">
                    <button
                        type="button"
                        on:click=on_close
                        class="tombol tombol-garis tombol-kecil"
                    >
                        "Batal"
                    </button>
                    <button
                        type="button"
                        on:click=on_submit
                        disabled=move || submitting.get()
                        class="tombol tombol-bahaya tombol-kecil"
                    >
                        <AppIcon icon=PROHIBIT />
                        {move || if submitting.get() { "Memproses…" } else { "Cabut" }}
                    </button>
                </div>
            </div>
        </div>
    }
}

#[component]
fn RenewModal(
    start: ReadSignal<String>,
    end: ReadSignal<String>,
    keperluan: ReadSignal<String>,
    set_start: WriteSignal<String>,
    set_end: WriteSignal<String>,
    set_keperluan: WriteSignal<String>,
    submitting: ReadSignal<bool>,
    on_close: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
    on_submit: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
) -> impl IntoView {
    let on_keperluan = move |ev: Event| {
        if let Some(target) = ev
            .target()
            .and_then(|t| t.dyn_into::<HtmlTextAreaElement>().ok())
        {
            set_keperluan.set(target.value());
        }
    };
    view! {
        <div class="tirai">
            <div class="dialog max-w-md">
                <header class="flex items-start justify-between gap-3">
                    <div>
                        <h2 class="text-base font-semibold text-slate-50">"Perpanjang izin"</h2>
                        <p class="mt-1 text-xs text-slate-400">
                            "Tentukan periode perpanjangan dan keperluan lanjutannya."
                        </p>
                    </div>
                    <button
                        type="button"
                        on:click=on_close
                        class="tombol tombol-garis tombol-kecil"
                    >
                        <AppIcon icon=X />
                    </button>
                </header>
                <div class="mt-4 grid gap-3 sm:grid-cols-2">
                    <label class="flex flex-col gap-1">
                        <span class="text-xs text-slate-400">
                            "Tanggal mulai"
                        </span>
                        <DateInput
                            aria_label="Tanggal mulai"
                            value=move || start.get()
                            on_change=move |v: String| set_start.set(v)
                        />
                    </label>
                    <label class="flex flex-col gap-1">
                        <span class="text-xs text-slate-400">
                            "Tanggal selesai"
                        </span>
                        <DateInput
                            aria_label="Tanggal selesai"
                            value=move || end.get()
                            on_change=move |v: String| set_end.set(v)
                        />
                    </label>
                </div>
                <label class="mt-3 flex flex-col gap-1">
                    <span class="text-xs text-slate-400">
                        "Keperluan"
                    </span>
                    <textarea
                        class="isian"
                        rows="3"
                        placeholder="Alasan perpanjangan izin…"
                        on:input=on_keperluan
                        prop:value=move || keperluan.get()
                    ></textarea>
                </label>
                <div class="mt-4 flex justify-end gap-2">
                    <button
                        type="button"
                        on:click=on_close
                        class="tombol tombol-garis tombol-kecil"
                    >
                        "Batal"
                    </button>
                    <button
                        type="button"
                        on:click=on_submit
                        disabled=move || submitting.get()
                        class="tombol tombol-utama tombol-kecil"
                    >
                        <AppIcon icon=REPEAT />
                        {move || if submitting.get() { "Memproses…" } else { "Perpanjang" }}
                    </button>
                </div>
            </div>
        </div>
    }
}
