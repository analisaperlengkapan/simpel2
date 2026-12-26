-- ============================================================================
-- E2E multi-satker fixture (#33 / F5-C) — CI-safe RBAC data-scoping validation
-- ============================================================================
-- Loaded into dbsimpelv2 by the `e2e-seed` service (docker-compose.e2e.yml)
-- AFTER integrasi-migrate + authenc-migrate complete. SYNTHETIC, deterministic
-- data only — no real PII. Gives the Playwright suite multiple satkers across
-- two wilayah + per-role users so tiered scoping (AsetScope #565 /
-- SatkerScope #566 / kebutuhan #578) is OBSERVABLE on CI without staging.
--
-- Auth: JWT satker_code comes from authenc.users.satker_code (stored column);
-- role from authenc.user_roles + the active_role attribute. All test users
-- share the seed password "199203142014031001" (reuses the existing seed
-- Argon2id hash — verifies that exact password regardless of username).
--
-- Idempotent: PK/unique rows use ON CONFLICT DO NOTHING; siman_aset (BIGSERIAL,
-- no natural key) is delete-by-marker then re-inserted.
--
-- SCOPE: authenc + integrasi ONLY. This file is applied by EVERY e2e job, and
-- several of them (e2e-portal, e2e-integrasi-authenc)
-- bring up no layanan-perlengkapan — so the `perlengkapan` schema does not
-- exist there. Business-workflow preconditions therefore live in the companion
-- seed-perlengkapan-workflow.sql, applied only by jobs whose stack includes
-- layanan-perlengkapan. Do NOT add perlengkapan.* rows here.
-- ============================================================================

BEGIN;

-- Resolve unqualified names against the service schemas. authenc/integrasi
-- objects live in their own schemas; triggers on authenc.users (e.g. the MFA
-- stats maintainer referencing `mfa_statistics`) resolve unqualified relations
-- via the session search_path, which defaults to `public` under a plain
-- `psql -d dbsimpelv2` — without this the first authenc.users INSERT errors
-- with `relation "mfa_statistics" does not exist`.
SET search_path TO authenc, integrasi, public;

-- ----------------------------------------------------------------------------
-- 1. integrasi: satker master (MySIMKARI). Two wilayah, where wilayah means the
--    Kejaksaan Tinggi above a satker (integrasi migration 005): Kejati DKI
--    Jakarta with 2 Kejari, Kejati Jawa Barat with 1. The Kejagung entry backs
--    validator_pusat / the existing seed user.
--
--    THE HIERARCHY IS LOAD-BEARING, NOT DECORATION. `v_satker_wilayah` climbs
--    `parent_id -> api_id`, so a satker seeded without those columns resolves to
--    NO wilayah and every wilayah-tier assertion silently tests an empty set.
--
--    `wilayah` deliberately carries the SOURCE's value space (`I`/`II`/`III`,
--    the JAM supervision grouping) instead of the province names this fixture
--    used to invent. Real MySIMKARI never returns a province here — measured on
--    the 2026-06-17 staging snapshot, `I` alone spans 15 Kejaksaan Tinggi. The
--    invented values are why the tier looked province-grained to every test
--    while production grouped 238 satkers together. Seeding the real value space
--    also makes this fixture a canary: DKI and Jawa Barat share `II`, so anyone
--    who reverts a scope to `mysimkari_satker.wilayah` makes the DKI validator
--    see Bandung, and the cross-satker assertions go red.
-- ----------------------------------------------------------------------------
-- `lat`/`long`/`provinsi` are TEXT in the owner's table (decimal degrees, as MySIMKARI sends
-- them). The Sebaran map plots a satker only when its pairing has them, so the three Kejari that
-- hold assets below carry real city coordinates.
INSERT INTO integrasi.mysimkari_satker
  (kode_satker, nama_satker, wilayah, tipe_satker, kategori_satker, api_id, parent_id,
   lat, long, provinsi)
VALUES
  ('0100000', 'KEJAKSAAN AGUNG REPUBLIK INDONESIA', 'PUSAT', 'Kejaksaan Agung',  'pusat',
   'api-kejagung', NULL, '-6.2408', '106.7979', 'DKI Jakarta'),
  ('0200000', 'KEJAKSAAN TINGGI DKI JAKARTA',       'II',    'Kejaksaan Tinggi', 'A',
   'api-kejati-dki', 'api-kejagung', '-6.2297', '106.8261', 'DKI Jakarta'),
  ('0300000', 'KEJAKSAAN TINGGI JAWA BARAT',        'II',    'Kejaksaan Tinggi', 'A',
   'api-kejati-jabar', 'api-kejagung', '-6.9034', '107.6186', 'Jawa Barat'),
  ('0200010', 'KEJAKSAAN NEGERI JAKARTA PUSAT',     'II',    'Kejaksaan Negeri', 'daerah',
   'api-kejari-jakpus', 'api-kejati-dki', '-6.1745', '106.8227', 'DKI Jakarta'),
  ('0200020', 'KEJAKSAAN NEGERI JAKARTA SELATAN',   'II',    'Kejaksaan Negeri', 'daerah',
   'api-kejari-jaksel', 'api-kejati-dki', '-6.2615', '106.8106', 'DKI Jakarta'),
  ('0300010', 'KEJAKSAAN NEGERI BANDUNG',           'II',    'Kejaksaan Negeri', 'daerah',
   'api-kejari-bandung', 'api-kejati-jabar', '-6.9147', '107.6098', 'Jawa Barat')
-- DO UPDATE, not DO NOTHING: environments seeded before the hierarchy existed
-- already hold these kode_satker with NULL api_id/parent_id, and DO NOTHING
-- would leave them unresolvable forever.
ON CONFLICT (kode_satker) DO UPDATE SET
  nama_satker     = EXCLUDED.nama_satker,
  wilayah         = EXCLUDED.wilayah,
  tipe_satker     = EXCLUDED.tipe_satker,
  kategori_satker = EXCLUDED.kategori_satker,
  api_id          = EXCLUDED.api_id,
  parent_id       = EXCLUDED.parent_id,
  lat             = EXCLUDED.lat,
  long            = EXCLUDED.long,
  provinsi        = EXCLUDED.provinsi;

-- ----------------------------------------------------------------------------
-- 2. integrasi: canonical satker code map (kode_satker ↔ SIMAN kdsatker_keu).
--    kdsatker_keu = 20-char finance code; v_satker_code_map derives
--    wilayah_kode = substring(kdsatker_keu,6,4): DKI satkers share '9999',
--    Bandung '8888'. That must agree with the Kejati grouping above — SIMAN's
--    regional code and MySIMKARI's hierarchy are a measured bijection, and
--    `wilayah_kode_and_kejati_are_the_same_partition` fails the build if a
--    fixture (or reality) breaks it.
-- ----------------------------------------------------------------------------
INSERT INTO integrasi.satker_code_map (kode_satker, kdsatker_keu, nama_satker, match_method, verified)
VALUES
  ('0200010', '006019999010001KD', 'KEJAKSAAN NEGERI JAKARTA PUSAT',   'manual', TRUE),
  ('0200020', '006019999020001KD', 'KEJAKSAAN NEGERI JAKARTA SELATAN', 'manual', TRUE),
  ('0300010', '006018888010001KD', 'KEJAKSAAN NEGERI BANDUNG',         'manual', TRUE)
-- Kunci unik tabel ini adalah kode keuangan (010 melonggarkan kunci `kode_satker`: satu satker
-- boleh memegang banyak kode), jadi bentrokan dinyatakan di sana.
ON CONFLICT (kdsatker_keu) WHERE kdsatker_keu IS NOT NULL DO NOTHING;

-- ----------------------------------------------------------------------------
-- 2b. integrasi: MySIMKARI pegawai — one per DKI satker + one Bandung. Makes the
--     gRPC GetMysimkariPegawai read path (nip_filter / kode_satker filter, the
--     one perlengkapan's IntegrasiClient exercises) assert against REAL rows
--     instead of an always-empty result.
--
--     SHAPE NOTE (do not "tidy" this back into a VALUES list of codes). This
--     fixture used to write the MySIMKARI *code* into `satker_id`, and a
--     comment here asserted that was the column's meaning. It is not: the
--     ingest stores the satker's `api_id`. Measured on the staging snapshot,
--     21 325 of 21 328 employees join by `api_id` and 3 by code — so a
--     code-shaped fixture is a shape that does not occur upstream, and every
--     test standing on it certified a lookup that found nobody in production.
--     The join below derives the value from the satkers seeded in step 1, so
--     the fixture cannot drift from the column it is standing in for.
-- ----------------------------------------------------------------------------
-- `foto` carries MySIMKARI's file NAME, not a URL. Only the first employee
-- gets one, deliberately: the suite asserts both that a photo reaches the
-- frontend AND that an employee without one is a normal case rather than an
-- error. The name embeds a space and parentheses because the real ones do —
-- that is what forced the percent-encoding in `lib_ui::foto_pegawai_url`.
INSERT INTO integrasi.mysimkari_pegawai
  (nip, nama, satker_id, nama_satker, jabatan, golpang, gol_kd, jk, email, no_hp, status_pegawai, foto)
SELECT v.nip, v.nama, s.api_id, s.nama_satker,
       v.jabatan, v.golpang, v.gol_kd, v.jk, v.email, v.no_hp, 'aktif', v.foto
  FROM (VALUES
    ('200000000000000001', 'E2E Operator Jakpus', '0200010', 'Operator Satker', 'Penata Muda', 'III/a', 'L', '200000000000000001@kejaksaan.go.id', '081200000001', 'E2E Operator Jakpus (1).jpg'),
    ('200000000000000002', 'E2E Operator Jaksel', '0200020', 'Operator Satker', 'Penata Muda', 'III/a', 'P', '200000000000000002@kejaksaan.go.id', '081200000002', NULL),
    ('200000000000000009', 'E2E Pegawai Bandung', '0300010', 'Operator Satker', 'Penata',      'III/c', 'L', '200000000000000009@kejaksaan.go.id', '081200000009', NULL),
    ('200000000000000010', 'E2E Pegawai Akun Lama', '0300010', 'Arsiparis', 'Penata', 'III/c', 'L', '200000000000000010@kejaksaan.go.id', '081200000010', NULL),
    -- Employees without an account, one per spec that needs an account of its own: an
    -- account can only be created for somebody MySIMKARI has. ...0014 has no address and
    -- no telephone, which is common in the real roster.
    ('200000000000000012', 'E2E Pegawai Reset',   '0300010', 'Arsiparis', 'Penata', 'III/c', 'P', '200000000000000012@kejaksaan.go.id', '081200000012', NULL),
    ('200000000000000013', 'E2E Pegawai Pindahan', '0200020', 'Arsiparis', 'Penata', 'III/c', 'P', '200000000000000013@kejaksaan.go.id', '081200000013', NULL),
    ('200000000000000014', 'E2E Pegawai Tanpa Email', '0300010', 'Arsiparis', 'Penata', 'III/c', 'L', NULL, NULL, NULL)
  ) AS v(nip, nama, kode_satker, jabatan, golpang, gol_kd, jk, email, no_hp, foto)
  JOIN integrasi.mysimkari_satker s ON s.kode_satker = v.kode_satker
-- DO UPDATE, not DO NOTHING: an environment seeded before this fix already
-- holds these NIPs with a code in `satker_id`, and DO NOTHING would leave the
-- roster empty there forever.
ON CONFLICT (nip) DO UPDATE SET
  nama        = EXCLUDED.nama,
  satker_id   = EXCLUDED.satker_id,
  nama_satker = EXCLUDED.nama_satker,
  -- `status_pegawai` belongs in the UPDATE list too: authenc now follows the roster and disables the
  -- account of an employee who is not `aktif` (migration 011/012). A database that already held these
  -- NIPs as `nonaktif` kept that status here, the account was disabled right after the deploy, and the
  -- whole e2e suite failed at its per-role login (staging, v0.1.6-rc1).
  status_pegawai = EXCLUDED.status_pegawai,
  -- `foto` belongs in the UPDATE list for the same reason the others do: a
  -- database seeded before the column was populated already holds these NIPs,
  -- and leaving it out means the photo never arrives there.
  foto        = EXCLUDED.foto;

-- An active employee whose satker_id has no `mysimkari_satker` row. The gRPC
-- roster query uses a LEFT JOIN, so this row arrives with an empty
-- `kode_satker`; the portal must not turn it into an account without a work
-- unit.
INSERT INTO integrasi.mysimkari_pegawai
  (nip, nama, satker_id, nama_satker, jabatan, golpang, gol_kd, jk, email, no_hp, status_pegawai, foto)
VALUES
  ('200000000000000011', 'E2E Pegawai Tanpa Satker',
   '00000000-0000-0000-0000-0000000000ff', 'KEJAKSAAN TANPA PETA',
   'Analis', 'Penata', 'III/c', 'L', '200000000000000011@kejaksaan.go.id', '081200000011', 'aktif', NULL),
  -- An employee who has left: no account may be made for them.
  ('200000000000000015', 'E2E Pegawai Nonaktif',
   'api-kejari-bandung', 'KEJAKSAAN NEGERI BANDUNG',
   'Analis', 'Penata', 'III/c', 'L', '200000000000000015@kejaksaan.go.id', '081200000015', 'nonaktif', NULL)
ON CONFLICT (nip) DO UPDATE SET
  nama           = EXCLUDED.nama,
  satker_id      = EXCLUDED.satker_id,
  nama_satker    = EXCLUDED.nama_satker,
  jabatan        = EXCLUDED.jabatan,
  status_pegawai = EXCLUDED.status_pegawai,
  email          = EXCLUDED.email,
  no_hp          = EXCLUDED.no_hp,
  foto           = EXCLUDED.foto;

-- ----------------------------------------------------------------------------
-- 3. integrasi: SIMAN assets — 2 for satker A, 2 for B (both DKI), 1 for C
--    (Bandung). Total 5. Expected scoped counts:
--      operator_a (0200010)        -> 2   (own satker)
--      operator_b (0200020)        -> 2   (own satker)
--      validator_wilayah (DKI)     -> 4   (both DKI satkers)
--      validator_pusat / admin     -> 5   (all)
-- ----------------------------------------------------------------------------
DELETE FROM integrasi.siman_aset
 WHERE kdsatker_keu IN ('006019999010001KD', '006019999020001KD', '006018888010001KD');

-- SHAPE NOTE (do not "tidy" this back). The ingest builds its INSERT column
-- list from the SIMAN payload's own JSON keys (layanan/integrasi/src/db.rs), so
-- a schema column stays empty forever unless SIMAN sends a field of that exact
-- name. SIMAN sends `no_aset`, `kd_brg`, `ur_sskel`, `ur_kondisi`; it sends
-- neither `nup` nor `kategori_aset`. Measured on the staging snapshot: `nup`
-- and `kategori_aset` are populated in 5 of 624 533 rows — and those five were
-- THIS SEED's own rows.
--
-- That is precisely how two production defects survived a green suite: the
-- dashboard read `kategori_aset` (NULL in real data → panic under
-- panic="abort", killing the backend) and the list/lookup read `nup` (empty in
-- real data → a "-" column and a 404 for every real asset). The seed populated
-- both columns, so the tests certified queries that could never work.
--
-- So this fixture now carries PRODUCTION'S SHAPE: `nup` and `kategori_aset` are
-- left NULL, the E2E markers live in `no_aset` (where a real NUP lives), and
-- `jenis_aset` uses the real SIMAN taxonomy rather than invented labels.
-- Keeping the marker STRINGS unchanged means specs that assert on "E2E-A-1"
-- keep working — they now just read it from the column production fills.
--
-- FORMATS are copied from the staging snapshot, not invented, because format is
-- part of shape: `kd_brg` is TEN DIGITS WITH NO DOTS (3050201002 — 624 528 of
-- 624 533 rows; the only five 14-char dotted values were this seed's) and
-- `ur_kondisi` is Title Case ("Baik" 548 038, "Rusak Berat" 64 522, "Rusak
-- Ringan" 11 936 — the four uppercase "BAIK" rows were, again, this seed's).
-- That mattered: penghapusan-bmn refuses a create whose kode_barang disagrees
-- with SIMAN's, so a fixture in the wrong format either fails a correct check or
-- (as here) hides one behind values no real asset carries.
--
-- The (kd_brg, ur_sskel) PAIRS are copied too, and that took a second pass. The
-- formats above were real while the pairings were invented, which is a worse
-- failure than either alone: every code below existed, so nothing looked wrong,
-- but each carried a name belonging to a different item entirely.
--
--   3050104001 is "Lemari Besi/Metal" (7 428 rows) — the fixture filed a Toyota
--                Avanza under it
--   3050201002 is "Meja Kerja Kayu" (43 791 rows)  — the fixture filed a Honda
--                Vario under it
--   3100102003 is "Note Book" (2 141 rows)         — labelled "Personal
--                Computer Unit" here
--   2010101001 is "Tanah Bangunan Rumah Negara Golongan I" (166 rows)
--   3100105010 carries no real asset at all
--
-- In real SIMAN data the codification is a clean FUNCTION: one code, one name.
-- These five rows were the only counter-examples in 624 533, so they made it
-- look many-to-many — precisely the property a codification picker has to rely
-- on. The codes below are the real ones for the items the seed means, and the
-- names are the ones SIMAN gives them.
INSERT INTO integrasi.siman_aset
  (jenis_aset, kategori_aset, no_aset, ur_sskel, nama, kd_brg, merk, tipe, ur_kondisi, alamat, nama_satker, kdsatker_keu, nup, rph_aset, tgl_perlh)
VALUES
  ('Alat Angkutan Bermotor',      NULL, 'E2E-A-1', 'Station Wagon',                    'Toyota Avanza', '3020101003', 'Toyota', 'Avanza 1.3', 'Baik', 'Jl. Sunda Kelapa No.1', 'KEJAKSAAN NEGERI JAKARTA PUSAT', '006019999010001KD', NULL, '250000000', '2020-01-15'),
  ('Peralatan Mesin Khusus TIK',  NULL, 'E2E-A-2', 'Note Book',                        'Laptop Dell',   '3100102003', 'Dell',   'Latitude',   'Baik', 'Jl. Sunda Kelapa No.1', 'KEJAKSAAN NEGERI JAKARTA PUSAT', '006019999010001KD', NULL, '15000000',  '2021-03-10'),
  ('Alat Angkutan Bermotor',      NULL, 'E2E-B-1', 'Sepeda Motor',                     'Honda Vario',   '3020104001', 'Honda',  'Vario 125',  'Baik', 'Jl. Ampera Raya No.2',  'KEJAKSAAN NEGERI JAKARTA SELATAN', '006019999020001KD', NULL, '22000000',  '2019-07-01'),
  ('Tanah',                       NULL, 'E2E-B-2', 'Tanah Bangunan Kantor Pemerintah', 'Tanah Kantor',  '2010104001', NULL,     NULL,         'Baik', 'Jl. Ampera Raya No.2',  'KEJAKSAAN NEGERI JAKARTA SELATAN', '006019999020001KD', NULL, '5000000000','2010-01-01'),
  ('Peralatan Mesin Khusus TIK',  NULL, 'E2E-C-1', 'Printer (Peralatan Personal Komputer)', 'Printer Epson', '3100203003', 'Epson', 'L3210', 'Rusak Ringan', 'Jl. Asia Afrika No.3', 'KEJAKSAAN NEGERI BANDUNG', '006018888010001KD', NULL, '4000000', '2022-11-20');

-- The codification snapshot is only as fresh as its last refresh (integrasi
-- migration 006). `integrasi-migrate` refreshes it at deploy, when siman_aset
-- is still empty — so without this line the kebutuhan picker would offer
-- nothing and every one of its assertions would fail on an empty list rather
-- than on anything real. Production does the same thing after a sync, via the
-- `integrasi-snapshot-refresh` CronJob.
REFRESH MATERIALIZED VIEW integrasi.mv_kodefikasi_barang;

-- ----------------------------------------------------------------------------
-- 4. authenc: per-role test users (single role each so the JWT role is
--    unambiguous). Password = "199203142014031001" (reused Argon2id hash).
--    satker_code drives SatkerScope/AsetScope; validator_pusat = cross-satker.
-- ----------------------------------------------------------------------------
INSERT INTO authenc.users
  (id, username, email, password_hash, email_verified, enabled, realm_id, federated, created_at, updated_at, login_count, mfa_enabled, satker_code, require_mfa_setup, require_password_change, password_history_count, nip, nama, jabatan, phone_verified, webauthn_enabled, account_locked, failed_login_attempts)
VALUES
  ('11111111-1111-4111-8111-111111111111', '200000000000000001', '200000000000000001@kejaksaan.go.id', '$argon2id$v=19$m=65536,t=3,p=4$TG0TRGGPnVrMiDnG2RfqeQ$wwhai83/MyAlKcB8W4XLHj5iSa5ATcB/DJ/a6/5zg6M', true, true, '00000000-0000-0000-0000-000000000000', false, now(), now(), 0, false, '0200010', false, false, 0, '200000000000000001', 'E2E Operator Jakpus', 'Operator Satker', false, false, false, 0),
  ('22222222-2222-4222-8222-222222222222', '200000000000000002', '200000000000000002@kejaksaan.go.id', '$argon2id$v=19$m=65536,t=3,p=4$TG0TRGGPnVrMiDnG2RfqeQ$wwhai83/MyAlKcB8W4XLHj5iSa5ATcB/DJ/a6/5zg6M', true, true, '00000000-0000-0000-0000-000000000000', false, now(), now(), 0, false, '0200020', false, false, 0, '200000000000000002', 'E2E Operator Jaksel', 'Operator Satker', false, false, false, 0),
  ('33333333-3333-4333-8333-333333333333', '200000000000000003', '200000000000000003@kejaksaan.go.id', '$argon2id$v=19$m=65536,t=3,p=4$TG0TRGGPnVrMiDnG2RfqeQ$wwhai83/MyAlKcB8W4XLHj5iSa5ATcB/DJ/a6/5zg6M', true, true, '00000000-0000-0000-0000-000000000000', false, now(), now(), 0, false, '0200010', false, false, 0, '200000000000000003', 'E2E Validator Wilayah DKI', 'Validator Wilayah', false, false, false, 0),
  ('44444444-4444-4444-8444-444444444444', '200000000000000004', '200000000000000004@kejaksaan.go.id', '$argon2id$v=19$m=65536,t=3,p=4$TG0TRGGPnVrMiDnG2RfqeQ$wwhai83/MyAlKcB8W4XLHj5iSa5ATcB/DJ/a6/5zg6M', true, true, '00000000-0000-0000-0000-000000000000', false, now(), now(), 0, false, '0100000', false, false, 0, '200000000000000004', 'E2E Validator Pusat', 'Validator Pusat', false, false, false, 0),
  -- Login-able ADMIN (the baseline `admin` user carries a placeholder hash and
  -- require_password_change; portal admin/IAM e2e needs a real admin login).
  ('55555555-5555-4555-8555-555555555555', '200000000000000005', '200000000000000005@kejaksaan.go.id', '$argon2id$v=19$m=65536,t=3,p=4$TG0TRGGPnVrMiDnG2RfqeQ$wwhai83/MyAlKcB8W4XLHj5iSa5ATcB/DJ/a6/5zg6M', true, true, '00000000-0000-0000-0000-000000000000', false, now(), now(), 0, false, '0100000', false, false, 0, '200000000000000005', 'E2E Admin Pusat', 'Administrator', false, false, false, 0),
  -- Satker-internal approval chain (#96). Both sit in 0200010 alongside
  -- operator_a, because the Pemakaian chain is satker-internal by design: the
  -- validator and the approver are the operator's own satker colleagues.
  ('66666666-6666-4666-8666-666666666666', '200000000000000006', '200000000000000006@kejaksaan.go.id', '$argon2id$v=19$m=65536,t=3,p=4$TG0TRGGPnVrMiDnG2RfqeQ$wwhai83/MyAlKcB8W4XLHj5iSa5ATcB/DJ/a6/5zg6M', true, true, '00000000-0000-0000-0000-000000000000', false, now(), now(), 0, false, '0200010', false, false, 0, '200000000000000006', 'E2E Validator Satker Jakpus', 'Validator Satker', false, false, false, 0),
  ('77777777-7777-4777-8777-777777777777', '200000000000000007', '200000000000000007@kejaksaan.go.id', '$argon2id$v=19$m=65536,t=3,p=4$TG0TRGGPnVrMiDnG2RfqeQ$wwhai83/MyAlKcB8W4XLHj5iSa5ATcB/DJ/a6/5zg6M', true, true, '00000000-0000-0000-0000-000000000000', false, now(), now(), 0, false, '0200010', false, false, 0, '200000000000000007', 'E2E Approver Satker Jakpus', 'Pengguna Barang Satker', false, false, false, 0)
ON CONFLICT (id) DO NOTHING;

-- The seed administrator (199203142014031001) is created by migration 002 with require_password_change = true,
-- so nobody keeps the public seed password. The e2e stack logs in as it (`SEED_USER`), and Perlengkapan now
-- refuses a session that must still change its password (403 password_change_required, like authenc), so the
-- fixture clears the flag for this one account. Fixtures are loaded on CI and staging, never on production.
UPDATE authenc.users SET require_password_change = false
WHERE username = '199203142014031001' AND require_password_change;

-- E2E-only role for the business features the workflow specs exercise.
--
-- The application defaults give operator/validator/approver roles only Pakaian
-- Dinas until an administrator grants more. These workflow specs still need the
-- Bank Aset, Kebutuhan and Pengelolaan screens, so grant the extra surfaces to a
-- role only the fixture users hold. Widening operator_satker et al. here would
-- also widen every real account with those roles when this file runs on staging.
INSERT INTO authenc.roles
  (id, name, description, realm_id, composite, client_role, created_at, updated_at, deleted_at)
SELECT
  'eeeeeeee-0000-4000-8000-000000000001', 'e2e_business_all',
  'E2E fixture role: business feature grants for workflow tests, no capabilities',
  '00000000-0000-0000-0000-000000000000', false, true, now(), now(), NULL
WHERE NOT EXISTS (
  SELECT 1 FROM authenc.roles
  WHERE name = 'e2e_business_all'
    AND realm_id = '00000000-0000-0000-0000-000000000000'
);

-- role assignments (single application role per user, plus the E2E feature role)
INSERT INTO authenc.user_roles (id, user_id, role_id, created_at)
VALUES
  ('1111aaaa-0000-4000-8000-000000000001', '11111111-1111-4111-8111-111111111111', 'f646c0e4-5cb4-4008-8e3b-118af6c22ede', now()), -- operator_satker
  ('2222aaaa-0000-4000-8000-000000000002', '22222222-2222-4222-8222-222222222222', 'f646c0e4-5cb4-4008-8e3b-118af6c22ede', now()), -- operator_satker
  ('3333aaaa-0000-4000-8000-000000000003', '33333333-3333-4333-8333-333333333333', '54b5d1ae-8aaa-4e31-b4b2-a77a49cfd06b', now()), -- validator_wilayah
  ('4444aaaa-0000-4000-8000-000000000004', '44444444-4444-4444-8444-444444444444', '9377d14c-22b6-4674-b080-a6ba43969eb1', now()), -- validator_pusat
  ('5555aaaa-0000-4000-8000-000000000005', '55555555-5555-4555-8555-555555555555', '00000000-0000-0000-0000-000000000002', now()), -- admin
  -- Role ids come from authenc migration 004, which seeds these two roles; they
  -- did not exist before, which is why nobody could hold them (#96).
  ('6666aaaa-0000-4000-8000-000000000006', '66666666-6666-4666-8666-666666666666', '7c2f1a90-6d3e-4b52-9a41-2f8e5c7b1d04', now()), -- validator_satker
  ('7777aaaa-0000-4000-8000-000000000007', '77777777-7777-4777-8777-777777777777', '9e4b3c17-8a05-4d66-b3f2-6c1a9d0e5f38', now())  -- approver_satker
ON CONFLICT (id) DO NOTHING;

INSERT INTO authenc.user_roles (id, user_id, role_id, created_at)
SELECT v.id, v.user_id, r.id, now()
FROM (VALUES
  ('eeeeaaaa-0000-4000-8000-000000000001'::uuid, '11111111-1111-4111-8111-111111111111'::uuid),
  ('eeeeaaaa-0000-4000-8000-000000000002'::uuid, '22222222-2222-4222-8222-222222222222'::uuid),
  ('eeeeaaaa-0000-4000-8000-000000000003'::uuid, '33333333-3333-4333-8333-333333333333'::uuid),
  ('eeeeaaaa-0000-4000-8000-000000000006'::uuid, '66666666-6666-4666-8666-666666666666'::uuid),
  ('eeeeaaaa-0000-4000-8000-000000000007'::uuid, '77777777-7777-4777-8777-777777777777'::uuid)
) AS v(id, user_id)
CROSS JOIN authenc.roles r
WHERE r.name = 'e2e_business_all'
  AND r.realm_id = '00000000-0000-0000-0000-000000000000'
ON CONFLICT DO NOTHING;

-- active_role + satker_code attributes (mirror the base seed user shape)
INSERT INTO authenc.user_attributes (id, user_id, name, value, created_at)
VALUES
  ('1111bbbb-0000-4000-8000-000000000001', '11111111-1111-4111-8111-111111111111', 'active_role', 'operator_satker',  now()),
  ('1111bbbb-0000-4000-8000-000000000011', '11111111-1111-4111-8111-111111111111', 'satker_code', '0200010',          now()),
  ('2222bbbb-0000-4000-8000-000000000002', '22222222-2222-4222-8222-222222222222', 'active_role', 'operator_satker',  now()),
  ('2222bbbb-0000-4000-8000-000000000022', '22222222-2222-4222-8222-222222222222', 'satker_code', '0200020',          now()),
  ('3333bbbb-0000-4000-8000-000000000003', '33333333-3333-4333-8333-333333333333', 'active_role', 'validator_wilayah', now()),
  ('3333bbbb-0000-4000-8000-000000000033', '33333333-3333-4333-8333-333333333333', 'satker_code', '0200010',          now()),
  ('4444bbbb-0000-4000-8000-000000000004', '44444444-4444-4444-8444-444444444444', 'active_role', 'validator_pusat',  now()),
  ('4444bbbb-0000-4000-8000-000000000044', '44444444-4444-4444-8444-444444444444', 'satker_code', '0100000',          now()),
  ('5555bbbb-0000-4000-8000-000000000005', '55555555-5555-4555-8555-555555555555', 'active_role', 'admin',            now()),
  ('5555bbbb-0000-4000-8000-000000000055', '55555555-5555-4555-8555-555555555555', 'satker_code', '0100000',          now()),
  ('6666bbbb-0000-4000-8000-000000000006', '66666666-6666-4666-8666-666666666666', 'active_role', 'validator_satker', now()),
  ('6666bbbb-0000-4000-8000-000000000066', '66666666-6666-4666-8666-666666666666', 'satker_code', '0200010',          now()),
  ('7777bbbb-0000-4000-8000-000000000007', '77777777-7777-4777-8777-777777777777', 'active_role', 'approver_satker',  now()),
  ('7777bbbb-0000-4000-8000-000000000077', '77777777-7777-4777-8777-777777777777', 'satker_code', '0200010',          now())
ON CONFLICT (id) DO NOTHING;

COMMIT;
