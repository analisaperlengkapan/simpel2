-- ============================================================================
-- Migration: nama, jabatan, telepon, dan email akun mengikuti MySIMKARI
-- Description: identitas akun kini hanya berasal dari MySIMKARI: konsol admin tak lagi punya isian
--   nama, email, jabatan, atau satker, dan pengguna tak dapat mengubahnya sendiri. Fungsi 011/012
--   baru menyamakan satker dan status aktif, jadi pegawai yang naik jabatan atau namanya diperbaiki
--   tetap memakai data lama sampai ada yang mengetik ulang, dan sekarang tak ada lagi yang bisa.
--
--   `perbarui_data_akun_dari_pegawai()` menyalin nama, jabatan, telepon, dan email pegawai AKTIF ke
--   akun ber-NIP yang sama, dan mengembalikan jumlah akun yang berubah.
--     * Nilai kosong di MySIMKARI tidak menghapus nilai di akun.
--     * `first_name`/`last_name` (sisa ketikan admin) dikosongkan: `nama` menggantikannya.
--     * Email dipakai hanya bila bentuknya sah, dipegang satu pegawai saja, dan belum dipakai akun
--       lain. `idx_users_email_unique` berlaku untuk semua akun, jadi satu bentrokan akan menggagalkan
--       pembaruan SELURUH akun; yang bentrok dilewati dan emailnya tetap.
--     * Tak ada token yang dicabut: tak satu pun kolom ini menentukan apa yang boleh dilihat akun.
--     * Audit mencatat NAMA kolom yang berubah, bukan nilainya.
--
--   Fungsi TERSENDIRI, bukan tindakan baru di `sesuaikan_akun_dari_pegawai()`: biner lama membaca
--   setiap tindakan yang tak dikenalnya sebagai pindah satker dan mencabut token akunnya, jadi rilis
--   yang masih berjalan berdampingan dengan migrasi ini akan mengeluarkan semua orang.
--
-- Expand/contract: satu fungsi baru, tak ada perubahan skema. Aman diputar ulang.
-- ============================================================================

SET search_path TO authenc, public;

CREATE OR REPLACE FUNCTION authenc.perbarui_data_akun_dari_pegawai()
RETURNS INTEGER
LANGUAGE plpgsql AS $fn$
DECLARE
    jumlah INTEGER;
BEGIN
    IF to_regclass('integrasi.mysimkari_pegawai') IS NULL THEN
        RETURN 0;
    END IF;

    WITH pegawai AS (
        SELECT p.nip,
               NULLIF(left(btrim(p.nama), 255), '')    AS nama,
               NULLIF(left(btrim(p.jabatan), 255), '') AS jabatan,
               NULLIF(left(btrim(p.no_hp), 50), '')    AS telepon,
               COALESCE(NULLIF(btrim(p.email), ''), NULLIF(btrim(p.email_dinas), '')) AS email
          FROM integrasi.mysimkari_pegawai p
         WHERE p.status_pegawai = 'aktif'
    ),
    -- Email yang dipegang lebih dari satu pegawai bukan milik siapa pun.
    email_sah AS (
        SELECT min(nip) AS nip, min(email) AS email
          FROM pegawai
         WHERE email ~ '^[^@[:space:]]+@[^@[:space:].][^@[:space:]]*\.[^@[:space:].]+$'
           AND length(email) <= 255
         GROUP BY lower(email)
        HAVING count(*) = 1
    ),
    -- Pemilik tiap email saat ini, dihitung sekali (bukan subkueri per akun: ada puluhan ribu akun).
    email_terpakai AS (
        SELECT lower(email) AS email, count(*) AS banyak, min(id::text) AS pemilik
          FROM authenc.users
         WHERE deleted_at IS NULL
         GROUP BY lower(email)
    ),
    calon AS (
        SELECT u.id, u.nip,
               COALESCE(p.nama, u.nama)            AS nama,
               COALESCE(p.jabatan, u.jabatan)      AS jabatan,
               COALESCE(p.telepon, u.phone_number) AS telepon,
               CASE WHEN e.email IS NOT NULL
                     AND (t.email IS NULL OR (t.banyak = 1 AND t.pemilik = u.id::text))
                    THEN e.email ELSE u.email END  AS email,
               CASE WHEN p.nama IS NULL THEN u.first_name END AS first_name,
               CASE WHEN p.nama IS NULL THEN u.last_name END  AS last_name
          FROM authenc.users u
          JOIN pegawai p ON p.nip = u.nip
          LEFT JOIN email_sah e ON e.nip = p.nip
          LEFT JOIN email_terpakai t ON t.email = lower(e.email)
         WHERE u.deleted_at IS NULL
    ),
    beda AS (
        SELECT c.*,
               array_remove(ARRAY[
                   CASE WHEN (u.nama, u.first_name, u.last_name)
                             IS DISTINCT FROM (c.nama, c.first_name, c.last_name) THEN 'nama' END,
                   CASE WHEN u.jabatan IS DISTINCT FROM c.jabatan THEN 'jabatan' END,
                   CASE WHEN u.phone_number IS DISTINCT FROM c.telepon THEN 'telepon' END,
                   CASE WHEN u.email IS DISTINCT FROM c.email THEN 'email' END
               ], NULL) AS kolom
          FROM calon c
          JOIN authenc.users u ON u.id = c.id
    ),
    ubah AS (
        UPDATE authenc.users u
           SET nama = b.nama,
               first_name = b.first_name,
               last_name = b.last_name,
               jabatan = b.jabatan,
               phone_number = b.telepon,
               email = b.email,
               updated_at = now()
          FROM beda b
         WHERE u.id = b.id AND cardinality(b.kolom) > 0
           -- Diperiksa ulang pada baris terbaru: admin yang baru saja menghubungkan akun ini ke pegawai
           -- lain tak boleh ditimpa data pegawai sebelumnya.
           AND u.nip = b.nip AND u.deleted_at IS NULL
        RETURNING u.id, b.kolom
    ),
    catatan AS (
        INSERT INTO authenc.audit_logs (event_type, user_id, resource_type, resource_id, action, status, details)
        SELECT 'user.sinkron_mysimkari', NULL, 'user', ubah.id, 'perbarui_data', 'success',
               jsonb_build_object('kolom', to_jsonb(ubah.kolom), 'sumber', 'MySIMKARI')
          FROM ubah
        RETURNING 1
    )
    SELECT count(*) INTO jumlah FROM ubah;
    RETURN jumlah;
END
$fn$;

COMMENT ON FUNCTION authenc.perbarui_data_akun_dari_pegawai() IS
    'Menyalin nama, jabatan, telepon, dan email pegawai aktif MySIMKARI ke akun ber-NIP sama. '
    'Berbasis keadaan dan idempoten; mengembalikan jumlah akun yang berubah. Tak mencabut token.';
