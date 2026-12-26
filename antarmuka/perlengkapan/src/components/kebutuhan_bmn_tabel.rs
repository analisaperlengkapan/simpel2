//! Baris ekspor tiga tabel Kebutuhan BMN yang datanya termuat penuh: satker di halaman detail, daftar
//! barang satu satker, dan analisis kelayakan per barang.
//!
//! Satu fungsi per tabel menyusun [`BarisTabel`]: teks yang dicari, dan sel seperti tampil di layar. Bahan
//! cari yang sama menyembunyikan baris di layar, menghitung "n cocok", dan menyaring berkas ekspor (lihat
//! `lib_ui::components::data_table`). Aturan yang berlaku di semua fungsi:
//!
//! - **Yang dicari hanya teks yang mengenali baris** (nama, kode, status, alasan, rekomendasi). Angka pendek
//!   ("2") cocok di mana-mana dan membuat saringan lemah, jadi jumlah dan gap tak masuk bahan cari.
//! - **Sel yang di layar tampil "-" karena kosong ditulis kosong di berkas**: "-" di awal sel dinetralkan
//!   penetral rumus menjadi `'-`.
//! - **Sel gabungan di layar dipecah**: "5 unit" menjadi Jumlah (angka) dan Satuan, dan Gap "+3" ditulis `3`,
//!   supaya kolomnya bisa dijumlahkan di lembar kerja. Kolom angka dinyatakan di `KOLOM_ANGKA_*`.

use crate::api::{
    BarangWithExistingInventory, KebutuhanBmnStatus, PengajuanKebutuhanBmnBarang,
    PengajuanKebutuhanBmnSatker,
};
use lib_ui::components::data_table::{BarisTabel, search_haystack};

/// Kolom berkas tabel satker di halaman detail; Prioritas adalah urutan (angka, supaya terurut benar).
pub const KOLOM_SATKER: [&str; 3] = ["Nama satker", "Status", "Prioritas"];
pub const KOLOM_ANGKA_SATKER: [usize; 1] = [2];

/// Nama satker seperti tampil di layar: bila belum punya nama, kodenya.
pub fn nama_satker(s: &PengajuanKebutuhanBmnSatker) -> String {
    s.satker_nama.clone().unwrap_or_else(|| s.satker_id.clone())
}

/// Kata status seperti tampil di lencana layar.
pub fn label_status(kode: i32) -> &'static str {
    KebutuhanBmnStatus::from_code(kode)
        .map(|s| s.label())
        .unwrap_or("Unknown")
}

/// Satu satker di halaman detail. Dicari menurut nama dan kata status ("Disetujui", "Draft").
pub fn baris_satker(s: &PengajuanKebutuhanBmnSatker) -> BarisTabel {
    let nama = nama_satker(s);
    let status = label_status(s.status_kode);
    BarisTabel::new(
        search_haystack([Some(nama.as_str()), Some(status)]),
        [nama, status.to_string(), s.prioritas.to_string()],
    )
}

/// Kolom berkas daftar barang. Jumlah dan Disetujui di layar tampil sebagai "5 unit" dan "5"; di berkas
/// satuan berdiri sendiri supaya jumlahnya angka.
pub const KOLOM_BARANG: [&str; 7] = [
    "Nama barang",
    "Kode",
    "Jumlah",
    "Satuan",
    "Disetujui",
    "Prioritas",
    "Alasan",
];
pub const KOLOM_ANGKA_BARANG: [usize; 3] = [2, 4, 5];

/// Satu barang yang diminta satker. Dicari menurut nama, kode, satuan, dan alasan.
pub fn baris_barang(b: &PengajuanKebutuhanBmnBarang) -> BarisTabel {
    let kode = b.kode_barang.clone().unwrap_or_default();
    let alasan = b.alasan.clone().unwrap_or_default();
    BarisTabel::new(
        search_haystack([
            Some(b.nama.as_str()),
            Some(kode.as_str()),
            Some(b.satuan.as_str()),
            Some(alasan.as_str()),
        ]),
        [
            b.nama.clone(),
            kode,
            b.jumlah.to_string(),
            b.satuan.clone(),
            b.jml_setuju.to_string(),
            b.prioritas.to_string(),
            alasan,
        ],
    )
}

/// Kolom berkas analisis per barang. "Sudah ada di SIMAN" adalah jumlah aset yang ditemukan; daftar asetnya
/// ada di laci tiap baris dan tidak ikut berkas.
pub const KOLOM_ANALISIS: [&str; 5] = [
    "Nama barang",
    "Diminta",
    "Sudah ada di SIMAN",
    "Selisih",
    "Rekomendasi",
];
pub const KOLOM_ANGKA_ANALISIS: [usize; 3] = [1, 2, 3];

/// Satu barang beserta hasil analisisnya. Dicari menurut nama barang dan teks rekomendasi. Selisih ditulis
/// bilangan bertanda (`3`, `-2`), tanpa "+" di depan seperti di layar: "+3" bukan bilangan polos.
pub fn baris_analisis(item: &BarangWithExistingInventory) -> BarisTabel {
    BarisTabel::new(
        search_haystack([
            Some(item.barang.nama.as_str()),
            Some(item.recommendation.as_str()),
        ]),
        [
            item.barang.nama.clone(),
            item.barang.jumlah.to_string(),
            item.existing_assets.len().to_string(),
            item.gap.to_string(),
            item.recommendation.clone(),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::ExistingAssetInfo;
    use lib_ui::components::data_table::{matches_all, search_terms, tabel_tersaring};
    use serde_json::json;

    fn barang(nama: &str, kode: Option<&str>, alasan: Option<&str>) -> PengajuanKebutuhanBmnBarang {
        PengajuanKebutuhanBmnBarang {
            id: "b1".into(),
            pengajuan_satker_id: "s1".into(),
            nama: nama.into(),
            kode_barang: kode.map(str::to_string),
            jumlah: 5,
            satuan: "unit".into(),
            jml_setuju: 3,
            alasan: alasan.map(str::to_string),
            keterangan: None,
            prioritas: 2,
            skor: 0.0,
            file_pendukung: json!(null),
            existing_count: 0,
            existing_condition: None,
            created_by: None,
            updated_by: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn cocok(b: &BarisTabel, kueri: &str) -> bool {
        matches_all(&b.bahan, &search_terms(kueri))
    }

    #[test]
    fn a_goods_row_splits_quantity_from_unit_and_has_one_cell_per_column() {
        let b = baris_barang(&barang(
            "Laptop",
            Some("3.10.01.02.001"),
            Some("Peremajaan"),
        ));
        assert_eq!(b.sel.len(), KOLOM_BARANG.len());
        assert_eq!(
            b.sel,
            [
                "Laptop",
                "3.10.01.02.001",
                "5",
                "unit",
                "3",
                "2",
                "Peremajaan"
            ]
        );
    }

    #[test]
    fn a_missing_code_or_reason_is_an_empty_cell_not_a_dash() {
        // Di layar "-"; di berkas "-" di awal sel dinetralkan menjadi `'-`.
        let b = baris_barang(&barang("Laptop", None, None));
        assert_eq!(b.sel[1], "");
        assert_eq!(b.sel[6], "");
    }

    #[test]
    fn goods_are_found_by_name_code_unit_and_reason_but_not_by_a_figure() {
        let b = baris_barang(&barang(
            "Laptop",
            Some("3.10.01.02.001"),
            Some("Peremajaan"),
        ));
        assert!(cocok(&b, "laptop"));
        assert!(cocok(&b, "3.10.01"));
        assert!(cocok(&b, "unit"));
        assert!(cocok(&b, "peremajaan"));
        assert!(!cocok(&b, "5"), "jumlah bukan bahan cari");
        assert!(!cocok(&b, "ahmad"));
    }

    #[test]
    fn a_satker_without_a_name_is_shown_and_exported_by_its_code() {
        let s = PengajuanKebutuhanBmnSatker {
            satker_id: "0200010".into(),
            satker_nama: None,
            status_kode: 2001,
            prioritas: 4,
            ..satker_kosong()
        };
        let b = baris_satker(&s);
        assert_eq!(b.sel[0], "0200010");
        assert_eq!(b.sel[2], "4");
        assert!(cocok(&b, "0200010"));
    }

    #[test]
    fn a_satker_is_found_by_the_word_of_its_status_and_the_file_carries_that_word() {
        let s = PengajuanKebutuhanBmnSatker {
            satker_id: "0200010".into(),
            satker_nama: Some("Kejaksaan Negeri Bandung".into()),
            status_kode: 2001,
            prioritas: 1,
            ..satker_kosong()
        };
        let b = baris_satker(&s);
        let kata = label_status(2001);
        assert_eq!(b.sel[1], kata);
        assert!(
            cocok(&b, &kata.to_lowercase()),
            "kata status yang tampil ikut dicari"
        );
        assert!(cocok(&b, "bandung"));
        assert_eq!(
            label_status(-1),
            "Unknown",
            "kode tak dikenal seperti di layar"
        );
    }

    #[test]
    fn the_gap_is_a_plain_signed_number_and_the_asset_count_is_a_count() {
        let item = BarangWithExistingInventory {
            barang: barang("Laptop", None, None),
            existing_assets: vec![
                ExistingAssetInfo {
                    no_aset: "A1".into(),
                    nama_aset: "Laptop lama".into(),
                    kondisi: "Baik".into(),
                    lokasi: None,
                },
                ExistingAssetInfo {
                    no_aset: "A2".into(),
                    nama_aset: "Laptop lama 2".into(),
                    kondisi: "Rusak".into(),
                    lokasi: None,
                },
            ],
            gap: 3,
            recommendation: "Ajukan pengadaan".into(),
        };
        let b = baris_analisis(&item);
        assert_eq!(b.sel, ["Laptop", "5", "2", "3", "Ajukan pengadaan"]);
        assert_eq!(b.sel.len(), KOLOM_ANALISIS.len());
        let surplus = BarangWithExistingInventory { gap: -2, ..item };
        assert_eq!(baris_analisis(&surplus).sel[3], "-2");
    }

    #[test]
    fn the_analysis_is_found_by_goods_name_and_recommendation_not_by_an_asset_in_the_drawer() {
        let item = BarangWithExistingInventory {
            barang: barang("Laptop", None, None),
            existing_assets: vec![ExistingAssetInfo {
                no_aset: "A1".into(),
                nama_aset: "Printer tua".into(),
                kondisi: "Baik".into(),
                lokasi: None,
            }],
            gap: 0,
            recommendation: "Kebutuhan terpenuhi".into(),
        };
        let b = baris_analisis(&item);
        assert!(cocok(&b, "laptop"));
        assert!(cocok(&b, "terpenuhi"));
        assert!(
            !cocok(&b, "printer"),
            "isi laci tak ikut dicari maupun diekspor"
        );
    }

    #[test]
    fn the_file_holds_what_the_search_leaves_visible_and_every_row_when_long() {
        let baris: Vec<_> = (1..=30)
            .map(|i| baris_barang(&barang(&format!("Barang nomor {i}"), None, None)))
            .collect();
        assert_eq!(
            tabel_tersaring("x", KOLOM_BARANG, &baris, "").baris.len(),
            30
        );
        let satu = tabel_tersaring("x", KOLOM_BARANG, &baris, "nomor 30");
        assert_eq!(satu.baris.len(), 1);
        assert_eq!(satu.baris[0][0], "Barang nomor 30");
    }

    fn satker_kosong() -> PengajuanKebutuhanBmnSatker {
        serde_json::from_value(json!({
            "id": "s1", "pengajuan_id": "p1", "satker_id": "x", "satker_pusat_id": null,
            "satker_nama": null, "status_kode": 2000, "prioritas": 1,
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"
        }))
        .expect("satker minimal")
    }
}
