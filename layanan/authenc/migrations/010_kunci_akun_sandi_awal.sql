-- ============================================================================
-- Migration: akun yang tak mengganti sandi awalnya dikunci otomatis
-- Description: akun yang dibuat dengan sandi awal (admin menambah pengguna, atau pembuatan akun
--   massal) wajib ganti sandi pada login pertama. Sandi awal bersama untuk puluhan ribu akun
--   (NIP tidak rahasia) adalah celah selama belum diganti. Kebijakan pemilik sistem
--   (2026-12-13): beri waktu 7 hari, lalu kunci otomatis.
--
--   * `kebijakan_akun` (satu baris): `batas_hari_sandi_awal` (7) dan `hitung_mulai`. Selama
--     `hitung_mulai` NULL kebijakan TIDAK aktif; mengaktifkannya = mengisi tanggal
--     pengumuman. Hitungan tiap akun dimulai dari yang LEBIH AKHIR antara waktu akun dibuat
--     (atau sandinya terakhir direset) dan `hitung_mulai`, jadi akun yang dibuat sebelum
--     pengumuman tak terkunci sebelum dikabari.
--   * `kunci_akun_sandi_awal()` menonaktifkan (`enabled = false`) akun yang masih wajib ganti
--     sandi dan sudah lewat batas, menandainya di `dinonaktifkan_otomatis_karena`, dan
--     menulis audit. Mengembalikan id akun yang dikunci, supaya pemanggil mencabut tokennya.
--   * Admin permanen TIDAK pernah dikunci (mengunci satu-satunya admin mengunci sistem).
--   * Dibalik oleh admin: aktifkan akun dan reset sandinya lewat konsol IAM.
--
-- Expand/contract: tabel, kolom nullable, dan fungsi baru saja.
-- ============================================================================

SET search_path TO authenc, public;
SET LOCAL lock_timeout = '15s';

CREATE TABLE IF NOT EXISTS authenc.kebijakan_akun (
    id                      SMALLINT PRIMARY KEY CHECK (id = 1),
    batas_hari_sandi_awal   INTEGER NOT NULL DEFAULT 7 CHECK (batas_hari_sandi_awal > 0),
    hitung_mulai            TIMESTAMPTZ
);
INSERT INTO authenc.kebijakan_akun (id) VALUES (1) ON CONFLICT (id) DO NOTHING;

ALTER TABLE authenc.users ADD COLUMN IF NOT EXISTS dinonaktifkan_otomatis_karena TEXT;

CREATE OR REPLACE FUNCTION authenc.kunci_akun_sandi_awal()
RETURNS SETOF UUID
LANGUAGE sql AS $fn$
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
           AND GREATEST(COALESCE(u.password_changed_at, u.created_at), k.hitung_mulai)
               + make_interval(days => k.batas_hari_sandi_awal) <= now()
           AND NOT EXISTS (
               SELECT 1
                 FROM authenc.user_roles ur
                 JOIN authenc.roles r ON r.id = ur.role_id AND r.name = 'admin' AND r.deleted_at IS NULL
                WHERE ur.user_id = u.id AND ur.valid_until IS NULL)
        RETURNING u.id
    ),
    catatan AS (
        INSERT INTO authenc.audit_logs (event_type, user_id, resource_type, resource_id, action, status, details)
        SELECT 'user.auto_disabled', t.id, 'user', t.id, 'disable', 'success',
               jsonb_build_object('alasan', 'sandi awal tidak diganti dalam batas waktu',
                                  'batas_hari', (SELECT batas_hari_sandi_awal FROM k),
                                  'hitung_mulai', (SELECT hitung_mulai FROM k))
          FROM terkunci t
        RETURNING 1
    )
    SELECT id FROM terkunci
$fn$;

COMMENT ON FUNCTION authenc.kunci_akun_sandi_awal() IS
    'Menonaktifkan akun yang masih wajib ganti sandi dan lewat batas kebijakan_akun. '
    'Tak aktif selama kebijakan_akun.hitung_mulai NULL. Admin permanen dikecualikan.';
