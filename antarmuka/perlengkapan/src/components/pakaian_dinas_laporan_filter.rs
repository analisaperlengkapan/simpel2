//! Pilihan filter laporan Pakaian Dinas yang diturunkan dari data: Wilayah, lalu Satker di dalam wilayah
//! itu, dan Eselon. Murni (tanpa sinyal, tanpa DOM), jadi aturannya diuji di host.

use crate::api::pakaian_dinas::PengajuanSatker;

/// Nilai filter wilayah untuk satker di luar semua Kejaksaan Tinggi (Kejagung dan unit pusat). Harus sama
/// dengan `WILAYAH_PUSAT` di server (`pakaian_dinas::models::requests`).
pub const WILAYAH_PUSAT: &str = "pusat";

/// Nilai filter eselon untuk pegawai tanpa eselon (kosong di MySIMKARI). Harus sama dengan `ESELON_NON`
/// di server.
pub const ESELON_NON: &str = "non_eselon";

/// Label tak bernama untuk satker di luar semua Kejati; sama dengan panel progres per wilayah.
pub const LABEL_WILAYAH_PUSAT: &str = "Di luar Kejati (pusat)";

/// Pilihan Eselon sesudah "Semua Eselon": nilai yang dikirim ke server dan teks di layar. Tingkat I sampai V
/// ada di data MySIMKARI ("IV/a", "III/b", "V" ...); `ESELON_NON` mencakup yang kosong.
pub const OPSI_ESELON: [(&str, &str); 6] = [
    ("I", "Eselon I"),
    ("II", "Eselon II"),
    ("III", "Eselon III"),
    ("IV", "Eselon IV"),
    ("V", "Eselon V"),
    (ESELON_NON, "Non Eselon"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpsiWilayah {
    pub kode: String,
    pub nama: String,
}

/// Wilayah yang benar-benar ada di antara satker pengajuan ini, diurutkan menurut nama; satker tanpa Kejati
/// menjadi satu pilihan "Di luar Kejati (pusat)" di ujung. Diturunkan dari daftar satker yang sudah
/// dibatasi lingkup pemanggil, jadi validator wilayah hanya melihat wilayahnya sendiri.
pub fn opsi_wilayah(satker: &[PengajuanSatker]) -> Vec<OpsiWilayah> {
    let mut ada: Vec<OpsiWilayah> = Vec::new();
    let mut ada_pusat = false;
    for s in satker {
        match s.wilayah_code.as_deref().filter(|k| !k.is_empty()) {
            Some(kode) => {
                if !ada.iter().any(|w| w.kode == kode) {
                    let nama = s
                        .wilayah_nama
                        .clone()
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| kode.to_string());
                    ada.push(OpsiWilayah {
                        kode: kode.to_string(),
                        nama,
                    });
                }
            }
            None => ada_pusat = true,
        }
    }
    ada.sort_by(|a, b| a.nama.cmp(&b.nama).then_with(|| a.kode.cmp(&b.kode)));
    if ada_pusat {
        ada.push(OpsiWilayah {
            kode: WILAYAH_PUSAT.to_string(),
            nama: LABEL_WILAYAH_PUSAT.to_string(),
        });
    }
    ada
}

/// Satker di wilayah terpilih, dengan urutan aslinya. `None` = semua wilayah; `WILAYAH_PUSAT` = yang tak
/// berada di bawah Kejati mana pun.
pub fn satker_di_wilayah<'a>(
    satker: &'a [PengajuanSatker],
    wilayah: Option<&str>,
) -> Vec<&'a PengajuanSatker> {
    satker
        .iter()
        .filter(|s| match wilayah {
            None => true,
            Some(w) if w == WILAYAH_PUSAT => s.wilayah_code.as_deref().is_none_or(str::is_empty),
            Some(w) => s.wilayah_code.as_deref() == Some(w),
        })
        .collect()
}

/// Nama satker untuk pilihan: namanya, atau kodenya bila nama belum terselesaikan.
pub fn nama_satker(satker: &PengajuanSatker) -> String {
    satker
        .satker_nama
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| satker.satker_id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn satker(kode: &str, nama: &str, wilayah: Option<(&str, &str)>) -> PengajuanSatker {
        PengajuanSatker {
            id: format!("id-{kode}"),
            pengajuan_id: "p-1".to_string(),
            satker_id: kode.to_string(),
            satker_pusat_id: None,
            aktivitas_id: 1001,
            created_by: None,
            updated_by: None,
            created_at: String::new(),
            updated_at: String::new(),
            satker_nama: Some(nama.to_string()),
            satker_kode: Some(kode.to_string()),
            wilayah_code: wilayah.map(|(k, _)| k.to_string()),
            wilayah_nama: wilayah.map(|(_, n)| n.to_string()),
            aktivitas_label: None,
            total_pegawai: None,
            pegawai_roster: None,
            pegawai_terisi: None,
        }
    }

    fn contoh() -> Vec<PengajuanSatker> {
        vec![
            satker(
                "10.07",
                "KEJARI KOTA TASIKMALAYA",
                Some(("10", "KEJATI JAWA BARAT")),
            ),
            satker(
                "10.10",
                "KEJARI KAB TASIKMALAYA",
                Some(("10", "KEJATI JAWA BARAT")),
            ),
            satker(
                "11.01",
                "KEJARI SEMARANG",
                Some(("11", "KEJATI JAWA TENGAH")),
            ),
            satker("00.01", "KEJAKSAAN AGUNG", None),
        ]
    }

    #[test]
    fn the_wilayah_choices_are_the_distinct_kejati_of_the_campaign_by_name_with_pusat_last() {
        let w = opsi_wilayah(&contoh());
        let nama: Vec<_> = w.iter().map(|o| o.nama.as_str()).collect();
        assert_eq!(
            nama,
            [
                "KEJATI JAWA BARAT",
                "KEJATI JAWA TENGAH",
                LABEL_WILAYAH_PUSAT
            ]
        );
        assert_eq!(w[0].kode, "10", "dua satker, satu pilihan");
        assert_eq!(w[2].kode, WILAYAH_PUSAT);
    }

    /// Daftar satker datang berurutan menurut nama SATKER, bukan nama wilayah: Kejari "A" di Kejati Z
    /// mendahului Kejari "B" di Kejati A. Pilihan wilayah harus tetap berurutan menurut namanya sendiri.
    #[test]
    fn the_wilayah_choices_are_ordered_by_their_own_name_whatever_order_the_satker_arrive_in() {
        let terbalik = vec![
            satker("11.01", "KEJARI A", Some(("11", "KEJATI Z"))),
            satker("10.07", "KEJARI B", Some(("10", "KEJATI A"))),
            satker("12.01", "KEJARI C", Some(("12", "KEJATI M"))),
        ];
        let nama: Vec<_> = opsi_wilayah(&terbalik)
            .into_iter()
            .map(|o| o.nama)
            .collect();
        assert_eq!(nama, ["KEJATI A", "KEJATI M", "KEJATI Z"]);
    }

    #[test]
    fn a_campaign_without_any_pusat_satker_offers_no_pusat_choice() {
        let tanpa_pusat: Vec<_> = contoh()
            .into_iter()
            .filter(|s| s.wilayah_code.is_some())
            .collect();
        assert!(
            opsi_wilayah(&tanpa_pusat)
                .iter()
                .all(|o| o.kode != WILAYAH_PUSAT)
        );
    }

    #[test]
    fn no_satker_means_no_wilayah_choice() {
        assert!(opsi_wilayah(&[]).is_empty());
    }

    #[test]
    fn a_wilayah_without_a_name_is_shown_by_its_code() {
        let mut s = satker("10.07", "X", Some(("10", "")));
        s.wilayah_nama = None;
        assert_eq!(opsi_wilayah(&[s])[0].nama, "10");
    }

    #[test]
    fn no_wilayah_picked_means_every_satker_in_its_original_order() {
        let semua = contoh();
        let dipilih = satker_di_wilayah(&semua, None);
        let kode: Vec<_> = dipilih.iter().map(|s| s.satker_id.as_str()).collect();
        assert_eq!(kode, ["10.07", "10.10", "11.01", "00.01"]);
    }

    #[test]
    fn a_wilayah_narrows_the_satker_to_its_own() {
        let semua = contoh();
        let kode: Vec<_> = satker_di_wilayah(&semua, Some("10"))
            .iter()
            .map(|s| s.satker_id.clone())
            .collect();
        assert_eq!(kode, ["10.07", "10.10"]);
    }

    #[test]
    fn pusat_means_the_satker_under_no_kejati() {
        let semua = contoh();
        let kode: Vec<_> = satker_di_wilayah(&semua, Some(WILAYAH_PUSAT))
            .iter()
            .map(|s| s.satker_id.clone())
            .collect();
        assert_eq!(kode, ["00.01"]);
    }

    #[test]
    fn an_unknown_wilayah_has_no_satker_rather_than_all() {
        assert!(satker_di_wilayah(&contoh(), Some("99")).is_empty());
    }

    #[test]
    fn a_satker_is_named_by_its_name_or_else_by_its_code() {
        let mut s = satker("10.07", "KEJARI KOTA TASIKMALAYA", None);
        assert_eq!(nama_satker(&s), "KEJARI KOTA TASIKMALAYA");
        s.satker_nama = None;
        assert_eq!(nama_satker(&s), "10.07");
        s.satker_nama = Some(String::new());
        assert_eq!(nama_satker(&s), "10.07");
    }

    #[test]
    fn eselon_offers_levels_one_to_five_and_non_eselon_last() {
        let nilai: Vec<_> = OPSI_ESELON.iter().map(|(v, _)| *v).collect();
        assert_eq!(nilai, ["I", "II", "III", "IV", "V", ESELON_NON]);
        assert_eq!(OPSI_ESELON[5].1, "Non Eselon");
    }
}
