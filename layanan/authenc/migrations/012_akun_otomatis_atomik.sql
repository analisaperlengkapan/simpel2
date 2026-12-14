-- ============================================================================
-- Migration: penguncian dan penyesuaian akun otomatis menjadi atomik dan bisa dipulihkan
-- Description: tinjauan atas 010 dan 011 menemukan lima celah. Kebijakan 7 hari BELUM menyala
--   (`kebijakan_akun.hitung_mulai` NULL), jadi semuanya bisa ditutup sebelum ada akun yang terkena.
--
--   1. Pencabutan token dilakukan SERVER sesudah fungsi selesai. Bila penulisannya gagal, akun sudah
--      `enabled = false`, putaran berikutnya melewatinya, dan tokennya tetap sah sampai kedaluwarsa.
--      Pencabutan kini ditulis di PERNYATAAN YANG SAMA dengan penonaktifannya (`token_revocations`,
--      jenis `user`, delapan hari): keduanya berhasil atau keduanya tidak.
--   2. Admin mengaktifkan akun terkunci lalu mereset sandinya. Di antara dua langkah itu akun masih
--      wajib ganti sandi dan sudah lewat batas, jadi putaran berikutnya mengunci lagi. Kolom
--      `diaktifkan_ulang_pada` diisi trigger tiap akun beralih dari mati ke hidup, dan hitungan batas
--      memakai yang terlambat dari ketiganya (sandi terakhir, `hitung_mulai`, pengaktifan ulang).
--      Pengaktifan ulang adalah keputusan admin, jadi akun itu mendapat lagi satu masa penuh.
--   3. Audit penguncian mencatat akun yang dikunci sebagai PELAKU. Pelakunya sistem: `user_id` NULL,
--      akun yang terkena tetap tercatat di `resource_id`.
--   4. `aktif` dan `pindah` di 011 adalah dua UPDATE atas baris yang sama dalam satu pernyataan; yang
--      berlaku hanya satu. Pegawai yang kembali di satker lain bisa masuk dengan satker lamanya
--      sampai putaran berikutnya. Keduanya kini satu UPDATE.
--   5. Pencabutan token untuk akun yang dinonaktifkan atau berpindah satker kini juga atomik (butir 1).
--   6. Penanda "dimatikan otomatis" menempel walau admin kemudian menyimpan akun itu sebagai nonaktif,
--      sehingga pegawai yang kembali menyalakannya lagi. Trigger menghapus penanda pada setiap
--      penyimpanan `enabled` selain oleh fungsi otomatis.
--
-- Expand/contract: satu kolom nullable, satu trigger, dua fungsi diganti dengan yang kompatibel
-- (bentuk keluaran sama). Diputar ulang tiap deploy: kolom dan trigger dibuat hanya bila belum ada.
-- ============================================================================

SET search_path TO authenc, public;
SET LOCAL lock_timeout = '15s';

ALTER TABLE authenc.users ADD COLUMN IF NOT EXISTS diaktifkan_ulang_pada TIMESTAMPTZ;

CREATE OR REPLACE FUNCTION authenc.catat_pengaktifan_ulang() RETURNS trigger
    LANGUAGE plpgsql AS $fn$
BEGIN
    IF NOT OLD.enabled AND NEW.enabled THEN
        NEW.diaktifkan_ulang_pada := now();
    END IF;
    -- Menyimpan `enabled` lewat konsol IAM adalah KEPUTUSAN ADMIN. Penanda "dimatikan otomatis" lalu tak
    -- berlaku lagi: tanpa ini pegawai yang kembali di MySIMKARI menyalakan kembali akun yang baru saja
    -- diskors admin (penanda tetap menempel walau admin menyimpannya sebagai nonaktif). Fungsi otomatis
    -- menandai dirinya dengan `authenc.otomatis` (hanya dalam transaksinya) supaya penanda yang baru mereka
    -- tulis tak ikut terhapus.
    IF current_setting('authenc.otomatis', true) IS DISTINCT FROM '1' THEN
        NEW.dinonaktifkan_otomatis_karena := NULL;
    END IF;
    RETURN NEW;
END
$fn$;

DO $do$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_trigger
         WHERE tgname = 'trg_users_diaktifkan_ulang' AND tgrelid = 'authenc.users'::regclass
    ) THEN
        CREATE TRIGGER trg_users_diaktifkan_ulang
            BEFORE UPDATE OF enabled ON authenc.users
            FOR EACH ROW EXECUTE FUNCTION authenc.catat_pengaktifan_ulang();
    END IF;
END
$do$;

CREATE OR REPLACE FUNCTION authenc.kunci_akun_sandi_awal()
RETURNS SETOF UUID
LANGUAGE plpgsql AS $fn$
BEGIN
    PERFORM set_config('authenc.otomatis', '1', true);
    RETURN QUERY
    WITH k AS (
        SELECT batas_hari_sandi_awal, hitung_mulai
          FROM authenc.kebijakan_akun
         WHERE id = 1 AND hitung_mulai IS NOT NULL
    ),
    terkunci AS (
        UPDATE authenc.users u
           SET enabled = FALSE,
               dinonaktifkan_otomatis_karena = 'sandi_awal_tidak_diganti',
               updated_at = now()
          FROM k
         WHERE u.deleted_at IS NULL
           AND u.enabled
           AND u.require_password_change
           AND GREATEST(COALESCE(u.password_changed_at, u.created_at), k.hitung_mulai,
                        COALESCE(u.diaktifkan_ulang_pada, '-infinity'::timestamptz))
               + make_interval(days => k.batas_hari_sandi_awal) <= now()
           AND NOT EXISTS (
               SELECT 1
                 FROM authenc.user_roles ur
                 JOIN authenc.roles r ON r.id = ur.role_id AND r.name = 'admin' AND r.deleted_at IS NULL
                WHERE ur.user_id = u.id AND ur.valid_until IS NULL)
        RETURNING u.id
    ),
    cabut AS (
        INSERT INTO authenc.token_revocations (kind, value, revoked_at, expires_at, reason)
        SELECT 'user', t.id::text, now(), now() + interval '8 days', 'sandi awal tidak diganti'
          FROM terkunci t
        ON CONFLICT (kind, value) DO UPDATE
            SET revoked_at = now(), expires_at = EXCLUDED.expires_at, reason = EXCLUDED.reason
        RETURNING 1
    ),
    catatan AS (
        INSERT INTO authenc.audit_logs (event_type, user_id, resource_type, resource_id, action, status, details)
        SELECT 'user.auto_disabled', NULL, 'user', t.id, 'disable', 'success',
               jsonb_build_object('alasan', 'sandi awal tidak diganti dalam batas waktu',
                                  'batas_hari', (SELECT batas_hari_sandi_awal FROM k),
                                  'hitung_mulai', (SELECT hitung_mulai FROM k))
          FROM terkunci t
        RETURNING 1
    )
    SELECT id FROM terkunci;
END
$fn$;

COMMENT ON FUNCTION authenc.kunci_akun_sandi_awal() IS
    'Menonaktifkan akun yang masih wajib ganti sandi dan lewat batas kebijakan_akun, dan mencabut tokennya '
    'di pernyataan yang sama. Tak aktif selama hitung_mulai NULL. Admin permanen dikecualikan. '
    'Akun yang diaktifkan ulang mendapat satu masa penuh lagi.';

CREATE OR REPLACE FUNCTION authenc.sesuaikan_akun_dari_pegawai()
RETURNS TABLE (user_id UUID, tindakan TEXT)
LANGUAGE plpgsql AS $fn$
BEGIN
    IF to_regclass('integrasi.mysimkari_pegawai') IS NULL
       OR to_regclass('integrasi.mysimkari_satker') IS NULL THEN
        RETURN;
    END IF;

    PERFORM set_config('authenc.otomatis', '1', true);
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
    -- Pegawai yang kembali DAN berpindah satker diubah dalam SATU pernyataan: dua UPDATE atas baris yang
    -- sama dalam satu pernyataan tak didukung (hanya satu yang berlaku), dan akun akan menyala dengan
    -- satker lamanya.
    calon AS (
        SELECT u.id AS uid,
               (NOT u.enabled
                AND u.dinonaktifkan_otomatis_karena = 'pegawai_nonaktif_mysimkari'
                AND p.status_pegawai = 'aktif') AS diaktifkan,
               (p.status_pegawai = 'aktif' AND p.kode IS NOT NULL
                AND u.satker_code IS DISTINCT FROM p.kode) AS dipindah,
               u.satker_code AS lama, p.kode AS baru
          FROM authenc.users u
          JOIN pegawai p ON p.nip = u.nip
         WHERE u.deleted_at IS NULL
           AND ((NOT u.enabled
                 AND u.dinonaktifkan_otomatis_karena = 'pegawai_nonaktif_mysimkari'
                 AND p.status_pegawai = 'aktif')
                OR (p.status_pegawai = 'aktif' AND p.kode IS NOT NULL
                    AND u.satker_code IS DISTINCT FROM p.kode))
           -- Baris dikunci SEBELUM kelayakannya dihitung. Tanpa ini kelayakan dihitung dari snapshot
           -- pernyataan, lalu UPDATE menunggu kunci admin yang sedang menskors akun itu, dan setelah
           -- admin commit (penanda dihapus trigger) UPDATE tetap menyalakan akun dengan kelayakan yang
           -- sudah basi. FOR UPDATE membaca ulang baris terbaru dan menilai ulang syaratnya: akun yang
           -- baru diskors admin gugur dari daftar.
           FOR UPDATE OF u
    ),
    ubah AS (
        UPDATE authenc.users u
           SET enabled = CASE WHEN c.diaktifkan THEN TRUE ELSE u.enabled END,
               dinonaktifkan_otomatis_karena =
                   CASE WHEN c.diaktifkan THEN NULL ELSE u.dinonaktifkan_otomatis_karena END,
               satker_code = CASE WHEN c.dipindah THEN c.baru ELSE u.satker_code END,
               updated_at = now()
          FROM calon c
         WHERE u.id = c.uid AND (c.diaktifkan OR c.dipindah)
        RETURNING u.id AS uid, c.diaktifkan, c.dipindah, c.lama, c.baru
    ),
    aktif AS (
        SELECT uid, 'aktifkan'::TEXT AS aksi, NULL::TEXT AS lama, NULL::TEXT AS baru FROM ubah WHERE ubah.diaktifkan
    ),
    pindah AS (
        SELECT uid, 'pindah_satker'::TEXT AS aksi, lama, baru FROM ubah WHERE ubah.dipindah
    ),
    semua AS (
        SELECT * FROM nonaktif UNION ALL SELECT * FROM aktif UNION ALL SELECT * FROM pindah
    ),
    -- Akun yang dinonaktifkan atau berpindah satker kehilangan tokennya di pernyataan yang sama:
    -- `satker_code` ada di dalam token, jadi tanpa ini token lama tetap memegang satker lama.
    cabut AS (
        INSERT INTO authenc.token_revocations (kind, value, revoked_at, expires_at, reason)
        SELECT 'user', s.uid::text, now(), now() + interval '8 days', 'disesuaikan dengan data pegawai MySIMKARI'
          FROM semua s WHERE s.aksi <> 'aktifkan'
        ON CONFLICT (kind, value) DO UPDATE
            SET revoked_at = now(), expires_at = EXCLUDED.expires_at, reason = EXCLUDED.reason
        RETURNING 1
    ),
    catatan AS (
        INSERT INTO authenc.audit_logs (event_type, user_id, resource_type, resource_id, action, status, details)
        SELECT 'user.sinkron_mysimkari', NULL, 'user', s.uid, s.aksi, 'success',
               jsonb_strip_nulls(jsonb_build_object('lama', s.lama, 'baru', s.baru, 'sumber', 'MySIMKARI'))
          FROM semua s
        RETURNING 1
    )
    SELECT s.uid, s.aksi FROM semua s;
END
$fn$;

COMMENT ON FUNCTION authenc.sesuaikan_akun_dari_pegawai() IS
    'Menyamakan akun NIP dengan data pegawai MySIMKARI: pindah satker, nonaktif, aktif kembali. '
    'Berbasis keadaan dan idempoten. Admin permanen tak pernah dinonaktifkan. Pencabutan token atomik.';
