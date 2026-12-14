-- ============================================================================
-- Migration: catatan mutasi pegawai MySIMKARI
-- Description: tiap tarikan MySIMKARI menimpa `mysimkari_pegawai` di tempat. Pegawai yang
--   pindah satker, ganti jabatan, atau tak muncul lagi (pensiun, mutasi keluar) tidak
--   meninggalkan jejak apa pun, dan tidak ada yang bisa bereaksi terhadapnya (akun
--   login pegawai pensiun tetap aktif; operator yang pindah tetap memegang satker lama).
--
--   Keadaan terkini TETAP di `mysimkari_pegawai` (pembaca yang ada tak berubah). Di
--   samping itu:
--     * `pegawai_terakhir` = foto keadaan pada tarikan terakhir yang dicatat;
--     * `pegawai_mutasi`   = catatan yang hanya bertambah: baru, pindah_satker,
--       ganti_jabatan, nonaktif, aktif_kembali.
--   `catat_mutasi_pegawai()` membandingkan keadaan sekarang dengan foto itu, menulis
--   selisihnya, lalu memperbarui foto. Dipanggil di akhir tarikan pegawai, SESUDAH
--   `terapkan_satker_turunan()`, sehingga pemisahan satker turunan (tarikan menimpa
--   pegawai ke induk lalu memindahkannya lagi) tidak tercatat sebagai mutasi.
--
--   Pemanggilan pertama hanya membuat foto dasar tanpa mencatat apa pun (43 ribu
--   "baru" bukan mutasi).
--
--   DATA PRIBADI: hanya NIP, jenis, satker dan jabatan dari/ke, waktu. Tanpa nama,
--   HP, alamat. Belum ada masa simpan otomatis: tentukan sebelum tabel membesar.
-- Expand/contract: tabel dan fungsi baru saja.
-- ============================================================================

SET search_path TO integrasi, public;
SET LOCAL lock_timeout = '15s';

CREATE TABLE IF NOT EXISTS integrasi.pegawai_terakhir (
    nip         TEXT PRIMARY KEY,
    satker_kode TEXT,
    jabatan     TEXT,
    status      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS integrasi.pegawai_mutasi (
    id            BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    nip           TEXT NOT NULL,
    jenis         TEXT NOT NULL
                  CHECK (jenis IN ('baru', 'pindah_satker', 'ganti_jabatan', 'nonaktif', 'aktif_kembali')),
    satker_dari   TEXT,
    satker_ke     TEXT,
    jabatan_dari  TEXT,
    jabatan_ke    TEXT,
    terjadi_pada  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_pegawai_mutasi_nip ON integrasi.pegawai_mutasi (nip, terjadi_pada);

CREATE OR REPLACE FUNCTION integrasi.catat_mutasi_pegawai()
RETURNS INTEGER
LANGUAGE plpgsql AS $fn$
DECLARE
    dicatat INTEGER := 0;
    ada_foto BOOLEAN;
BEGIN
    CREATE TEMP TABLE IF NOT EXISTS _pegawai_sekarang (
        nip TEXT PRIMARY KEY, satker_kode TEXT, jabatan TEXT, status TEXT NOT NULL
    ) ON COMMIT DROP;
    TRUNCATE _pegawai_sekarang;

    -- Satker diterjemahkan ke kodenya (bukan id API), supaya perubahan id tak tampak sebagai pindah.
    INSERT INTO _pegawai_sekarang (nip, satker_kode, jabatan, status)
    SELECT p.nip,
           (SELECT s.kode_satker FROM integrasi.mysimkari_satker s
             WHERE s.api_id = p.satker_id OR s.kode_satker = p.satker_id
             ORDER BY (s.api_id = p.satker_id) DESC LIMIT 1),
           p.jabatan,
           p.status_pegawai
    FROM integrasi.mysimkari_pegawai p
    WHERE p.nip IS NOT NULL AND p.nip <> ''
    ON CONFLICT (nip) DO NOTHING;

    SELECT EXISTS (SELECT 1 FROM integrasi.pegawai_terakhir) INTO ada_foto;

    IF ada_foto THEN
        INSERT INTO integrasi.pegawai_mutasi (nip, jenis, satker_dari, satker_ke, jabatan_dari, jabatan_ke)
        SELECT s.nip, 'baru', NULL, s.satker_kode, NULL, s.jabatan
          FROM _pegawai_sekarang s
         WHERE NOT EXISTS (SELECT 1 FROM integrasi.pegawai_terakhir t WHERE t.nip = s.nip)
        UNION ALL
        SELECT s.nip, 'nonaktif', t.satker_kode, s.satker_kode, t.jabatan, s.jabatan
          FROM _pegawai_sekarang s JOIN integrasi.pegawai_terakhir t USING (nip)
         WHERE t.status = 'aktif' AND s.status <> 'aktif'
        UNION ALL
        SELECT s.nip, 'aktif_kembali', t.satker_kode, s.satker_kode, t.jabatan, s.jabatan
          FROM _pegawai_sekarang s JOIN integrasi.pegawai_terakhir t USING (nip)
         WHERE t.status <> 'aktif' AND s.status = 'aktif'
        UNION ALL
        SELECT s.nip, 'pindah_satker', t.satker_kode, s.satker_kode, t.jabatan, s.jabatan
          FROM _pegawai_sekarang s JOIN integrasi.pegawai_terakhir t USING (nip)
         WHERE t.status = 'aktif' AND s.status = 'aktif'
           AND t.satker_kode IS DISTINCT FROM s.satker_kode
        UNION ALL
        SELECT s.nip, 'ganti_jabatan', t.satker_kode, s.satker_kode, t.jabatan, s.jabatan
          FROM _pegawai_sekarang s JOIN integrasi.pegawai_terakhir t USING (nip)
         WHERE t.status = 'aktif' AND s.status = 'aktif'
           AND t.jabatan IS DISTINCT FROM s.jabatan;
        GET DIAGNOSTICS dicatat = ROW_COUNT;
    END IF;

    INSERT INTO integrasi.pegawai_terakhir (nip, satker_kode, jabatan, status)
    SELECT nip, satker_kode, jabatan, status FROM _pegawai_sekarang
    ON CONFLICT (nip) DO UPDATE SET
        satker_kode = EXCLUDED.satker_kode,
        jabatan     = EXCLUDED.jabatan,
        status      = EXCLUDED.status;

    RETURN dicatat;
END
$fn$;

COMMENT ON TABLE integrasi.pegawai_mutasi IS
    'Catatan yang hanya bertambah: pegawai baru, pindah satker, ganti jabatan, nonaktif, '
    'aktif kembali. Ditulis oleh catat_mutasi_pegawai() di akhir tarikan pegawai.';

SELECT integrasi.catat_mutasi_pegawai();
