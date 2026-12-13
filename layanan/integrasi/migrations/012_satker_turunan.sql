-- ============================================================================
-- Migration: satker turunan (unit yang MySIMKARI gabungkan ke satker induknya)
-- Description: MySIMKARI memuat Rumah Sakit Adhyaksa (Jakarta, Jawa Timur, Banten) di
--   satker pusat `00` KEJAKSAAN AGUNG, sedangkan SIMAN memberi tiap RS kode keuangan
--   sendiri dan pemilik sistem ingin tiap RS menjadi satkernya sendiri. Memetakan
--   aset mereka ke `00` akan membuat 5.578 pegawai Kejaksaan Agung melihat aset RS.
--
--   Cara kerja: tabel `satker_turunan` menyatakan "pegawai di satker induk yang
--   jabatannya cocok dengan pola ini adalah anggota satker turunan ini". Fungsi
--   `terapkan_satker_turunan()` (a) membuat satker turunan sebagai baris biasa di
--   `mysimkari_satker` (api_id `turunan-<kode>`, induk = satker induk), (b) memindahkan
--   pegawai aktif yang cocok, (c) memetakan kode keuangan SIMAN-nya. Karena
--   hasilnya satker biasa, daftar pegawai, Pakaian Dinas, dan Bank Aset tidak perlu
--   tahu bahwa ia turunan.
--
--   Fungsi ini dijalankan di sini dan di AKHIR tiap tarikan pegawai MySIMKARI: tarikan
--   menimpa `satker_id` dengan satker induk, jadi pemindahan harus diterapkan lagi.
--   Idempotent. Kode satker turunan memakai kode 6 digit SIMAN (bukan bertitik),
--   sehingga tak pernah bentrok dengan kode MySIMKARI; bila MySIMKARI kelak memuat satker
--   itu sendiri, baris dari API menggantikan baris turunan.
--
--   Yang SENGAJA tidak ikut: 71 pegawai yang jabatannya hanya "RS Adhyaksa" tanpa
--   nama wilayah (tak bisa dipastikan RS mana), satu pegawai RS Adhyaksa Jambi (tak
--   ada kode SIMAN-nya), dan Klinik Adhyaksa / Pusat Kesehatan Yustisial. Mereka tetap
--   di satker induk.
-- Expand/contract: additive (tabel dan fungsi baru; pegawai yang dipindah kembali
--   ke induk oleh kode lama pada tarikan berikutnya).
-- ============================================================================

SET search_path TO integrasi, public;
SET LOCAL lock_timeout = '15s';

CREATE TABLE IF NOT EXISTS integrasi.satker_turunan (
    kode_satker   TEXT PRIMARY KEY,
    nama_satker   TEXT NOT NULL,
    tipe_satker   TEXT NOT NULL DEFAULT 'Unit Khusus',
    provinsi      TEXT,
    induk_kode    TEXT NOT NULL,
    pola_jabatan  TEXT NOT NULL,
    kdsatker_keu  TEXT,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

INSERT INTO integrasi.satker_turunan
    (kode_satker, nama_satker, tipe_satker, provinsi, induk_kode, pola_jabatan, kdsatker_keu)
VALUES
    ('626351', 'RUMAH SAKIT ADHYAKSA JAKARTA',     'Rumah Sakit', 'DKI JAKARTA', '00',
     '(rumah sakit|rsu|rs)( umum)? adhyaksa\s+jakarta',     '006010100626351000KD'),
    ('691160', 'RUMAH SAKIT ADHYAKSA JAWA TIMUR',  'Rumah Sakit', 'JAWA TIMUR',  '00',
     '(rumah sakit|rsu|rs)( umum)? adhyaksa\s+jawa timur',  '006010500691160000KD'),
    ('626352', 'RUMAH SAKIT ADHYAKSA BANTEN',      'Rumah Sakit', 'BANTEN',      '00',
     '(rumah sakit|rsu|rs)( umum)? adhyaksa\s+banten',      '006012900626352000KD')
ON CONFLICT (kode_satker) DO NOTHING;

CREATE OR REPLACE FUNCTION integrasi.terapkan_satker_turunan()
RETURNS TABLE (satker_dibuat INTEGER, pegawai_dipindah INTEGER)
LANGUAGE plpgsql AS $fn$
DECLARE
    a INTEGER;
    b INTEGER;
    tertinggi BIGINT;
    saat_ini  BIGINT;
BEGIN
    -- Data yang dimuat dengan id eksplisit (seed, salinan) tidak memajukan sequence, dan
    -- INSERT di bawah lalu menabrak `mysimkari_satker_pkey`. Sequence hanya dimajukan, tak
    -- pernah dimundurkan.
    SELECT COALESCE(max(id), 0) INTO tertinggi FROM integrasi.mysimkari_satker;
    SELECT last_value INTO saat_ini FROM integrasi.mysimkari_satker_id_seq;
    IF tertinggi > saat_ini THEN
        PERFORM setval('integrasi.mysimkari_satker_id_seq', tertinggi);
    END IF;

    -- (a) satker turunan sebagai baris satker biasa. Baris dari API (api_id bukan
    -- `turunan-%`) tak pernah ditimpa.
    INSERT INTO integrasi.mysimkari_satker
        (api_id, kode_satker, nama_satker, tipe_satker, provinsi, parent_id, synced_at)
    SELECT 'turunan-' || t.kode_satker, t.kode_satker, t.nama_satker, t.tipe_satker,
           t.provinsi, i.api_id, now()
    FROM integrasi.satker_turunan t
    JOIN integrasi.mysimkari_satker i ON i.kode_satker = t.induk_kode
    ON CONFLICT (kode_satker) DO UPDATE SET
        nama_satker = EXCLUDED.nama_satker,
        tipe_satker = EXCLUDED.tipe_satker,
        provinsi    = EXCLUDED.provinsi,
        parent_id   = EXCLUDED.parent_id,
        synced_at   = now(),
        updated_at  = now()
    WHERE integrasi.mysimkari_satker.api_id LIKE 'turunan-%';
    GET DIAGNOSTICS a = ROW_COUNT;

    -- (b) pegawai aktif di satker induk yang jabatannya cocok pindah ke turunannya.
    UPDATE integrasi.mysimkari_pegawai p
       SET satker_id   = d.api_id,
           nama_satker = t.nama_satker,
           updated_at  = now()
      FROM integrasi.satker_turunan t
      JOIN integrasi.mysimkari_satker i ON i.kode_satker = t.induk_kode
      JOIN integrasi.mysimkari_satker d ON d.kode_satker = t.kode_satker
     WHERE p.status_pegawai = 'aktif'
       AND p.satker_id IN (i.api_id, i.kode_satker)
       AND p.jabatan ~* t.pola_jabatan;
    GET DIAGNOSTICS b = ROW_COUNT;

    -- (c) kode keuangan SIMAN-nya. Koreksi manual yang sudah ada tak ditimpa.
    INSERT INTO integrasi.satker_code_map
        (kode_satker, kdsatker_keu, nama_satker, match_method, verified, notes)
    SELECT t.kode_satker, t.kdsatker_keu, t.nama_satker, 'manual', FALSE, 'satker turunan'
    FROM integrasi.satker_turunan t
    WHERE t.kdsatker_keu IS NOT NULL
      AND EXISTS (SELECT 1 FROM integrasi.mysimkari_satker m WHERE m.kode_satker = t.kode_satker)
    ON CONFLICT (kdsatker_keu) WHERE kdsatker_keu IS NOT NULL DO NOTHING;

    RETURN QUERY SELECT a, b;
END
$fn$;

COMMENT ON TABLE integrasi.satker_turunan IS
    'Unit yang MySIMKARI gabungkan ke satker induknya tetapi diperlakukan sebagai satker '
    'sendiri (mis. RS Adhyaksa). Diterapkan oleh terapkan_satker_turunan() di migrasi '
    'dan di akhir tiap tarikan pegawai.';

SELECT * FROM integrasi.terapkan_satker_turunan();
