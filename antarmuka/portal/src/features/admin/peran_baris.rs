//! Satu baris peran pada tab "Pemetaan Peran": status (permanen atau sementara dan sampai kapan)
//! serta pilihan menetapkan peran secara permanen atau sementara.

use super::masa_peran::{MasaPeran, batas_dari_tanggal, masa_dari_catatan};
use crate::utils::authenc_api::{RoleGrantInfo, RoleInfo};
use leptos::prelude::*;

/// Waktu sekarang (UTC). Di peramban dari jam peramban; di uji host dari jam sistem.
fn sekarang() -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now()
}

/// Warna lencana menurut keadaan peran.
fn kelas_lencana(masa: &MasaPeran) -> &'static str {
    match masa {
        MasaPeran::Permanen => "bg-green-100 text-green-800",
        MasaPeran::Sementara { sisa_hari, .. } if *sisa_hari <= 7 => "bg-amber-100 text-amber-800",
        MasaPeran::Sementara { .. } => "bg-blue-100 text-blue-800",
        MasaPeran::Terjadwal { .. } => "bg-purple-100 text-purple-800",
        MasaPeran::Berakhir { .. } => "bg-gray-200 text-gray-600",
        MasaPeran::TidakAda => "bg-gray-100 text-gray-500",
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
            class="px-4 py-3 bg-gray-50 rounded-lg space-y-2"
            data-role-name=peran.name.clone()
        >
            <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-3">
                    <span class="text-lg">"🛡"</span>
                    <div>
                        <span class="text-sm font-medium text-gray-900">{nama}</span>
                        <p class="text-xs text-gray-500">
                            {peran.description.clone().unwrap_or_default()}
                        </p>
                    </div>
                </div>
                <span
                    data-testid="masa-peran"
                    class=format!(
                        "inline-flex items-center rounded-full px-2.5 py-0.5 text-xs font-medium {lencana}",
                    )
                >
                    {label}
                </span>
            </div>
            <div class="flex flex-wrap items-center gap-2">
                <select
                    data-testid="jenis-peran"
                    class="rounded-lg border border-gray-300 px-2 py-1 text-sm"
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
                    <label class="flex items-center gap-1 text-xs text-gray-600">
                        "Berakhir pada"
                        <input
                            type="date"
                            data-testid="tanggal-peran"
                            class="rounded-lg border border-gray-300 px-2 py-1 text-sm"
                            on:input=move |ev| set_tanggal.set(event_target_value(&ev))
                            prop:value=move || tanggal.get()
                        />
                        "(23.59 WIB)"
                    </label>
                </Show>
                <button
                    type="button"
                    data-testid="tetapkan-peran"
                    class="px-3 py-1 text-sm rounded-lg border border-primary-200 text-primary-700 hover:bg-primary-50"
                    disabled=move || sibuk.get()
                    on:click=simpan
                >
                    {if sudah_ada { "Ubah masa berlaku" } else { "Tetapkan" }}
                </button>
                <Show when=move || berlaku || sudah_ada>
                    <button
                        type="button"
                        data-testid="cabut-peran"
                        class="px-3 py-1 text-sm rounded-lg border border-red-200 text-red-700 hover:bg-red-50"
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
