-- ============================================================================
-- Migration: indeks trigram untuk pencarian Bank Aset
-- Description: Pencarian daftar Bank Aset memakai
--     (ur_sskel ILIKE '%q%' OR nama ILIKE '%q%' OR kd_brg ILIKE '%q%' OR no_aset ILIKE '%q%' OR merk ILIKE '%q%')
--   pada 624.533 baris, tanpa indeks yang bisa melayaninya: pemindaian paralel seluruh tabel,
--   2,4-2,9 detik untuk SATU kueri pada basis data yang sepi (diukur di staging 2026-12-16; EXPLAIN:
--   Parallel Seq Scan, 207.158 baris tersaring per pekerja). Halaman daftar mengirim beberapa kueri
--   sejenis sekaligus (daftar, hitungan, opsi filter, pencarian dua kali), sehingga di bawah beban
--   beberapa pengguna atau tiga worker e2e satu pencarian melewati 20 detik (rc3: spek "search
--   narrows to the matching asset" gagal), dan spek harus berulang kali diberi batas tunggu lebih longgar.
--
--   Lima indeks GIN trigram (`pg_trgm`, sudah terpasang oleh 002) di kolom yang dicari. Pada salinan
--   sementara tabel itu di staging: kelimanya terbangun dalam ±6,5 detik (69 MB) dan satu pencarian
--   turun dari 2.400-2.900 ms menjadi 6 ms (BitmapOr atas kelima indeks; hasil sama).
--
-- Aman untuk rollback (expand-only): hanya menambah indeks; kode lama tak terpengaruh.
-- Idempotent: `IF NOT EXISTS` (integrasi-migrate mengulang semua migrasi tiap deploy).
-- Tanpa CONCURRENTLY (runner satu transaksi, lihat infra/lint/check-sql-migrations.sh): pembangunan
--   menahan tulis ke siman_aset ±7 detik; sinkron SIMAN menulis lewat CronJob, bukan terus-menerus.
-- ============================================================================

CREATE INDEX IF NOT EXISTS idx_siman_aset_ur_sskel_trgm ON integrasi.siman_aset USING gin (ur_sskel gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_siman_aset_nama_trgm ON integrasi.siman_aset USING gin (nama gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_siman_aset_kd_brg_trgm ON integrasi.siman_aset USING gin (kd_brg gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_siman_aset_no_aset_trgm ON integrasi.siman_aset USING gin (no_aset gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_siman_aset_merk_trgm ON integrasi.siman_aset USING gin (merk gin_trgm_ops);
