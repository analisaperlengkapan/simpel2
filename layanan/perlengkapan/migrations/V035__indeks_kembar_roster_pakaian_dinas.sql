-- ============================================================================
-- Migration: buang tiga indeks kembar pada tabel roster Pakaian Dinas
-- Description: V001 membuat tiga pasang indeks yang definisinya SAMA PERSIS (btree pada kolom yang sama):
--
--     pengajuan_pakaian_dinas_satker               idx_ppd_satker_pengajuan   = idx_ppd_satker_pengajuan_fk   (pengajuan_id)
--     pengajuan_pakaian_dinas_satker_pegawai       idx_ppd_pegawai_satker_fk  = idx_ppd_satker_pegawai_satker (pengajuan_satker_id)
--     pengajuan_pakaian_dinas_satker_pegawai_ukuran idx_ppd_ukuran_satker     = idx_ppd_ukuran_satker_fk      (pengajuan_satker_id)
--
--   Planner memakai satu dari tiap pasang (diperiksa di staging lewat pg_stat_user_indexes); yang lain hanya
--   menambah pekerjaan tiap INSERT/UPDATE/DELETE dan ruang disk. Membekukan roster nasional (43.666 pegawai)
--   menulis ke ketiga tabel itu, dan tiap indeks kembar ikut dipelihara.
--
--   Yang dibuang adalah anggota pasangan yang tak terpakai (0 pemindaian di staging) atau yang sepadan dengan
--   pasangannya; tak ada kode yang menyebut nama indeks itu (diperiksa dengan grep).
--
-- Aman untuk rollback: kode lama tak menyebut indeks menurut nama, dan indeks kembarnya tetap ada, jadi tiap kueri
--   tetap punya indeks yang sama. (Pembuangan biasanya ditunda satu rilis; di sini tak perlu, karena yang dibuang
--   hanya duplikat persis.)
-- Idempotent: DROP INDEX IF EXISTS.
-- ============================================================================

DROP INDEX IF EXISTS perlengkapan.idx_ppd_satker_pengajuan;
DROP INDEX IF EXISTS perlengkapan.idx_ppd_pegawai_satker_fk;
DROP INDEX IF EXISTS perlengkapan.idx_ppd_ukuran_satker;
