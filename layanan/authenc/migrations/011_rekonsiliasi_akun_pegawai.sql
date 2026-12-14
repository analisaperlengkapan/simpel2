-- ============================================================================
-- Migration: akun login mengikuti data pegawai MySIMKARI
-- Description: MySIMKARI adalah sumber identitas, tetapi akun di authenc dibuat sekali dan tak
--   pernah dicocokkan lagi. Pegawai yang pensiun tetap punya akun aktif; operator yang pindah
--   tetap memegang `satker_code` lama, jadi tetap melihat data satker lamanya; dan pemisahan
--   satker turunan (RS Adhyaksa, unit pusat, atase) memindahkan ±5.600 pegawai ke satker baru
--   yang tak diketahui akun mereka.
--
--   `sesuaikan_akun_dari_pegawai()` menyamakan akun dengan keadaan pegawai SAAT INI (berbasis
--   keadaan, bukan peristiwa, jadi menyembuhkan diri dan tak bergantung pada urutan tarikan):
--     * pindah satker  : `users.satker_code` := satker pegawai sekarang;
--     * pegawai nonaktif (tak muncul lagi di MySIMKARI): akun dinonaktifkan, ditandai
--       `pegawai_nonaktif_mysimkari`;
--     * pegawai muncul lagi: akun yang DIMATIKAN OLEH FUNGSI INI diaktifkan kembali. Akun yang
--       dimatikan admin (tanpa tanda) atau oleh kunci sandi awal tak pernah diaktifkan di sini.
--   Keputusan pemilik sistem: mutasi langsung diterapkan, tanpa tinjauan. Karena semuanya bisa
--   dibalik oleh tarikan berikutnya, tarikan yang salah baca paling lama memutus akun sampai
--   tarikan berikutnya, tak menghapus apa pun.
--   * Admin permanen tak pernah dinonaktifkan di sini (jangan mengunci sistem karena satu glitch).
--   * Tiap tindakan menulis `audit_logs`; fungsi mengembalikan (user_id, tindakan) supaya
--     server mencabut token akun yang dinonaktifkan atau pindah satker.
--   * Pegawai yang tak ada di MySIMKARI, atau satkernya tak dikenal, tak disentuh.
--   * Bila skema `integrasi` belum ada (authenc diinstal lebih dulu), tak melakukan apa pun.
-- Expand/contract: fungsi baru saja (kolom penanda dari 010).
-- ============================================================================

SET search_path TO authenc, public;

CREATE OR REPLACE FUNCTION authenc.sesuaikan_akun_dari_pegawai()
RETURNS TABLE (user_id UUID, tindakan TEXT)
LANGUAGE plpgsql AS $fn$
BEGIN
    IF to_regclass('integrasi.mysimkari_pegawai') IS NULL
       OR to_regclass('integrasi.mysimkari_satker') IS NULL THEN
        RETURN;
    END IF;

    RETURN QUERY
    WITH pegawai AS (
        SELECT p.nip, p.status_pegawai,
               (SELECT s.kode_satker
                  FROM integrasi.mysimkari_satker s
                 WHERE s.api_id = p.satker_id OR s.kode_satker = p.satker_id
                 ORDER BY (s.api_id = p.satker_id) DESC LIMIT 1) AS kode
          FROM integrasi.mysimkari_pegawai p
    ),
    nonaktif AS (
        UPDATE authenc.users u
           SET enabled = FALSE,
               dinonaktifkan_otomatis_karena = 'pegawai_nonaktif_mysimkari',
               updated_at = now()
          FROM pegawai p
         WHERE u.nip = p.nip AND u.deleted_at IS NULL AND u.enabled
           AND p.status_pegawai <> 'aktif'
           AND NOT EXISTS (
               SELECT 1 FROM authenc.user_roles ur
                 JOIN authenc.roles r ON r.id = ur.role_id AND r.name = 'admin' AND r.deleted_at IS NULL
                WHERE ur.user_id = u.id AND ur.valid_until IS NULL)
        RETURNING u.id AS uid, 'nonaktifkan'::TEXT AS aksi, NULL::TEXT AS lama, NULL::TEXT AS baru
    ),
    aktif AS (
        UPDATE authenc.users u
           SET enabled = TRUE,
               dinonaktifkan_otomatis_karena = NULL,
               updated_at = now()
          FROM pegawai p
         WHERE u.nip = p.nip AND u.deleted_at IS NULL AND NOT u.enabled
           AND u.dinonaktifkan_otomatis_karena = 'pegawai_nonaktif_mysimkari'
           AND p.status_pegawai = 'aktif'
        RETURNING u.id AS uid, 'aktifkan'::TEXT AS aksi, NULL::TEXT AS lama, NULL::TEXT AS baru
    ),
    pindah AS (
        UPDATE authenc.users u
           SET satker_code = p.kode, updated_at = now()
          FROM pegawai p, authenc.users o
         WHERE u.nip = p.nip AND u.deleted_at IS NULL AND o.id = u.id
           AND p.status_pegawai = 'aktif' AND p.kode IS NOT NULL
           AND u.satker_code IS DISTINCT FROM p.kode
        RETURNING u.id AS uid, 'pindah_satker'::TEXT AS aksi, o.satker_code AS lama, p.kode AS baru
    ),
    semua AS (
        SELECT * FROM nonaktif UNION ALL SELECT * FROM aktif UNION ALL SELECT * FROM pindah
    ),
    catatan AS (
        INSERT INTO authenc.audit_logs (event_type, user_id, resource_type, resource_id, action, status, details)
        SELECT 'user.sinkron_mysimkari', s.uid, 'user', s.uid, s.aksi, 'success',
               jsonb_strip_nulls(jsonb_build_object('lama', s.lama, 'baru', s.baru, 'sumber', 'MySIMKARI'))
          FROM semua s
        RETURNING 1
    )
    SELECT s.uid, s.aksi FROM semua s;
END
$fn$;

COMMENT ON FUNCTION authenc.sesuaikan_akun_dari_pegawai() IS
    'Menyamakan akun NIP dengan data pegawai MySIMKARI: pindah satker, nonaktif, aktif kembali. '
    'Berbasis keadaan dan idempoten. Admin permanen tak pernah dinonaktifkan.';
