//! Pengisian ukuran pakaian dinas satu satker.
//!
//! Operator membuka pengajuannya, melihat daftar pegawai satkernya sendiri,
//! menekan "Isi Ukuran" pada satu baris, mengisi di jendela kecil, menyimpan,
//! dan kembali ke daftar yang sudah diperbarui. Begitu seterusnya per pegawai,
//! lalu "Ajukan" sekali di akhir.
//!
//! Dua hal yang membentuk rancangan ini:
//!
//! - **Kolomnya milik kampanye, bukan ditulis mati.** Pengajuan memilih
//!   spesifikasi mana yang diminta, jadi kampanye PDH memunculkan kolom
//!   Pakaian Dinas / Celana / Sepatu Dinas, dan kampanye lain memunculkan
//!   miliknya sendiri. Tiga kolom baju/celana/sepatu yang dipatok di kode akan
//!   salah pada kampanye pertama yang tidak berbentuk begitu.
//! - **Simpan per pegawai, bukan satu kiriman raksasa di akhir.** Satker besar
//!   berisi ratusan orang; kehilangan seluruhnya karena satu kegagalan di
//!   langkah terakhir adalah kerugian yang tidak perlu. simpelv1 menyimpan
//!   semuanya di hidden input lalu satu tombol Simpan — bagian itu tidak
//!   diikuti.

use std::collections::{HashMap, HashSet};

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;
use leptos_router::hooks::use_params_map;

use crate::api::pakaian_dinas::{
    PengajuanPakaianItem, PengajuanSatkerAktivitas, RosterPegawai, RosterPengisian,
    SimpanUkuranPegawaiRequest, UkuranPegawaiItem, ValidatorActionRequest, fetch_master_ukuran,
    fetch_pakaian_satker_aktivitas, fetch_roster_pengisian, keluarkan_pegawai_dari_pengajuan,
    process_validator_action, simpan_ukuran_pegawai,
};
use crate::components::gambar_referensi::{GambarReferensi, PemilikGambar};
use crate::components::layout::{ErrorState, LoadingState, PageLayout, SectionCard};
use crate::components::workflow_ui::{ActionTone, ConfirmDialog};
use crate::features::pakaian_dinas::api::{
    fetch_ukuran_grup, hitung_pengisian, kelompokkan_ukuran, keterangan_grup, keterangan_ukuran,
    masukkan_kembali_pegawai,
};
use lib_ui::components::icon::AppIcon;
use lib_ui::utils::formatters::{format_iso_local, format_iso_wib};
use phosphor_leptos::{
    ARROW_LEFT, CHECK_CIRCLE, PAPER_PLANE_TILT, PENCIL_SIMPLE, WARNING_CIRCLE, X,
};

const FIELD: &str = "focus-ring w-full rounded-lg border border-white/10 bg-white/[0.04] \
                     px-3 py-2 text-sm text-slate-100";

async fn query_roster(key: (String, String, i32)) -> Result<RosterPengisian, crate::api::AppError> {
    let (pengajuan_id, satker_code, _trigger) = key;
    fetch_roster_pengisian(pengajuan_id, satker_code).await
}

async fn query_aktivitas(
    pengajuan_satker_id: String,
) -> Result<Vec<PengajuanSatkerAktivitas>, crate::api::AppError> {
    fetch_pakaian_satker_aktivitas(pengajuan_satker_id).await
}

/// Daftar ukuran per grup, dan grup mana yang isiannya teks bebas (tanpa daftar).
#[derive(Clone, Debug, Default, PartialEq)]
struct DaftarUkuran {
    per_grup: HashMap<String, Vec<String>>,
    /// Kode grup (huruf besar) bertipe `TEKS`: kolomnya berupa kotak teks, bukan pilihan.
    teks: HashSet<String>,
    /// Petunjuk yang ditulis admin atau validator pusat di referensi: cara mengukur satu grup.
    petunjuk_grup: HashMap<String, String>,
    /// Arti satu ukuran ("lingkar dada 98-102 cm"), kunci `(KODE_GRUP, ukuran)`.
    petunjuk_ukuran: HashMap<(String, String), String>,
}

impl DaftarUkuran {
    fn petunjuk_grup(&self, grup: &str) -> Option<&str> {
        self.petunjuk_grup
            .get(&grup.to_uppercase())
            .map(String::as_str)
    }

    /// Keterangan tiap pilihan sebuah grup, untuk yang punya.
    fn petunjuk_pilihan(&self, grup: &str) -> HashMap<String, String> {
        let kode = grup.to_uppercase();
        self.petunjuk_ukuran
            .iter()
            .filter(|((g, _), _)| *g == kode)
            .map(|((_, u), d)| (u.clone(), d.clone()))
            .collect()
    }

    fn is_teks(&self, grup: &str) -> bool {
        self.teks.contains(&grup.to_uppercase())
    }

    fn opsi(&self, grup: &str) -> Vec<String> {
        self.per_grup
            .get(&grup.to_uppercase())
            .cloned()
            .unwrap_or_default()
    }
}

/// Seluruh master ukuran sekali, ditambah tipe tiap grup dari referensi. Daftar ini kecil
/// (puluhan baris) dan sama untuk setiap baris tabel, jadi satu pasang permintaan mengalahkan
/// satu-per-kolom; keduanya berjalan paralel.
async fn query_ukuran(_key: ()) -> Result<DaftarUkuran, crate::api::AppError> {
    let (ukuran, grup) = futures::future::try_join(
        async { fetch_master_ukuran(None).await.map(|r| r.data) },
        fetch_ukuran_grup(false),
    )
    .await?;
    Ok(DaftarUkuran {
        per_grup: kelompokkan_ukuran(&ukuran),
        petunjuk_ukuran: keterangan_ukuran(&ukuran),
        petunjuk_grup: keterangan_grup(&grup),
        teks: grup
            .into_iter()
            .filter(|g| g.is_teks())
            .map(|g| g.kode.to_uppercase())
            .collect(),
    })
}

/// What the "Ajukan" button waits for the person to confirm: which satker row,
/// and how many of its employees still have no size. The counts are read from
/// the roster already on screen, which is the same server data the submit uses.
#[derive(Clone)]
struct AjukanPending {
    pengajuan_satker_id: String,
    belum: usize,
    total: usize,
}

#[component]
pub fn PakaianDinasPengisian() -> impl IntoView {
    let params = use_params_map();
    let pengajuan_id =
        move || params.with(|p| p.get("pengajuan_id").unwrap_or_default().to_string());
    let satker_code = move || params.with(|p| p.get("satker_code").unwrap_or_default().to_string());

    let refresh = RwSignal::new(0);
    let client: QueryClient = expect_context();
    let roster = client.local_resource(query_roster, move || {
        (pengajuan_id(), satker_code(), refresh.get())
    });
    let ukuran = client.local_resource(query_ukuran, || ());

    // Baris yang sedang diedit. `None` berarti tidak ada jendela terbuka.
    let sedang_diisi = RwSignal::new(Option::<RosterPegawai>::None);
    let pesan = RwSignal::new(Option::<String>::None);
    let sibuk = RwSignal::new(false);
    // Pengajuan yang menunggu konfirmasi "Ajukan" — kalau ada pegawai yang
    // belum mengisi, modal-nya memberi peringatan sebelum tetap mengajukan.
    let konfirmasi = RwSignal::new(Option::<AjukanPending>::None);

    let ajukan = Callback::new(move |pengajuan_satker_id: String| {
        sibuk.set(true);
        pesan.set(None);
        spawn_local(async move {
            let req = ValidatorActionRequest {
                pengajuan_satker_id,
                aksi: "submit".to_string(),
                komentar: None,
                tahap: Some("satker".to_string()),
            };
            match process_validator_action(req).await {
                Ok(_) => refresh.update(|v| *v += 1),
                Err(e) => pesan.set(Some(e.user_message())),
            }
            sibuk.set(false);
        });
    });

    view! {
        <PageLayout
            title="Pengisian Ukuran Pakaian Dinas"
            icon="fas fa-tshirt"
            description="Pilih pegawai, isi ukurannya, simpan. Ajukan setelah seluruhnya sesuai."
        >
            <Suspense fallback=move || {
                view! { <LoadingState /> }
            }>
                {move || {
                    let (Some(hasil), Some(daftar_ukuran)) = (roster.get(), ukuran.get()) else {
                        return view! { <LoadingState /> }.into_any();
                    };
                    let data = match hasil {
                        Ok(d) => d,
                        Err(e) => return view! { <ErrorState error=e /> }.into_any(),
                    };
                    if let Err(e) = daftar_ukuran {
                        return view! { <ErrorState error=e /> }.into_any();
                    }
                    halaman(
                        data,
                        pengajuan_id(),
                        sedang_diisi,
                        pesan,
                        sibuk,
                        refresh,
                        konfirmasi,
                    )
                }}
            </Suspense>

            {move || {
                sedang_diisi
                    .get()
                    .map(|pegawai| {
                        let daftar_ukuran = ukuran.get().and_then(|r| r.ok()).unwrap_or_default();
                        let data = roster.get().and_then(|r| r.ok());
                        data.map(|d| {
                            view! {
                                <DialogUkuran
                                    pegawai=pegawai.clone()
                                    pakaian=d.pakaian.clone()
                                    grup=daftar_ukuran.clone()
                                    pengajuan_id=d.pengajuan_satker_id.clone()
                                    kode_pengajuan=params
                                        .with(|p| {
                                            p.get("pengajuan_id").unwrap_or_default().to_string()
                                        })
                                    satker_code=d.satker_kode.clone()
                                    tutup=Callback::new(move |_| sedang_diisi.set(None))
                                    tersimpan=Callback::new(move |_| {
                                        sedang_diisi.set(None);
                                        refresh.update(|v| *v += 1);
                                    })
                                />
                            }
                        })
                    })
            }}

            // Confirmation before submitting to the wilayah validator. The
            // roster is already on screen, so the counts come from it: no extra
            // round-trip, and the number shown is the number the server has.
            {move || {
                konfirmasi
                    .get()
                    .map(|p| {
                        let pesan = format!(
                            "Ukuran {} pegawai satker ini akan diajukan ke Validator Wilayah. Setelah diajukan, ukurannya tidak dapat diubah sampai dikembalikan.",
                            p.total,
                        );
                        let warning = (p.belum > 0)
                            .then(|| {
                                format!(
                                    "{} dari {} pegawai belum mengisi ukuran. Anda tetap dapat mengajukan sekarang, tetapi mereka baru bisa dilengkapi bila Validator Wilayah mengembalikan pengajuan ini.",
                                    p.belum, p.total,
                                )
                            });
                        let id_lanjut = p.pengajuan_satker_id.clone();
                        let label = if warning.is_some() {
                            "Tetap Ajukan"
                        } else {
                            "Ajukan"
                        };
                        view! {
                            <ConfirmDialog
                                title="Ajukan ke Validator Wilayah?"
                                message=pesan
                                warning=warning
                                confirm_label=label.to_string()
                                confirm_tone=ActionTone::Success
                                busy=Signal::derive(move || sibuk.get())
                                on_confirm=Callback::new(move |_: ()| {
                                    konfirmasi.set(None);
                                    ajukan.run(id_lanjut.clone());
                                })
                                on_close=Callback::new(move |_: ()| konfirmasi.set(None))
                            />
                        }
                    })
            }}
        </PageLayout>
    }
}

/// Kode status "Revisi Pelaksana": satker dikembalikan ke operator untuk diperbaiki.
const STATUS_REVISI_PELAKSANA: i32 = 1003;

/// Mengapa pengajuan ini dikembalikan, dan oleh siapa.
///
/// Alasan pengembalian ditulis validator di dialog aksinya dan disimpan pada
/// riwayat satker — tetapi satu-satunya tempat membacanya adalah panel "Lihat
/// Riwayat & Aksi" di halaman daftar satker, satu halaman dan satu klik dari
/// tempat operator memperbaikinya. Halaman pengisian hanya berubah dari "Isi
/// Ukuran" menjadi "Ubah Ukuran", sehingga operator yang membuka tautan
/// "Isi Ukuran Pegawai" tak tahu bahwa ia sedang memperbaiki apa pun, apalagi
/// apa yang harus diperbaiki.
#[component]
fn CatatanRevisi(pengajuan_satker_id: String) -> impl IntoView {
    let client: QueryClient = expect_context();
    let riwayat = client.local_resource(query_aktivitas, move || pengajuan_satker_id.clone());
    view! {
        {move || {
            let acts = riwayat.get().and_then(|r| r.ok())?;
            // Riwayat dari yang terlama; yang dicari pengembalian TERAKHIR.
            let revisi = acts
                .iter()
                .rev()
                .find(|a| a.aktivitas_id == STATUS_REVISI_PELAKSANA)?
                .clone();
            let oleh = [revisi.nama.clone(), revisi.role.clone()]
                .into_iter()
                .flatten()
                .filter(|x| !x.trim().is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let waktu = format_iso_local(&revisi.created_at);
            let catatan = revisi
                .komentar
                .clone()
                .filter(|c| !c.trim().is_empty())
                .unwrap_or_else(|| "Tidak ada catatan.".to_string());
            Some(
                view! {
                    <div
                        data-testid="pengisian-catatan-revisi"
                        class="mt-4 rounded-lg border border-danger-500/30 bg-danger-500/10 px-4 py-3 text-sm text-danger-200"
                    >
                        <p class="flex items-center gap-2 font-semibold">
                            <AppIcon icon=WARNING_CIRCLE />
                            "Dikembalikan untuk diperbaiki"
                        </p>
                        <p class="mt-1 text-xs text-danger-300">{oleh} " · " {waktu}</p>
                        <p class="mt-2 whitespace-pre-line italic">{catatan}</p>
                    </div>
                },
            )
        }}
    }
}

/// Only the satker's OWN operator edits this roster.
///
/// A validator who also holds `operator_satker` may READ any satker in their
/// region (the roster endpoint allows it), but the server confines writes to
/// their own satker (404 otherwise). Enabling the form for someone else's
/// satker would collect sizes that can never be saved.
fn boleh_mengisi(sesi: Option<&crate::features::auth::UserSession>, satker_kode: &str) -> bool {
    let Some(sesi) = sesi else {
        return false;
    };
    sesi.has_role("operator_satker")
        && sesi
            .satker_code
            .as_deref()
            .map(str::trim)
            .is_some_and(|kode| !kode.is_empty() && kode == satker_kode.trim())
}

#[allow(clippy::too_many_arguments)]
fn halaman(
    data: RosterPengisian,
    // `pengajuan_pakaian_dinas.id` dari URL — respons membawa id BARIS satker,
    // bukan id kampanyenya, jadi tautan kembali mengambilnya dari rute.
    pengajuan_id_url: String,
    sedang_diisi: RwSignal<Option<RosterPegawai>>,
    pesan: RwSignal<Option<String>>,
    sibuk: RwSignal<bool>,
    refresh: RwSignal<i32>,
    konfirmasi: RwSignal<Option<AjukanPending>>,
) -> AnyView {
    // Orang yang dikeluarkan tidak berutang ukuran, jadi ia tidak boleh muncul
    // di penyebut "x dari y sudah diisi" maupun di peringatan "Ajukan" —
    // server (kesiapan) juga tidak menghitungnya.
    let hitung = hitung_pengisian(&data.pegawai);
    let (total, terisi) = (hitung.total, hitung.terisi);
    // Only the satker's own operator edits; a validator or administrator who opens
    // the page is reading it. The server refuses anyone else's write, so the
    // controls would only ever answer an error.
    let boleh_isi = boleh_mengisi(
        crate::features::auth::AuthService::load_session().as_ref(),
        &data.satker_kode,
    );
    let terkunci = !data.dapat_diubah;
    let dapat_diubah = data.dapat_diubah && boleh_isi;
    let pengajuan_satker_id = data.pengajuan_satker_id.clone();
    // `view!` memindahkan nilai ke closure tombol sebelum atribut lain dievaluasi.
    let id_catatan_revisi = data.pengajuan_satker_id.clone();
    let kode_pengajuan = data.pengajuan_satker_id.clone();
    let _ = kode_pengajuan;
    // `view!` consumes the URL for the back link before the table is built.
    let id_untuk_tabel = pengajuan_id_url.clone();
    let satker_kode = data.satker_kode.clone();
    let kode_tampil = satker_kode.clone();
    let kode_fallback = satker_kode.clone();
    let pakaian = data.pakaian.clone();

    view! {
        <SectionCard title=data.pengajuan_nama.clone()>
            <a
                href=crate::routes::url::pakaian_satker_list(&pengajuan_id_url)
                class="mb-4 inline-flex items-center gap-2 text-sm text-slate-400 transition hover:text-slate-200"
            >
                <AppIcon icon=ARROW_LEFT size=14 />
                "Kembali ke daftar satker"
            </a>
            <div class="flex flex-wrap items-center justify-between gap-4">
                <div>
                    <p class="text-sm text-slate-300">
                        {data.satker_nama.clone().unwrap_or(kode_fallback)}
                        <span class="ml-2 text-slate-500">{kode_tampil}</span>
                    </p>
                    <p class="mt-1 text-sm text-slate-400">
                        <span class="font-semibold text-slate-200">{terisi}</span>
                        " dari "
                        {total}
                        " pegawai sudah diisi"
                    </p>
                </div>
                <Show when=move || dapat_diubah>
                    <button
                        type="button"
                        data-testid="ajukan-pengisian"
                        class="inline-flex items-center gap-2 rounded-lg bg-gold-gradient px-5 py-2.5 text-sm font-bold text-navy-950 shadow-sm transition hover:opacity-90 disabled:opacity-50"
                        prop:disabled=move || sibuk.get() || terisi == 0
                        title=move || {
                            if terisi == 0 {
                                "Isi ukuran minimal satu pegawai sebelum mengajukan"
                            } else {
                                "Ajukan ke Validator Wilayah"
                            }
                        }
                        on:click={
                            let id = pengajuan_satker_id.clone();
                            move |_| {
                                konfirmasi
                                    .set(
                                        Some(AjukanPending {
                                            pengajuan_satker_id: id.clone(),
                                            belum: hitung.belum(),
                                            total,
                                        }),
                                    )
                            }
                        }
                    >
                        <AppIcon icon=PAPER_PLANE_TILT />
                        "Ajukan ke Validator Wilayah"
                    </button>
                </Show>
            </div>

            {(data.aktivitas_id == STATUS_REVISI_PELAKSANA)
                .then(|| view! { <CatatanRevisi pengajuan_satker_id=id_catatan_revisi.clone() /> })}

            {data
                .roster_snapshot_at
                .clone()
                .map(|iso| {
                    view! {
                        <p
                            data-testid="pengisian-snapshot-info"
                            class="mt-4 flex items-start gap-2 rounded-lg border border-info-500/20 bg-info-500/10 px-3 py-2 text-sm text-info-300"
                        >
                            <AppIcon icon=WARNING_CIRCLE />
                            <span>
                                "Data pegawai dikunci per pengajuan ini: "
                                <span class="font-semibold">
                                    {format!("per {}", format_iso_wib(&iso))}
                                </span>
                                ". Daftar ini tidak berubah walau data kepegawaian berubah setelah tanggal tersebut."
                            </span>
                        </p>
                    }
                })}

            <Show when=move || !boleh_isi>
                <p
                    data-testid="pengisian-pemantau"
                    class="mt-4 flex items-start gap-2 rounded-lg border border-info-500/20 bg-info-500/10 px-3 py-2 text-sm text-info-300"
                >
                    <AppIcon icon=WARNING_CIRCLE />
                    "Anda membuka halaman ini sebagai pemantau. Ukuran pegawai hanya diisi dan diajukan oleh operator satker."
                </p>
            </Show>

            <Show when=move || terkunci>
                <p
                    data-testid="pengisian-terkunci"
                    class="mt-4 flex items-start gap-2 rounded-lg border border-warning-500/20 bg-warning-500/10 px-3 py-2 text-sm text-warning-300"
                >
                    <AppIcon icon=WARNING_CIRCLE />
                    "Pengajuan ini sudah diajukan, sehingga ukurannya tidak dapat diubah lagi. Isinya ditampilkan apa adanya."
                </p>
            </Show>

            <Show when=move || pesan.get().is_some()>
                <p class="mt-4 rounded-lg border border-danger-500/20 bg-danger-500/10 px-3 py-2 text-sm text-danger-300">
                    {move || pesan.get()}
                </p>
            </Show>
        </SectionCard>

        <SectionCard title="Daftar Pegawai">
            {if pakaian.is_empty() {
                view! {
                    <p
                        data-testid="pengisian-tanpa-jenis-pakaian"
                        class="rounded-lg border border-warning-500/20 bg-warning-500/10 px-3 py-2 text-sm text-warning-300"
                    >
                        "Pengajuan ini belum memuat satu pun jenis pakaian, jadi tidak ada ukuran yang bisa diisi. Hubungi pengelola pusat."
                    </p>
                }
                    .into_any()
            } else {
                daftar_pegawai(
                    data.pegawai.clone(),
                    pakaian.clone(),
                    dapat_diubah,
                    sedang_diisi,
                    AksiRoster {
                        pengajuan_id: id_untuk_tabel.clone(),
                        satker_kode: satker_kode.clone(),
                        refresh,
                        pesan,
                        sibuk,
                    },
                )
            }}
        </SectionCard>
    }
    .into_any()
}

/// What every roster row action needs: which campaign and satker it writes to,
/// plus the three page signals (refresh counter, message, busy flag).
#[derive(Clone)]
struct AksiRoster {
    pengajuan_id: String,
    satker_kode: String,
    refresh: RwSignal<i32>,
    pesan: RwSignal<Option<String>>,
    sibuk: RwSignal<bool>,
}

/// The employee list plus the people the operator excluded. Excluded people
/// are NOT in the table (they owe no size), but they stay visible with a way
/// back: excluding is a judgement call that gets reversed, and the only other
/// undo was a size form the table no longer offered.
fn daftar_pegawai(
    pegawai: Vec<RosterPegawai>,
    pakaian: Vec<PengajuanPakaianItem>,
    dapat_diubah: bool,
    sedang_diisi: RwSignal<Option<RosterPegawai>>,
    aksi: AksiRoster,
) -> AnyView {
    let (aktif, dikeluarkan): (Vec<_>, Vec<_>) = pegawai.into_iter().partition(|p| !p.dikeluarkan);
    let jumlah_dikeluarkan = dikeluarkan.len();
    let tabel_aktif = tabel(
        aktif,
        pakaian,
        dapat_diubah,
        sedang_diisi,
        aksi.satker_kode.clone(),
        aksi.refresh,
    );
    view! {
        <div class="space-y-4">
            {tabel_aktif}
            {(jumlah_dikeluarkan > 0 && dapat_diubah)
                .then(|| {
                    view! {
                        <div
                            data-testid="pengisian-dikeluarkan"
                            class="rounded-xl border border-white/[0.06] bg-white/[0.02] px-4 py-3"
                        >
                            <p class="text-sm font-medium text-slate-200">
                                "Dikeluarkan dari pengajuan (" {jumlah_dikeluarkan} ")"
                            </p>
                            <p class="mt-1 text-xs text-slate-500">
                                "Tidak dihitung sebagai belum mengisi. Masukkan kembali bila pegawai ini ternyata memerlukan pakaian dinas."
                            </p>
                            <ul class="mt-3 divide-y divide-white/[0.04]">
                                {dikeluarkan
                                    .into_iter()
                                    .map(|p| baris_dikeluarkan(p, aksi.clone()))
                                    .collect_view()}
                            </ul>
                        </div>
                    }
                })}
        </div>
    }
    .into_any()
}

fn baris_dikeluarkan(p: RosterPegawai, aksi: AksiRoster) -> AnyView {
    let nip = p.nip.clone();
    let sibuk = aksi.sibuk;
    let on_click = move |_| {
        if aksi.sibuk.get() {
            return;
        }
        aksi.sibuk.set(true);
        aksi.pesan.set(None);
        let (pid, kode, nip) = (
            aksi.pengajuan_id.clone(),
            aksi.satker_kode.clone(),
            nip.clone(),
        );
        spawn_local(async move {
            match masukkan_kembali_pegawai(&pid, &kode, &nip).await {
                Ok(_) => aksi.refresh.update(|v| *v += 1),
                Err(e) => aksi.pesan.set(Some(e.user_message())),
            }
            aksi.sibuk.set(false);
        });
    };
    view! {
        <li class="flex items-center justify-between gap-3 py-2">
            <div>
                <p class="text-sm text-slate-200">{p.nama.clone()}</p>
                <p class="text-xs text-slate-500">{p.nip.clone()}</p>
            </div>
            <button
                type="button"
                data-testid="masukkan-kembali"
                class="rounded-lg border border-white/10 px-3 py-1.5 text-sm text-slate-200 transition hover:bg-white/[0.04] disabled:opacity-50"
                prop:disabled=move || sibuk.get()
                on:click=on_click
                title="Kembalikan pegawai ini ke daftar yang harus diisi"
            >
                "Masukkan kembali"
            </button>
        </li>
    }
    .into_any()
}

fn tabel(
    pegawai: Vec<RosterPegawai>,
    pakaian: Vec<PengajuanPakaianItem>,
    dapat_diubah: bool,
    sedang_diisi: RwSignal<Option<RosterPegawai>>,
    satker_kode: String,
    refresh: RwSignal<i32>,
) -> AnyView {
    let _ = (satker_kode, refresh);
    let kolom = pakaian.clone();
    view! {
        <div class="overflow-hidden rounded-2xl border border-white/[0.06] bg-surface-panel">
            <div class="overflow-x-auto">
                <table
                    data-testid="pengisian-tabel"
                    class="min-w-full divide-y divide-white/[0.04]"
                >
                    <thead class="bg-white/[0.02]">
                        <tr>
                            <th class="px-4 py-3 text-left text-xs font-semibold uppercase tracking-wide text-slate-400">
                                "Nama / NIP"
                            </th>
                            <th class="px-4 py-3 text-left text-xs font-semibold uppercase tracking-wide text-slate-400">
                                "Jabatan / Pangkat"
                            </th>
                            {kolom
                                .iter()
                                .map(|p| {
                                    view! {
                                        <th class="px-4 py-3 text-left text-xs font-semibold uppercase tracking-wide text-slate-400">
                                            {p.judul()}
                                        </th>
                                    }
                                })
                                .collect_view()}
                            <th class="px-4 py-3 text-right text-xs font-semibold uppercase tracking-wide text-slate-400">
                                "Aksi"
                            </th>
                        </tr>
                    </thead>
                    <tbody class="divide-y divide-white/[0.04]">
                        {pegawai
                            .into_iter()
                            .map(|p| baris(p, pakaian.clone(), dapat_diubah, sedang_diisi))
                            .collect_view()}
                    </tbody>
                </table>
            </div>
        </div>
    }
    .into_any()
}

fn baris(
    p: RosterPegawai,
    pakaian: Vec<PengajuanPakaianItem>,
    dapat_diubah: bool,
    sedang_diisi: RwSignal<Option<RosterPegawai>>,
) -> AnyView {
    let untuk_dialog = p.clone();
    view! {
        <tr class="transition hover:bg-white/[0.02]">
            <td class="px-4 py-3">
                <p class="flex items-center gap-2 text-sm font-medium text-slate-100">
                    {p
                        .sudah_diisi
                        .then(|| {
                            view! {
                                <span class="text-success-400" title="Sudah diisi">
                                    <AppIcon icon=CHECK_CIRCLE size=14 />
                                </span>
                            }
                        })} {p.nama.clone()}
                </p>
                <p class="text-xs text-slate-500">{p.nip.clone()}</p>
            </td>
            <td class="px-4 py-3">
                <p class="text-sm text-slate-300">
                    {p.jabatan.clone().unwrap_or_else(|| "-".to_string())}
                </p>
                <p class="text-xs text-slate-500">
                    {p.pangkat.clone().unwrap_or_else(|| "-".to_string())}
                </p>
            </td>
            {pakaian
                .iter()
                .map(|item| {
                    let berlaku = item.berlaku_untuk(&p.jenis_kelamin);
                    let nilai = p.ukuran_untuk(&item.id).map(|s| s.to_string());
                    // Kolom yang tidak berlaku bagi gender pegawai ini ditandai
                    // jelas, bukan dibiarkan kosong seperti ukuran yang belum
                    // diisi — dua keadaan yang berbeda.
                    view! {
                        <td class="px-4 py-3 text-sm">
                            {if !berlaku {
                                view! {
                                    <span
                                        class="text-xs text-slate-600"
                                        title="Tidak berlaku untuk pegawai ini"
                                    >
                                        "—"
                                    </span>
                                }
                                    .into_any()
                            } else {
                                match nilai {
                                    Some(v) => {
                                        // Isian teks (nama dada) bisa sampai 100 karakter:
                                        // dipotong di sel, utuhnya ada di tooltip.
                                        let utuh = v.clone();
                                        view! {
                                            <span
                                                class="block max-w-[14rem] truncate text-slate-100"
                                                title=utuh
                                            >
                                                {v}
                                            </span>
                                        }
                                            .into_any()
                                    }
                                    None => {
                                        view! {
                                            <span class="text-xs text-slate-500 italic">
                                                "belum diisi"
                                            </span>
                                        }
                                            .into_any()
                                    }
                                }
                            }}
                        </td>
                    }
                })
                .collect_view()}
            <td class="px-4 py-3 text-right">
                <button
                    type="button"
                    aria-label=format!("Isi ukuran {}", p.nama)
                    class="inline-flex items-center gap-1.5 rounded-lg border border-white/10 bg-white/[0.04] px-3 py-1.5 text-xs text-slate-200 transition hover:bg-white/[0.08] disabled:opacity-40"
                    prop:disabled=!dapat_diubah
                    on:click=move |_| sedang_diisi.set(Some(untuk_dialog.clone()))
                >
                    <AppIcon icon=PENCIL_SIMPLE size=14 />
                    {if p.sudah_diisi { "Ubah Ukuran" } else { "Isi Ukuran" }}
                </button>
            </td>
        </tr>
    }
    .into_any()
}

/// Jendela kecil pengisian ukuran satu pegawai.
#[component]
fn DialogUkuran(
    pegawai: RosterPegawai,
    pakaian: Vec<PengajuanPakaianItem>,
    grup: DaftarUkuran,
    /// `pengajuan_pakaian_dinas_satker.id` — dipakai hanya untuk pembeda DOM.
    pengajuan_id: String,
    /// `pengajuan_pakaian_dinas.id` pada URL.
    kode_pengajuan: String,
    satker_code: String,
    tutup: Callback<()>,
    tersimpan: Callback<()>,
) -> impl IntoView {
    let _ = pengajuan_id;
    let nip = StoredValue::new(pegawai.nip.clone());
    let kode_pengajuan = StoredValue::new(kode_pengajuan);
    let satker_code = StoredValue::new(satker_code);

    // Kolom yang berlaku bagi pegawai ini saja — operator tidak diminta mengisi
    // ukuran yang memang tidak berlaku baginya.
    let berlaku: Vec<PengajuanPakaianItem> = pakaian
        .into_iter()
        .filter(|item| item.berlaku_untuk(&pegawai.jenis_kelamin))
        .collect();

    // The employee's own recorded size is the starting point where this pengajuan
    // has none yet, so the operator checks instead of retyping what the system
    // already holds. Only a size the column actually offers is taken (a profile
    // value the master no longer lists is left for the operator to choose).
    let mut terisi_otomatis = 0usize;
    let awal: HashMap<String, String> = berlaku
        .iter()
        .map(|item| {
            let tersimpan = pegawai.ukuran_untuk(&item.id).map(str::to_string);
            let saran = pegawai
                .saran_untuk(&item.id)
                .filter(|s| {
                    grup.is_teks(&item.spesifikasi_ukuran_group)
                        || grup
                            .opsi(&item.spesifikasi_ukuran_group)
                            .iter()
                            .any(|o| o == s)
                })
                .map(str::to_string);
            let (nilai, otomatis) = match (tersimpan, saran) {
                (Some(t), _) => (t, false),
                (None, Some(s)) => (s, true),
                (None, None) => (String::new(), false),
            };
            if otomatis {
                terisi_otomatis += 1;
            }
            (item.id.clone(), nilai)
        })
        .collect();
    let pilihan = RwSignal::new(awal);
    let hijab = RwSignal::new(pegawai.with_hijab);
    let sibuk = RwSignal::new(false);
    let error = RwSignal::new(Option::<String>::None);

    let simpan = move |_| {
        sibuk.set(true);
        error.set(None);
        let request = SimpanUkuranPegawaiRequest {
            with_hijab: hijab.get(),
            ukuran: pilihan
                .get()
                .into_iter()
                .filter(|(_, v)| !v.trim().is_empty())
                .map(|(pakaian_id, ukuran)| UkuranPegawaiItem { pakaian_id, ukuran })
                .collect(),
        };
        spawn_local(async move {
            match simpan_ukuran_pegawai(
                kode_pengajuan.get_value(),
                satker_code.get_value(),
                nip.get_value(),
                request,
            )
            .await
            {
                Ok(_) => tersimpan.run(()),
                Err(e) => error.set(Some(e.user_message())),
            }
            sibuk.set(false);
        });
    };

    let keluarkan = move |_| {
        sibuk.set(true);
        error.set(None);
        spawn_local(async move {
            match keluarkan_pegawai_dari_pengajuan(
                kode_pengajuan.get_value(),
                satker_code.get_value(),
                nip.get_value(),
            )
            .await
            {
                Ok(_) => tersimpan.run(()),
                Err(e) => error.set(Some(e.user_message())),
            }
            sibuk.set(false);
        });
    };

    let nama = pegawai.nama.clone();
    let nip_tampil = pegawai.nip.clone();
    let jabatan = pegawai.jabatan.clone().unwrap_or_else(|| "-".to_string());
    let pangkat = pegawai.pangkat.clone().unwrap_or_else(|| "-".to_string());
    let perempuan = pegawai.jenis_kelamin.eq_ignore_ascii_case("P");
    view! {
        <div
            data-testid="dialog-ukuran"
            class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
            role="dialog"
            aria-modal="true"
        >
            <div class="max-h-[90vh] w-full max-w-lg overflow-y-auto rounded-2xl border border-white/10 bg-surface-panel p-6 shadow-xl">
                <div class="flex items-start justify-between gap-4">
                    <div>
                        <h3 class="text-lg font-semibold text-slate-100">{nama}</h3>
                        <p data-testid="dialog-nip" class="text-xs text-slate-500">
                            {nip_tampil}
                        </p>
                        <p class="mt-1 text-sm text-slate-400">{jabatan} " · " {pangkat}</p>
                    </div>
                    <button
                        type="button"
                        aria-label="Tutup"
                        class="text-slate-400 transition hover:text-slate-200"
                        on:click=move |_| tutup.run(())
                    >
                        <AppIcon icon=X />
                    </button>
                </div>

                <Show when=move || { terisi_otomatis > 0 }>
                    <p
                        data-testid="ukuran-diisi-otomatis"
                        class="mt-4 rounded-lg border border-info-500/20 bg-info-500/10 px-3 py-2 text-xs text-info-300"
                    >
                        "Ukuran terisi dari yang sudah tercatat untuk pegawai ini. Periksa, ubah bila perlu, lalu simpan."
                    </p>
                </Show>

                <div class="mt-5 flex flex-col gap-4">
                    {berlaku
                        .into_iter()
                        .map(|item| {
                            let id_select = format!("ukuran-{}", item.id);
                            let pakaian_id = item.id.clone();
                            let teks = grup.is_teks(&item.spesifikasi_ukuran_group);
                            let opsi = grup.opsi(&item.spesifikasi_ukuran_group);
                            let judul = item.judul();
                            // Catatan untuk blok `view!` di bawah (komentar `//` tak boleh berada di
                            // dalam atau tepat sesudah blok kode di dalam `view!`, lihat
                            // `antarmuka/AGENTS.md`):
                            // - grup bertipe TEKS (mis. nama dada) berisi isian bebas, tanpa daftar;
                            // - daftar ukuran dan petunjuknya datang dari master `ms_ukuran` dan
                            //   referensi, jadi tidak ada panduan yang ditulis mati untuk ikut basi;
                            // - cara mengukur (grup) dan arti tiap pilihan (ukuran) hanya petunjuk:
                            //   nilai yang dikirim tetap labelnya, dan arti ukuran terpilih dipasang
                            //   di bawah kotaknya karena menu pilihan bawaan browser tak
                            //   menampilkan petunjuk.
                            let petunjuk_grup = grup
                                .petunjuk_grup(&item.spesifikasi_ukuran_group)
                                .map(str::to_string);
                            let petunjuk_pilihan = grup
                                .petunjuk_pilihan(&item.spesifikasi_ukuran_group);
                            let petunjuk_pilihan_dipilih = petunjuk_pilihan.clone();
                            let pakaian_id_petunjuk = item.id.clone();
                            let id_gambar = item.spesifikasi_id.clone();
                            let versi_gambar = item.gambar_versi.clone();
                            let alt_gambar = format!("Gambar {judul}");
                            view! {
                                <div class="flex flex-col gap-1.5">
                                    <div class="flex items-center gap-3">
                                        <GambarReferensi
                                            pemilik=PemilikGambar::Spesifikasi
                                            id=id_gambar
                                            versi=versi_gambar
                                            alt=alt_gambar
                                            ukuran="h-16 w-16"
                                        />
                                        <label
                                            class="text-xs font-semibold uppercase tracking-wide text-slate-300"
                                            for=id_select.clone()
                                        >
                                            {judul}
                                        </label>
                                    </div>
                                    {petunjuk_grup
                                        .map(|d| {
                                            view! {
                                                <p
                                                    data-testid="ukuran-petunjuk-grup"
                                                    class="text-xs text-slate-400"
                                                >
                                                    {d}
                                                </p>
                                            }
                                        })}
                                    {if teks {
                                        view! {
                                            <input
                                                id=id_select
                                                type="text"
                                                data-testid="ukuran-teks"
                                                class=FIELD
                                                maxlength="100"
                                                placeholder="Tulis isiannya"
                                                prop:value={
                                                    let pakaian_id = pakaian_id.clone();
                                                    move || {
                                                        pilihan.get().get(&pakaian_id).cloned().unwrap_or_default()
                                                    }
                                                }
                                                on:input={
                                                    let pakaian_id = pakaian_id.clone();
                                                    move |ev| {
                                                        let v = event_target_value(&ev);
                                                        pilihan
                                                            .update(|m| {
                                                                m.insert(pakaian_id.clone(), v);
                                                            });
                                                    }
                                                }
                                            />
                                        }
                                            .into_any()
                                    } else {
                                        view! {
                                            <select
                                                id=id_select
                                                class=FIELD
                                                prop:value={
                                                    let pakaian_id = pakaian_id.clone();
                                                    move || {
                                                        pilihan.get().get(&pakaian_id).cloned().unwrap_or_default()
                                                    }
                                                }
                                                on:change={
                                                    let pakaian_id = pakaian_id.clone();
                                                    move |ev| {
                                                        let v = event_target_value(&ev);
                                                        pilihan
                                                            .update(|m| {
                                                                m.insert(pakaian_id.clone(), v);
                                                            });
                                                    }
                                                }
                                            >
                                                <option value="">"— Pilih Ukuran —"</option>
                                                {opsi
                                                    .into_iter()
                                                    .map(|u| {
                                                        let arti = petunjuk_pilihan
                                                            .get(&u)
                                                            .cloned()
                                                            .unwrap_or_default();
                                                        view! {
                                                            <option value=u.clone() title=arti>
                                                                {u.clone()}
                                                            </option>
                                                        }
                                                    })
                                                    .collect_view()}
                                            </select>
                                        }
                                            .into_any()
                                    }}
                                    {move || {
                                        let dipilih = pilihan
                                            .get()
                                            .get(&pakaian_id_petunjuk)
                                            .cloned()
                                            .unwrap_or_default();
                                        petunjuk_pilihan_dipilih
                                            .get(&dipilih)
                                            .cloned()
                                            .map(|d| {
                                                view! {
                                                    <p
                                                        data-testid="ukuran-petunjuk-ukuran"
                                                        class="text-xs text-gold-300"
                                                    >
                                                        {d}
                                                    </p>
                                                }
                                            })
                                    }}
                                </div>
                            }
                        })
                        .collect_view()}
                    <Show when=move || perempuan>
                        <label class="flex cursor-pointer items-center gap-2 text-sm text-slate-200">
                            <input
                                type="checkbox"
                                class="h-4 w-4"
                                prop:checked=move || hijab.get()
                                on:change=move |ev| hijab.set(event_target_checked(&ev))
                            />
                            "Pakaian muslimah (berhijab)"
                        </label>
                    </Show>
                </div>

                <Show when=move || error.get().is_some()>
                    <p class="mt-4 rounded-lg border border-danger-500/20 bg-danger-500/10 px-3 py-2 text-sm text-danger-300">
                        {move || error.get()}
                    </p>
                </Show>

                <div class="mt-6 flex items-center justify-between gap-3 border-t border-white/[0.06] pt-4">
                    <button
                        type="button"
                        data-testid="keluarkan-pegawai"
                        class="rounded-lg border border-danger-500/30 px-4 py-2 text-sm text-danger-300 transition hover:bg-danger-500/10 disabled:opacity-50"
                        prop:disabled=move || sibuk.get()
                        on:click=keluarkan
                        title="Untuk pegawai yang tidak memerlukan pakaian dinas"
                    >
                        "Keluarkan dari Pengajuan"
                    </button>
                    <div class="ml-auto flex gap-3">
                        <button
                            type="button"
                            class="rounded-lg border border-white/10 bg-white/[0.04] px-4 py-2 text-sm text-slate-300 transition hover:bg-white/[0.08]"
                            on:click=move |_| tutup.run(())
                        >
                            "Batal"
                        </button>
                        <button
                            type="button"
                            data-testid="simpan-ukuran"
                            class="inline-flex items-center gap-2 rounded-lg bg-gold-gradient px-5 py-2 text-sm font-bold text-navy-950 transition hover:opacity-90 disabled:opacity-50"
                            prop:disabled=move || sibuk.get()
                            on:click=simpan
                        >
                            {move || if sibuk.get() { "Menyimpan…" } else { "Simpan" }}
                        </button>
                    </div>
                </div>
            </div>
        </div>
    }
}

#[cfg(test)]
mod boleh_mengisi_tests {
    use super::boleh_mengisi;
    use crate::features::auth::UserSession;

    fn sesi(roles: &[&str], satker: Option<&str>) -> UserSession {
        UserSession {
            user_id: "u".to_string(),
            username: "u".to_string(),
            name: "U".to_string(),
            email: None,
            nip: None,
            jabatan: None,
            satker_code: satker.map(str::to_string),
            satker_id: None,
            satker_nama: None,
            roles: roles.iter().map(|r| r.to_string()).collect(),
            role: roles.first().copied().unwrap_or("").to_string(),
            expires_at: None,
        }
    }

    #[test]
    fn the_own_satker_operator_may_fill() {
        assert!(boleh_mengisi(
            Some(&sesi(&["operator_satker"], Some("SKR001"))),
            "SKR001"
        ));
        assert!(boleh_mengisi(
            Some(&sesi(&["operator_satker"], Some(" SKR001 "))),
            "SKR001"
        ));
    }

    #[test]
    fn a_dual_role_account_may_read_but_not_fill_another_satker() {
        let s = sesi(&["operator_satker", "validator_wilayah"], Some("SKR001"));
        assert!(boleh_mengisi(Some(&s), "SKR001"));
        assert!(
            !boleh_mengisi(Some(&s), "SKR002"),
            "server menolak simpanan ke satker lain; formulirnya jangan diaktifkan"
        );
    }

    #[test]
    fn readers_and_sessions_without_a_satker_may_not_fill() {
        assert!(!boleh_mengisi(
            Some(&sesi(&["validator_wilayah"], Some("SKR001"))),
            "SKR001"
        ));
        assert!(!boleh_mengisi(
            Some(&sesi(&["operator_satker"], None)),
            "SKR001"
        ));
        assert!(!boleh_mengisi(
            Some(&sesi(&["operator_satker"], Some("  "))),
            "SKR001"
        ));
        assert!(!boleh_mengisi(None, "SKR001"));
    }
}
