//! Satu baris peran pada tab "Pemetaan Peran": status (permanen atau sementara dan sampai kapan)
//! serta pilihan menetapkan peran secara permanen atau sementara.

use super::masa_peran::{MasaPeran, batas_dari_tanggal, masa_dari_catatan};
use crate::utils::authenc_api::{RoleGrantInfo, RoleInfo};
use leptos::prelude::*;
use lib_ui::components::date_input::DateInput;

/// Waktu sekarang (UTC). Di peramban dari jam peramban; di uji host dari jam sistem.
fn sekarang() -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now()
}

/// Warna lencana menurut keadaan peran.
fn kelas_lencana(masa: &MasaPeran) -> &'static str {
    match masa {
        MasaPeran::Permanen => "lencana-baik",
        MasaPeran::Sementara { sisa_hari, .. } if *sisa_hari <= 7 => "lencana-awas",
        MasaPeran::Sementara { .. } => "lencana-info",
        MasaPeran::Terjadwal { .. } => "",
        MasaPeran::Berakhir { .. } => "",
        MasaPeran::TidakAda => "",
    }
}

/// `tetapkan(role_id, valid_until, timpa)`: `valid_until = None` berarti permanen.
#[component]
pub fn BarisPeran(
    peran: RoleInfo,
    catatan: Option<RoleGrantInfo>,
    sibuk: ReadSignal<bool>,
    tetapkan: Callback<(String, Option<String>, bool)>,
    cabut: Callback<String>,
    galat: WriteSignal<Option<String>>,
) -> impl IntoView {
    let masa = match &catatan {
        Some(c) => masa_dari_catatan(
            c.valid_from.as_deref(),
            c.valid_until.as_deref(),
            c.active,
            sekarang(),
        ),
        None => MasaPeran::TidakAda,
    };
    let berlaku = masa.berlaku();
    // Peran yang ada (berlaku atau terjadwal) diubah dengan menimpa masanya; yang belum ada dibuat.
    let sudah_ada = catatan.is_some() && !matches!(masa, MasaPeran::Berakhir { .. });
    let (jenis, set_jenis) = signal(if matches!(masa, MasaPeran::Sementara { .. }) {
        "sementara"
    } else {
        "permanen"
    });
    let (tanggal, set_tanggal) = signal(String::new());
    let label = masa.label();
    let lencana = kelas_lencana(&masa);
    let role_id = peran.id.clone();
    let role_id_cabut = peran.id.clone();
    let nama = peran.name.clone();

    let simpan = move |_| {
        galat.set(None);
        if jenis.get_untracked() == "sementara" {
            match batas_dari_tanggal(&tanggal.get_untracked(), sekarang()) {
                Some(batas) => tetapkan.run((role_id.clone(), Some(batas), sudah_ada)),
                None => galat.set(Some(
                    "Pilih tanggal berakhir peran sementara (hari ini atau sesudahnya)."
                        .to_string(),
                )),
            }
        } else {
            tetapkan.run((role_id.clone(), None, sudah_ada));
        }
    };

    view! {
        <div
            class="flex flex-col gap-3 px-4 py-3.5 lg:flex-row lg:items-center lg:justify-between"
            data-role-name=peran.name.clone()
        >
            <div class="min-w-0">
                <div class="flex flex-wrap items-center gap-2">
                    <span class="text-sm font-medium text-slate-50">{nama}</span>
                    <span data-testid="masa-peran" class=format!("lencana {lencana}")>
                        {label}
                    </span>
                </div>
                <p class="mt-0.5 text-sm text-slate-400">
                    {peran.description.clone().unwrap_or_default()}
                </p>
            </div>
            <div class="flex shrink-0 flex-wrap items-center gap-2">
                <select
                    data-testid="jenis-peran"
                    class="isian isian-rapat w-auto"
                    aria-label="Jenis penetapan peran"
                    on:change=move |ev| {
                        set_jenis.set(if event_target_value(&ev) == "sementara" {
                            "sementara"
                        } else {
                            "permanen"
                        })
                    }
                    prop:value=move || jenis.get()
                >
                    <option value="permanen">"Permanen"</option>
                    <option value="sementara">"Sementara"</option>
                </select>
                <Show when=move || jenis.get() == "sementara">
                    <span class="text-sm text-slate-400">"sampai"</span>
                    <DateInput
                        value=tanggal
                        on_change=Callback::new(move |v| set_tanggal.set(v))
                        class="isian isian-rapat w-36"
                        aria_label="Tanggal berakhir, pukul 23.59 WIB"
                        data_testid="tanggal-peran"
                    />
                </Show>
                <button
                    type="button"
                    data-testid="tetapkan-peran"
                    class="tombol tombol-garis tombol-kecil"
                    disabled=move || sibuk.get()
                    on:click=simpan
                >
                    {if sudah_ada { "Ubah masa berlaku" } else { "Tetapkan" }}
                </button>
                <Show when=move || berlaku || sudah_ada>
                    <button
                        type="button"
                        data-testid="cabut-peran"
                        class="tombol tombol-hantu tombol-kecil"
                        disabled=move || sibuk.get()
                        on:click={
                            let id = role_id_cabut.clone();
                            move |_| cabut.run(id.clone())
                        }
                    >
                        "Cabut"
                    </button>
                </Show>
            </div>
        </div>
    }
}
