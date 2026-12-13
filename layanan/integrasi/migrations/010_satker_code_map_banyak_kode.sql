-- ============================================================================
-- Migration: satu satker MySIMKARI boleh memegang banyak kode keuangan SIMAN
-- Description: `satker_code_map` berkunci utama `kode_satker`, jadi satu satker
--   MySIMKARI hanya bisa dipetakan ke SATU kode keuangan. Kenyataannya tidak
--   begitu:
--     * MySIMKARI hanya punya satu satker pusat (`00` KEJAKSAAN AGUNG), sedangkan
--       SIMAN memecahnya per unit: tiap Jaksa Agung Muda, Badiklat, Badan
--       Pemulihan Aset, atase di luar negeri, dan rumah sakit Adhyaksa punya
--       kode keuangan sendiri (wilayah `0199`, kecuali RS).
--     * satu kantor bisa memegang dua kode (mis. Kejari Tanjung Balai).
--   View `v_satker_code_map` sudah berbasis SIMAN (satu baris per kode
--   keuangan) dan kunci unik `uq_satker_code_map_kdkeu` sudah menjamin satu kode
--   keuangan hanya punya satu satker. Yang menghalangi hanya kunci utama ini.
--
-- Perubahan: kunci utama pindah ke kolom `id` buatan; `kode_satker` tetap
--   NOT NULL dan diberi indeks biasa. Konsumen membaca lewat view, jadi tidak
--   ada yang berubah bagi mereka; kode lama yang di-rollback tetap jalan.
--
-- Dijalankan ulang tiap `integrasi-migrate` (semua migrasi dipakai ulang): bagian
-- yang mengubah kunci hanya bekerja bila kunci lama masih ada.
-- Expand/contract: bagian "expand" saja (melonggarkan kunci, tak ada yang dihapus).
-- ============================================================================

SET search_path TO integrasi, public;
SET LOCAL lock_timeout = '15s';

DO $do$
BEGIN
    IF EXISTS (
        SELECT 1 FROM pg_constraint
         WHERE conrelid = 'integrasi.satker_code_map'::regclass
           AND conname  = 'satker_code_map_pkey'
           AND pg_get_constraintdef(oid) = 'PRIMARY KEY (kode_satker)'
    ) THEN
        ALTER TABLE integrasi.satker_code_map DROP CONSTRAINT satker_code_map_pkey;
        ALTER TABLE integrasi.satker_code_map ALTER COLUMN kode_satker SET NOT NULL;
        ALTER TABLE integrasi.satker_code_map
            ADD COLUMN IF NOT EXISTS id BIGINT GENERATED ALWAYS AS IDENTITY;
        ALTER TABLE integrasi.satker_code_map
            ADD CONSTRAINT satker_code_map_pkey PRIMARY KEY (id);
    END IF;
END
$do$;

CREATE INDEX IF NOT EXISTS idx_satker_code_map_kode
    ON integrasi.satker_code_map (kode_satker);

COMMENT ON TABLE integrasi.satker_code_map IS
    'Silang kode MySIMKARI kode_satker <-> SIMAN kdsatker_keu. Banyak kode keuangan '
    'boleh menunjuk satu satker (unit pusat, kode ganda); satu kode keuangan hanya '
    'untuk satu satker (uq_satker_code_map_kdkeu). Baris di sini menimpa pencocokan '
    'nama otomatis.';
