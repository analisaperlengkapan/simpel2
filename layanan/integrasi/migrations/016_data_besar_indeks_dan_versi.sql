-- ============================================================================
-- Migration: tampilan data besar — indeks urutan daftar dan penanda versi data
-- Description: Dua hal untuk halaman yang menampilkan ratusan ribu baris (Bank Aset, dasbor).
--
--   1. `idx_siman_aset_updated_at`: daftar Bank Aset diurutkan `updated_at DESC` dan tak punya indeks untuk itu,
--      sehingga TIAP halaman memindai seluruh tabel (624.533 baris) lalu mengurutkan. Diukur di staging pada
--      salinan sementara dengan indeks ini: halaman 1 dari 383 ms menjadi 0,06 ms, halaman offset 600.000 dari
--      886 ms menjadi 56 ms.
--
--   2. `data_versi`: agregat atas siman_aset (analitik, sebaran, opsi filter, hitungan, utilisasi dasbor) memakan
--      0,2-2,3 detik masing-masing dan dihitung ulang pada SETIAP permintaan, padahal datanya hanya berubah saat
--      sinkron. Layanan perlengkapan kini menyimpan hasilnya selama versi datanya sama. Versinya adalah
--      penghitung per tabel yang dinaikkan oleh pemicu tingkat-pernyataan pada tabel yang dibaca agregat itu
--      (siman_aset, mysimkari_satker, satker_code_map, satker_turunan); pemuatan ulang `mv_satker_code_map_auto`
--      terbaca dari relfilenode-nya (REFRESH membuatnya baru). Penghitung berupa BARIS, bukan sequence, dengan
--      sengaja: kenaikannya baru terlihat saat transaksi penulis commit, bersama datanya. Sequence terlihat
--      sebelum commit, sehingga pembaca bisa menyimpan data LAMA di bawah versi BARU dan basi sampai perubahan
--      berikutnya.
--
-- Aman untuk rollback (expand-only): tabel, fungsi, pemicu, dan indeks baru; kode lama tak membacanya.
-- Idempotent: IF NOT EXISTS / OR REPLACE (integrasi-migrate mengulang semua migrasi tiap deploy).
-- Tanpa CONCURRENTLY (runner satu transaksi, lihat infra/lint/check-sql-migrations.sh): pembangunan indeks
--   menahan tulis ke siman_aset ±1 detik.
-- ============================================================================

CREATE INDEX IF NOT EXISTS idx_siman_aset_updated_at ON integrasi.siman_aset (updated_at DESC);

CREATE TABLE IF NOT EXISTS integrasi.data_versi (
    tabel   TEXT PRIMARY KEY,
    counter BIGINT NOT NULL DEFAULT 0
);

COMMENT ON TABLE integrasi.data_versi IS
    'Penghitung perubahan per tabel, dinaikkan oleh pemicu tingkat-pernyataan (catat_perubahan). Dibaca layanan '
    'perlengkapan untuk menentukan apakah agregat yang disimpannya masih berlaku. Naik bersama commit penulisnya.';

CREATE OR REPLACE FUNCTION integrasi.catat_perubahan() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO integrasi.data_versi (tabel, counter) VALUES (TG_TABLE_NAME, 1)
    ON CONFLICT (tabel) DO UPDATE SET counter = integrasi.data_versi.counter + 1;
    RETURN NULL;
END;
$$;

CREATE OR REPLACE TRIGGER versi_siman_aset
    AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON integrasi.siman_aset
    FOR EACH STATEMENT EXECUTE FUNCTION integrasi.catat_perubahan();
CREATE OR REPLACE TRIGGER versi_mysimkari_satker
    AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON integrasi.mysimkari_satker
    FOR EACH STATEMENT EXECUTE FUNCTION integrasi.catat_perubahan();
CREATE OR REPLACE TRIGGER versi_satker_code_map
    AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON integrasi.satker_code_map
    FOR EACH STATEMENT EXECUTE FUNCTION integrasi.catat_perubahan();
CREATE OR REPLACE TRIGGER versi_satker_turunan
    AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON integrasi.satker_turunan
    FOR EACH STATEMENT EXECUTE FUNCTION integrasi.catat_perubahan();
