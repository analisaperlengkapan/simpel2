/**
 * Kebutuhan BMN — FULL business workflow e2e (F-E2E E-1, flagship template).
 *
 * This is the first spec that DRIVES a real multi-role approval workflow through
 * the UI and asserts the resulting state in BOTH the browser and the backend —
 * the pattern every later domain (pakaian-dinas, pemakaian, penghapusan, …)
 * reuses. It replaces the old "reachability only" coverage (nav-access) for this
 * feature: buttons are clicked, a form is filled, and status transitions are
 * verified against the API, not screenshots.
 *
 * The kebutuhan flow is a PUSAT-authored campaign (periode) → per-satker
 * response. The wired UI is `KebutuhanBmnSatkerDetail`
 * (`/kebutuhan-bmn/satker/:id`), which gates actions by the row's `status_kode`:
 *   operator submits at 2000/2001 → validator_wilayah forwards at 2002 →
 *   validator_pusat decides at 2005 (→ 2006 approved / 2007 rejected).
 * (Note: `pages/kebutuhan_bmn/{submission_form,review_page}.rs` are DEAD/unwired
 * — the live workflow lives in `components/kebutuhan_bmn_satker.rs`.)
 *
 * The `seed-multisatker.sql` fixture seeds ONE open campaign + per-satker rows at
 * DISTINCT statuses (known UUIDs) so each role's transition is exercised
 * independently and deterministically — no brittle single long chain:
 *   S1 0200010 @2001 → operator_a: Tambah Barang + Submit ke Wilayah  (→2002)
 *   S2 0200020 @2002 → validator_wilayah (DKI): Teruskan ke Pusat     (off 2002)
 *   S3 0300010 @2005 → validator_pusat: Setujui                        (→2006)
 * Real per-role JWTs come from `auth.setup.ts` storageState.
 */
import { readFileSync } from 'node:fs';
import { test, expect, type APIRequestContext } from '@playwright/test';
import {
  apiLogin,
  credsFor,
  storageStatePath,
  TEST_USERS,
  PERLENGKAPAN_API_URL,
} from './helpers/real-auth';
import { clickAction } from './helpers/workflow';

const BASE = '/perlengkapan/simpel';
const CAMPAIGN_ID = 'c1000000-0000-4c00-8c00-000000000001';
const S1_OPERATOR = 'c1000000-0000-4c00-8c00-0000000a0001'; // 0200010 @2001
const S2_WILAYAH = 'c1000000-0000-4c00-8c00-0000000a0002'; //  0200020 @2002
const S3_PUSAT = 'c1000000-0000-4c00-8c00-0000000a0003'; //    0300010 @2005

const userFor = (key: string) => {
  const u = TEST_USERS.find((t) => t.key === key);
  if (!u) throw new Error(`unknown test user ${key}`);
  return u;
};

/**
 * Backend source-of-truth: read a satker row's status_kode from the API. Uses
 * the validator_pusat token (cross-satker, sees every row) and the well-typed
 * list endpoint GET /pengajuan/{id}/satker → PengajuanKebutuhanBmnSatker[].
 */
async function beStatusKode(request: APIRequestContext, satkerRowId: string): Promise<number> {
  const { accessToken } = await apiLogin(request, credsFor(userFor('validator_pusat')));
  const resp = await request.get(
    `${PERLENGKAPAN_API_URL}/api/v1/perlengkapan/kebutuhan-bmn/pengajuan/${CAMPAIGN_ID}/satker?page=1&per_page=100`,
    { headers: { Authorization: `Bearer ${accessToken}` } },
  );
  expect(resp.ok(), `GET pengajuan/${CAMPAIGN_ID}/satker (${resp.status()})`).toBeTruthy();
  const body = await resp.json();
  const rows: Array<{ id: string; status_kode: number }> = body.data ?? [];
  const row = rows.find((r) => r.id === satkerRowId);
  expect(row, `satker row ${satkerRowId} present in campaign`).toBeTruthy();
  return row!.status_kode;
}

/** The authenticated app shell mounts a sticky <header> containing the SIMPEL logo link. */
const shell = (page: import('@playwright/test').Page) =>
  page.locator('header').getByTestId('logo-simpel');

async function openSatker(page: import('@playwright/test').Page, satkerId: string) {
  await page.goto(`${BASE}/kebutuhan-bmn/satker/${satkerId}`, { waitUntil: 'domcontentloaded' });
  await expect(shell(page), 'app shell mounts').toBeVisible({ timeout: 20000 });
}

// ── Operator: add a barang + submit the satker to Validator Wilayah ──────────
test.describe('Kebutuhan BMN — operator submit to wilayah', () => {
  test.use({ storageState: storageStatePath('operator_a') });

  test('operator_a adds a barang and submits S1 (2001 → 2002)', async ({ page, request }) => {
    // precondition: backend says S1 is at 2001 (Input Barang)
    expect(await beStatusKode(request, S1_OPERATOR)).toBe(2001);

    await openSatker(page, S1_OPERATOR);
    // the pre-seeded barang is visible in the Barang tab table
    await expect(page.getByText('E2E Barang Seed A').first()).toBeVisible({ timeout: 20000 });

    // add a second barang through the real modal form.
    //
    // Nama and kode barang are no longer typed — both already exist in the
    // SIMAN codification, and typing them is what produced wrong codes and two
    // spellings of one item that stop aggregating together. The form now picks
    // an entry, so the assertion is on the STANDARD name that belongs to the
    // code, not on a string this test invented.
    await page.getByRole('button', { name: 'Tambah barang' }).click();
    const form = page.locator('form:has(button:has-text("Simpan"))');
    await expect(form).toBeVisible();

    await form.getByLabel('Cari barang').fill('Station Wagon');
    const hasil = form.getByTestId('kodefikasi-hasil');
    await expect(hasil, 'codification picker returned nothing').toBeVisible({ timeout: 20000 });
    const baris = hasil.locator('li');
    await expect(baris, 'one entry per code, not one per asset').toHaveCount(1);
    await baris.first().getByRole('button').click();

    // Picked, so the code comes with it rather than being typed beside it.
    const terpilih = form.getByTestId('kodefikasi-terpilih');
    await expect(terpilih).toBeVisible();
    await expect(terpilih, 'the code travels with the name').toContainText('3020101003');

    await form.getByRole('spinbutton').first().fill('4'); // Jumlah
    await form.getByTestId('barang-simpan').click();
    await expect(page.getByText('Station Wagon').first()).toBeVisible({ timeout: 15000 });

    // The manual escape hatch, checked here rather than in its own test
    // because the modal is only reachable while the satker sits at 2001 —
    // a separate test would depend on this one not having submitted yet.
    //
    // It has to exist: the codification is derived from assets already on the
    // register, so a barang no satker owns yet is genuinely absent, and a needs
    // request naming one is legitimate. It also has to be an ESCAPE hatch —
    // reachable only after a search actually came back empty, never offered
    // alongside the picker as an equal path.
    await page.getByRole('button', { name: 'Tambah barang' }).click();
    await expect(form).toBeVisible();
    await expect(
      form.getByTestId('kodefikasi-manual'),
      'the manual fields must not be reachable before a search fails',
    ).toHaveCount(0);
    await expect(
      form.getByTestId('barang-simpan'),
      'nothing picked, nothing to save',
    ).toBeDisabled();

    await form.getByLabel('Cari barang').fill('Barang Yang Belum Ada Di Register');
    await expect(form.getByTestId('kodefikasi-kosong')).toBeVisible({ timeout: 20000 });
    await form.getByRole('button', { name: 'Isi manual' }).click();
    await expect(form.getByTestId('kodefikasi-manual')).toBeVisible();
    await expect(
      form.getByTestId('barang-simpan'),
      'the manual name carries over from the search box',
    ).toBeEnabled();
    // Scoped to the form: 'Batal' is a common label and the page behind the
    // modal has its own.
    await form.getByRole('button', { name: 'Batal' }).click();
    await expect(form).toHaveCount(0);

    // submit to wilayah
    await clickAction(
      page,
      page.getByRole('button', { name: /Ajukan ke wilayah/i }),
      'submit-wilayah',
    );

    // UI reflects the transition: the operator submit action is gone after reload
    await page.reload({ waitUntil: 'domcontentloaded' });
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await expect(page.getByRole('button', { name: /Ajukan ke wilayah/i })).toHaveCount(0);

    // backend source-of-truth: S1 moved 2001 → 2002
    await expect
      .poll(() => beStatusKode(request, S1_OPERATOR), { timeout: 15000 })
      .toBe(2002);
  });
});

// ── Validator Wilayah: forward the submitted satker to Pusat ─────────────────
test.describe('Kebutuhan BMN — validator wilayah forwards to pusat', () => {
  test.use({ storageState: storageStatePath('validator_wilayah') });

  test('validator_wilayah forwards S2 off 2002', async ({ page, request }) => {
    expect(await beStatusKode(request, S2_WILAYAH)).toBe(2002);

    await openSatker(page, S2_WILAYAH);
    await clickAction(
      page,
      page.getByRole('button', { name: /Teruskan ke pusat/i }),
      'validator-wilayah',
    );

    await page.reload({ waitUntil: 'domcontentloaded' });
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    // the wilayah forward action is no longer offered
    await expect(page.getByRole('button', { name: /Teruskan ke pusat/i })).toHaveCount(0);

    // backend: S2 advanced past "submitted to wilayah" (2002)
    await expect.poll(() => beStatusKode(request, S2_WILAYAH), { timeout: 15000 }).not.toBe(2002);
  });
});

// ── Validator Pusat: approve the satker ─────────────────────────────────────
test.describe('Kebutuhan BMN — validator pusat approves', () => {
  test.use({ storageState: storageStatePath('validator_pusat') });

  test('validator_pusat approves S3 (2005 → 2006)', async ({ page, request }) => {
    expect(await beStatusKode(request, S3_PUSAT)).toBe(2005);

    await openSatker(page, S3_PUSAT);
    await clickAction(
      page,
      page.getByRole('button', { name: 'Setujui' }),
      'keputusan-pusat',
    );

    await page.reload({ waitUntil: 'domcontentloaded' });
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    // approval action gone once decided
    await expect(page.getByRole('button', { name: 'Setujui' })).toHaveCount(0);

    // backend: S3 approved (2006)
    await expect.poll(() => beStatusKode(request, S3_PUSAT), { timeout: 15000 }).toBe(2006);
  });
});

// ── RBAC: workflow actions are role-gated ────────────────────────────────────
// Each transition endpoint enforces the caller's ROLE (require_role):
// submit-wilayah = operator_satker only; keputusan-pusat = validator_pusat only.
// A wrong-role caller must be rejected (no unauthorized mutation).
const KB_API = `${PERLENGKAPAN_API_URL}/api/v1/perlengkapan/kebutuhan-bmn`;

test.describe('Kebutuhan BMN — role-gated workflow actions', () => {
  test('a wrong-role caller cannot drive a workflow transition', async ({ request }) => {
    // validator_pusat may NOT perform the operator-only "submit to wilayah"
    const pusat = await apiLogin(request, credsFor(userFor('validator_pusat')));
    const r1 = await request.post(`${KB_API}/satker/${S1_OPERATOR}/submit-wilayah`, {
      headers: { Authorization: `Bearer ${pusat.accessToken}` },
      data: { catatan_satker: 'e2e role-gate probe' },
    });
    expect(r1.status(), 'validator_pusat blocked from operator submit').toBeGreaterThanOrEqual(400);

    // operator_a may NOT perform the validator_pusat-only decision
    const op = await apiLogin(request, credsFor(userFor('operator_a')));
    const r2 = await request.post(`${KB_API}/satker/${S3_PUSAT}/keputusan-pusat`, {
      headers: { Authorization: `Bearer ${op.accessToken}` },
      data: { is_approved: true, alasan_keputusan: 'e2e role-gate probe' },
    });
    expect(r2.status(), 'operator blocked from pusat decision').toBeGreaterThanOrEqual(400);
  });
});

// ── RBAC: object-level satker scoping on the single-record READ (#93) ────────
// The role gating above answers "may this ROLE act?". It does NOT answer "may
// this caller touch THIS row?" — the gap #93 was filed for: `get_satker_detail`
// took `_claims` (unused) and returned 200 to any authenticated user. Because
// the seeded campaign is nationwide (`scope_satker = 'semua'`), every satker has
// a row in it, so operator_a could read operator_b's submission by id alone.
//
// The seed gives all four SatkerScope tiers against one endpoint:
//   S1 0200010 DKI JAKARTA (operator_a's own satker)
//   S2 0200020 DKI JAKARTA (operator_b's satker — same wilayah as S1)
//   S3 0300010 JAWA BARAT  (different wilayah)
// so this also exercises the DB-backed Wilayah tier, not only the pure ones.
//
// Out-of-scope reads must answer 404, NOT 403: a 403 confirms the row exists and
// turns the endpoint into an existence oracle across satkers.
test.describe('Kebutuhan BMN — object-level satker scoping (#93)', () => {
  const detail = (request: APIRequestContext, token: string, id: string) =>
    request.get(`${KB_API}/satker/${id}?page=1&per_page=20`, {
      headers: { Authorization: `Bearer ${token}` },
    });

  test('operator reads its own satker row but not another satker in the campaign', async ({
    request,
  }) => {
    const { accessToken } = await apiLogin(request, credsFor(userFor('operator_a')));

    const own = await detail(request, accessToken, S1_OPERATOR);
    expect(own.status(), 'operator_a reads its OWN satker detail').toBe(200);

    const other = await detail(request, accessToken, S2_WILAYAH);
    expect(other.status(), 'operator_a denied operator_b detail (fails closed)').toBe(404);
  });

  test('validator_wilayah reads across its wilayah but not beyond it', async ({ request }) => {
    const { accessToken } = await apiLogin(request, credsFor(userFor('validator_wilayah')));

    // DKI validator over a DKI satker it does not itself belong to: allowed.
    const inRegion = await detail(request, accessToken, S2_WILAYAH);
    expect(inRegion.status(), 'validator_wilayah (DKI) reads a DKI satker').toBe(200);

    // Same role, different wilayah: denied.
    const outOfRegion = await detail(request, accessToken, S3_PUSAT);
    expect(outOfRegion.status(), 'validator_wilayah (DKI) denied a JAWA BARAT satker').toBe(404);
  });

  test('validator_pusat is unrestricted across satkers', async ({ request }) => {
    const { accessToken } = await apiLogin(request, credsFor(userFor('validator_pusat')));

    for (const [id, label] of [
      [S1_OPERATOR, '0200010'],
      [S2_WILAYAH, '0200020'],
      [S3_PUSAT, '0300010'],
    ] as const) {
      const resp = await detail(request, accessToken, id);
      expect(resp.status(), `validator_pusat reads satker ${label}`).toBe(200);
    }
  });
});

// ── Tabel: pencarian dan ekspor ─────────────────────────────────────────────
// Tiga tabel Kebutuhan BMN yang datanya termuat penuh (satker di halaman detail, daftar barang dan analisis per
// barang di halaman satker) punya kotak cari dan ekspor di atasnya. Jawaban API disimulasikan: tes ini tentang
// tampilan dan isi berkas, bukan tentang data seed, dan tak menulis apa pun.
test.describe('Kebutuhan BMN — search and export of the tables', () => {
  test.use({ storageState: storageStatePath('admin') });
  const API = '**/api/v1/perlengkapan/kebutuhan-bmn';
  const waktu = '2026-01-01T00:00:00Z';
  const satkerJson = (id: string, kode: string, nama: string | null, status: number, prioritas: number) => ({
    id, pengajuan_id: 'p-uji', satker_id: kode, satker_nama: nama, status_kode: status, prioritas,
    created_at: waktu, updated_at: waktu,
  });
  const lembar = (b: Buffer) =>
    b.toString('utf8').slice(1).split('\r\n').filter(Boolean).map((l) => l.split(';'));

  test('the satker table of a pengajuan is searched by name and status word, and exported with its priority as a number', async ({ page }) => {
    const galat: string[] = [];
    page.on('pageerror', (e) => galat.push(String(e)));
    const satkers = [
      satkerJson('s1', '0200010', 'Kejaksaan Negeri Bandung', 2001, 2),
      satkerJson('s2', '0200020', 'Kejaksaan Negeri Bogor', 2006, 1),
      satkerJson('s3', '0300010', null, 2006, 3),
    ];
    await page.route(new RegExp('/api/v1/perlengkapan/kebutuhan-bmn/pengajuan/p-uji$'), (route) =>
      route.fulfill({
        json: {
          success: true, message: '',
          data: {
            id: 'p-uji', nama: 'Kebutuhan BMN 2027', deskripsi: null, tahun: 2027, tgl_mulai: '2026-01-01',
            tgl_selesai: '2026-12-31', pilihan_satker: 'semua', id_jenis_asset: [], is_appv_daskrimti: false,
            status_kode: 2001, created_by: null, updated_by: null, created_at: waktu, updated_at: waktu, version: 1,
            assets: [], satkers, allowed_transitions: [],
          },
        },
      }),
    );
    await page.goto(`${BASE}/kebutuhan-bmn/detail/p-uji`, { waitUntil: 'domcontentloaded' });

    const tampak = page.locator('table tbody tr:visible');
    await expect(tampak).toHaveCount(3, { timeout: 20000 });
    const unduh = async (id: string) => {
      const [berkas] = await Promise.all([page.waitForEvent('download'), page.getByTestId(id).click()]);
      return { nama: berkas.suggestedFilename(), isi: readFileSync((await berkas.path())!) };
    };

    // The name; a satker with no name is shown, searched and exported by its code.
    await page.getByTestId('kebutuhan-satker-cari').fill('bogor');
    await expect(page.getByTestId('kebutuhan-satker-cari-hasil')).toHaveText('1 cocok');
    await expect(tampak).toHaveCount(1);
    await page.getByTestId('kebutuhan-satker-cari').fill('0300010');
    await expect(tampak, 'the unnamed satker is found by its code').toHaveCount(1);

    // The status word on the screen finds the rows that carry it, and the file says the same word.
    await page.getByTestId('kebutuhan-satker-cari').fill('');
    const kata = (await tampak.nth(1).locator('td').nth(1).innerText()).trim();
    await page.getByTestId('kebutuhan-satker-cari').fill(kata);
    await expect(tampak, `two satker are '${kata}'`).toHaveCount(2);
    const csv = await unduh('kebutuhan-satker-ekspor-csv');
    expect(csv.nama).toMatch(/^Satker-pada-kebutuhan-BMN_\d{4}-\d{2}-\d{2}\.csv$/);
    const baris = lembar(csv.isi);
    expect(baris[0]).toEqual(['Nama satker', 'Status', 'Prioritas']);
    expect(baris.slice(1).map((b) => b[1]), 'every exported row carries the word searched').toEqual([kata, kata]);
    expect(baris.map((b) => b[0]), 'the unnamed satker is named by its code in the file').toContain('0300010');

    // Excel: the priority is a number a spreadsheet can sort and add, the name stays text.
    await page.getByTestId('kebutuhan-satker-cari').fill('');
    const excel = await unduh('kebutuhan-satker-ekspor-excel');
    const xml = excel.isi.toString('latin1');
    expect(xml).toContain('<c r="C2" s="0"><v>2</v></c>');
    expect(xml).toContain('<c r="A2" s="0" t="inlineStr">');
    expect((await unduh('kebutuhan-satker-ekspor-csv')).isi.toString('utf8').slice(1).split('\r\n').filter(Boolean).length, 'header + 3 satker').toBe(4);
    expect(galat, 'no error thrown inside the page').toEqual([]);
  });

  test('goods and the analysis of one satker are searched and exported, the count columns as numbers, and a hidden row takes its drawer', async ({ page }) => {
    const galat: string[] = [];
    page.on('pageerror', (e) => galat.push(String(e)));
    const sid = 'satker-uji';
    const satker = satkerJson(sid, '0200010', 'Kejaksaan Negeri Bandung', 2001, 1);
    const barang = (id: string, nama: string, kode: string | null, jumlah: number, satuan: string, setuju: number, alasan: string | null, prioritas: number) => ({
      id, pengajuan_satker_id: sid, nama, kode_barang: kode, jumlah, satuan, jml_setuju: setuju, alasan, keterangan: null,
      prioritas, skor: 0, file_pendukung: null, existing_count: 0, existing_condition: null, created_by: null, updated_by: null,
      created_at: waktu, updated_at: waktu,
    });
    const daftar = [
      barang('b1', 'Laptop', '3.10.01.02.001', 5, 'unit', 3, 'Peremajaan', 1),
      barang('b2', 'Printer', null, 77, 'unit', 0, null, 2),
      barang('b3', 'Meja Kerja', '3.10.02.01.005', 10, 'buah', 10, 'Pegawai baru', 3),
    ];
    await page.route(new RegExp(`/api/v1/perlengkapan/kebutuhan-bmn/satker/${sid}(\\?.*)?$`), (route) =>
      route.fulfill({ json: { success: true, message: '', data: { ...satker, barang_list: daftar, total_barang: 3, total_jumlah: 17 } } }),
    );
    await page.route(new RegExp(`/api/v1/perlengkapan/kebutuhan-bmn/satker/${sid}/aktivitas`), (route) =>
      route.fulfill({ json: { success: true, message: '', data: [] } }),
    );
    const aset = (n: string, nama: string) => ({ no_aset: n, nama_aset: nama, kondisi: 'Baik', lokasi: null });
    await page.route(new RegExp(`/api/v1/perlengkapan/kebutuhan-bmn/satker/${sid}/analisis`), (route) =>
      route.fulfill({
        json: {
          success: true, message: '',
          data: {
            satker, data_pegawai: null, integrasi_sync: null, is_snapshot: false, snapshot_at: null,
            summary: { total_diminta: 17, total_existing: 2, total_gap: 15, kelayakan_persen: 11.8 },
            barang_list: [
              { ...daftar[0], existing_assets: [aset('A1', 'Laptop kantor'), aset('A2', 'Laptop lama')], gap: 3, recommendation: 'Ajukan pengadaan' },
              { ...daftar[1], existing_assets: [], gap: 2, recommendation: 'Ajukan pengadaan' },
              { ...daftar[2], existing_assets: [], gap: -2, recommendation: 'Kebutuhan terpenuhi' },
            ],
          },
        },
      }),
    );
    await page.goto(`${BASE}/kebutuhan-bmn/satker/${sid}`, { waitUntil: 'domcontentloaded' });
    const unduh = async (id: string) => {
      const [berkas] = await Promise.all([page.waitForEvent('download'), page.getByTestId(id).click()]);
      return { nama: berkas.suggestedFilename(), isi: readFileSync((await berkas.path())!) };
    };

    // ── Daftar barang
    const tampak = page.locator('table tbody tr:visible');
    await expect(tampak).toHaveCount(3, { timeout: 20000 });
    await page.getByTestId('kebutuhan-barang-cari').fill('laptop');
    await expect(page.getByTestId('kebutuhan-barang-cari-hasil')).toHaveText('1 cocok');
    await expect(tampak, 'the two other goods leave the screen, not only the count').toHaveCount(1);
    const satu = lembar((await unduh('kebutuhan-barang-ekspor-csv')).isi);
    expect(satu[0]).toEqual(['Nama barang', 'Kode', 'Jumlah', 'Satuan', 'Disetujui', 'Prioritas', 'Alasan']);
    expect(satu[1], 'quantity and unit come apart, so the quantity is a number').toEqual(['Laptop', '3.10.01.02.001', '5', 'unit', '3', '1', 'Peremajaan']);
    // 77 is the quantity of the printer and appears in no text of any row: a figure is not searched.
    await page.getByTestId('kebutuhan-barang-cari').fill('77');
    await expect(page.getByTestId('kebutuhan-barang-cari-kosong'), 'a figure is not searched').toBeVisible();
    await page.getByTestId('kebutuhan-barang-cari').fill('');
    await expect(tampak, 'clearing the search brings all three back').toHaveCount(3);
    const semua = lembar((await unduh('kebutuhan-barang-ekspor-csv')).isi);
    expect(semua.length, 'header + 3 goods').toBe(4);
    expect(semua[2].slice(0, 2), 'an empty code is an empty cell, not a dash').toEqual(['Printer', '']);
    const xml = (await unduh('kebutuhan-barang-ekspor-excel')).isi.toString('latin1');
    expect(xml, 'the quantity is a number').toContain('<c r="C2" s="0"><v>5</v></c>');
    expect(xml, 'the approved count is a number').toContain('<c r="E4" s="0"><v>10</v></c>');
    expect(xml, 'a missing code stays an empty text cell').toContain('<c r="B3" s="0" t="inlineStr">');

    // ── Analisis kelayakan
    await page.getByRole('button', { name: /Analisis kelayakan/ }).click();
    const analisis = page.getByTestId('kebutuhan-analisis-cari');
    await expect(analisis).toBeVisible({ timeout: 20000 });
    const buka = page.getByText('Lihat aset yang sudah ada di SIMAN');
    await expect(buka, 'only the laptop has existing assets').toHaveCount(1);
    await expect(buka).toBeVisible();
    await analisis.fill('meja');
    await expect(page.getByTestId('kebutuhan-analisis-cari-hasil')).toHaveText('1 cocok');
    await expect(buka, 'the laptop row and its drawer left together').toBeHidden();
    const hasil = lembar((await unduh('kebutuhan-analisis-ekspor-csv')).isi);
    expect(hasil[0]).toEqual(['Nama barang', 'Diminta', 'Sudah ada di SIMAN', 'Selisih', 'Rekomendasi']);
    expect(hasil[1], 'a surplus is a plain negative number').toEqual(['Meja Kerja', '10', '0', '-2', 'Kebutuhan terpenuhi']);
    await analisis.fill('pengadaan');
    await expect(page.getByTestId('kebutuhan-analisis-cari-hasil'), 'the recommendation text is searched').toHaveText('2 cocok');
    await analisis.fill('');
    const sheet = (await unduh('kebutuhan-analisis-ekspor-excel')).isi.toString('latin1');
    expect(sheet).toContain('<c r="D2" s="0"><v>3</v></c>');
    expect(sheet, 'the existing count is a number').toContain('<c r="C2" s="0"><v>2</v></c>');
    expect(sheet, 'a negative gap is a number').toContain('<c r="D4" s="0"><v>-2</v></c>');
    expect(galat, 'no error thrown inside the page').toEqual([]);
  });
  // Dua cacat yang ditemukan review #1198, keduanya di halaman satker.
  const barangJson = (id: string, sid: string, nama: string, jumlah: number) => ({
    id, pengajuan_satker_id: sid, nama, kode_barang: null, jumlah, satuan: 'unit', jml_setuju: 0, alasan: null,
    keterangan: null, prioritas: 1, skor: 0, file_pendukung: null, existing_count: 0, existing_condition: null,
    created_by: null, updated_by: null, created_at: waktu, updated_at: waktu,
  });
  const analisisJson = (satker: unknown, daftar: ReturnType<typeof barangJson>[]) => ({
    satker, data_pegawai: null, integrasi_sync: null, is_snapshot: false, snapshot_at: null,
    summary: { total_diminta: daftar.reduce((a, b) => a + b.jumlah, 0), total_existing: 0, total_gap: 0, kelayakan_persen: 0 },
    barang_list: daftar.map((b) => ({ ...b, existing_assets: [], gap: b.jumlah, recommendation: 'Ajukan pengadaan' })),
  });

  // Jawaban satker berhalaman, seperti servernya: `per_page` yang diminta dihormati (bawaan 20) dan total_jumlah
  // hanya menjumlah halaman yang dikirim. Aplikasi meminta 200 per halaman (`BARANG_PER_HALAMAN` di
  // `kebutuhan_bmn_api.rs`), jadi barang ke-201 ("Printer") baru ada di halaman dua. Dengan hanya 21 barang,
  // seluruhnya sudah tiba di halaman pertama dan perulangan halaman tak pernah dijalankan di peramban
  // (mutasi KC6 dan KC7 selamat).
  test('a satker with more goods than one page is loaded whole, so search, export and the total reach the 201st', async ({ page }) => {
    const galat: string[] = [];
    page.on('pageerror', (e) => galat.push(String(e)));
    const sid = 'satker-banyak';
    const satker = satkerJson(sid, '0200010', 'Kejaksaan Negeri Bandung', 2001, 1);
    const nama = [...Array.from({ length: 200 }, (_, i) => `Barang ${String(i + 1).padStart(3, '0')}`), 'Printer'];
    const daftar = nama.map((n, i) => barangJson(`b${i + 1}`, sid, n, i + 1));
    const halamanDiminta: number[] = [];
    await page.route(new RegExp(`/api/v1/perlengkapan/kebutuhan-bmn/satker/${sid}(\\?.*)?$`), (route) => {
      const u = new URL(route.request().url());
      const per = Number(u.searchParams.get('per_page') ?? 20);
      const hal = Number(u.searchParams.get('page') ?? 1);
      halamanDiminta.push(hal);
      const potong = daftar.slice((hal - 1) * per, hal * per);
      return route.fulfill({
        json: { success: true, message: '', data: { ...satker, barang_list: potong, total_barang: daftar.length, total_jumlah: potong.reduce((a, b) => a + b.jumlah, 0) } },
      });
    });
    await page.route(new RegExp(`/api/v1/perlengkapan/kebutuhan-bmn/satker/${sid}/aktivitas`), (route) =>
      route.fulfill({ json: { success: true, message: '', data: [] } }),
    );
    await page.route(new RegExp(`/api/v1/perlengkapan/kebutuhan-bmn/satker/${sid}/analisis`), (route) =>
      route.fulfill({ json: { success: true, message: '', data: analisisJson(satker, daftar) } }),
    );
    await page.goto(`${BASE}/kebutuhan-bmn/satker/${sid}`, { waitUntil: 'domcontentloaded' });

    const tampak = page.locator('table tbody tr:visible');
    await expect(tampak, 'all 201 goods, not the 200 of the first page').toHaveCount(201, { timeout: 20000 });
    expect(halamanDiminta, 'the second page was asked for').toContain(2);
    // 1 + 2 + ... + 201 = 20301. The server summed only the page it sent (20100); the card must say 20.301.
    await expect(page.getByText('Jumlah diminta', { exact: true }).locator('xpath=..')).toContainText('20.301');
    await page.getByTestId('kebutuhan-barang-cari').fill('printer');
    await expect(page.getByTestId('kebutuhan-barang-cari-hasil'), 'the 201st is found').toHaveText('1 cocok');
    const unduh = async () => {
      const [berkas] = await Promise.all([page.waitForEvent('download'), page.getByTestId('kebutuhan-barang-ekspor-csv').click()]);
      return lembar(readFileSync((await berkas.path())!));
    };
    const satu = await unduh();
    expect(satu.length, 'header + the match that is on page two').toBe(2);
    expect(satu[1][0]).toBe('Printer');
    await page.getByTestId('kebutuhan-barang-cari').fill('');
    expect((await unduh()).length - 1, 'the file holds all 201, not 200').toBe(201);
    expect(galat, 'no error thrown inside the page').toEqual([]);
  });

  // Operator menghapus barang di tab Daftar Barang lalu membuka tab Analisis TANPA memuat ulang halaman: analisis
  // yang lama tak boleh diekspor. Jawaban analisis kedua sengaja lambat: selama itu tab harus berkata "memuat",
  // bukan memperlihatkan tabel lama beserta tombol ekspornya.
  test('an analysis export taken after deleting goods, without a reload, no longer holds the deleted goods', async ({ page }) => {
    const galat: string[] = [];
    page.on('pageerror', (e) => galat.push(String(e)));
    const sid = 'satker-ubah';
    const satker = satkerJson(sid, '0200010', 'Kejaksaan Negeri Bandung', 2001, 1);
    let daftar = [barangJson('b1', sid, 'Laptop', 5), barangJson('b2', sid, 'Printer', 2), barangJson('b3', sid, 'Meja Kerja', 10)];
    let muatAnalisis = 0;
    const dasar = '/api/v1/perlengkapan/kebutuhan-bmn';
    await page.route(new RegExp(`${dasar}/satker/${sid}(\\?.*)?$`), (route) =>
      route.fulfill({
        json: { success: true, message: '', data: { ...satker, barang_list: daftar, total_barang: daftar.length, total_jumlah: daftar.reduce((a, b) => a + b.jumlah, 0) } },
      }),
    );
    await page.route(new RegExp(`${dasar}/satker/${sid}/aktivitas`), (route) => route.fulfill({ json: { success: true, message: '', data: [] } }));
    await page.route(new RegExp(`${dasar}/satker/${sid}/analisis`), async (route) => {
      muatAnalisis += 1;
      if (muatAnalisis >= 2) await new Promise((r) => setTimeout(r, 2500));
      await route.fulfill({ json: { success: true, message: '', data: analisisJson(satker, daftar) } });
    });
    await page.route(new RegExp(`${dasar}/barang/b2$`), (route) => {
      daftar = daftar.filter((b) => b.id !== 'b2');
      return route.fulfill({ json: { success: true, message: '', data: null } });
    });
    await page.goto(`${BASE}/kebutuhan-bmn/satker/${sid}`, { waitUntil: 'domcontentloaded' });

    // The analysis is loaded once, with the printer in it.
    await page.getByRole('button', { name: /Analisis kelayakan/ }).click();
    await expect(page.getByTestId('kebutuhan-analisis-cari')).toBeVisible({ timeout: 20000 });
    await page.getByRole('button', { name: /Daftar barang/ }).click();

    // Delete the printer from the goods tab.
    const tampak = page.locator('table tbody tr:visible');
    await expect(tampak).toHaveCount(3);
    await tampak.filter({ hasText: 'Printer' }).locator('button').click();
    await expect(tampak, 'the printer is gone from the goods tab').toHaveCount(2, { timeout: 20000 });

    // The analysis is being reloaded: no table, no export buttons, only the word that says so.
    await page.getByRole('button', { name: /Analisis kelayakan/ }).click();
    await expect(page.getByTestId('analisis-memuat')).toBeVisible();
    await expect(page.getByTestId('kebutuhan-analisis-ekspor-csv'), 'no export of the old analysis while it reloads').toHaveCount(0);

    // When the fresh one arrives, the export holds what is left.
    await expect(page.getByTestId('kebutuhan-analisis-cari')).toBeVisible({ timeout: 20000 });
    const [berkas] = await Promise.all([page.waitForEvent('download'), page.getByTestId('kebutuhan-analisis-ekspor-csv').click()]);
    const baris = lembar(readFileSync((await berkas.path())!));
    expect(baris.map((b) => b[0]), 'the deleted goods are not in the file').toEqual(['Nama barang', 'Laptop', 'Meja Kerja']);
    expect(muatAnalisis, 'the analysis was fetched again after the change').toBeGreaterThanOrEqual(2);
    expect(galat, 'no error thrown inside the page').toEqual([]);
  });
  // Dua perubahan beruntun memuat analisis dua kali. Jawaban pertama (potret lama, lambat) datang SESUDAH yang kedua
  // (potret baru): ia tak boleh menimpanya, kalau tidak berkas ekspor memuat barang yang sudah dihapus.
  test('a slow analysis answer that arrives after a newer one does not overwrite it', async ({ page }) => {
    const galat: string[] = [];
    page.on('pageerror', (e) => galat.push(String(e)));
    const sid = 'satker-balap';
    const satker = satkerJson(sid, '0200010', 'Kejaksaan Negeri Bandung', 2001, 1);
    let daftar = [barangJson('b1', sid, 'Laptop', 5), barangJson('b2', sid, 'Printer', 2), barangJson('b3', sid, 'Meja Kerja', 10)];
    let muat = 0;
    let lambatSelesai!: () => void;
    const lambat = new Promise<void>((r) => (lambatSelesai = r));
    const dasar = '/api/v1/perlengkapan/kebutuhan-bmn';
    await page.route(new RegExp(`${dasar}/satker/${sid}(\\?.*)?$`), (route) =>
      route.fulfill({
        json: { success: true, message: '', data: { ...satker, barang_list: daftar, total_barang: daftar.length, total_jumlah: 0 } },
      }),
    );
    await page.route(new RegExp(`${dasar}/satker/${sid}/aktivitas`), (route) => route.fulfill({ json: { success: true, message: '', data: [] } }));
    await page.route(new RegExp(`${dasar}/satker/${sid}/analisis`), async (route) => {
      muat += 1;
      const nomor = muat;
      const potret = [...daftar]; // the answer is the state AT REQUEST TIME, as a real server would give
      if (nomor === 2) await new Promise((r) => setTimeout(r, 3000));
      await route.fulfill({ json: { success: true, message: '', data: analisisJson(satker, potret) } });
      if (nomor === 2) lambatSelesai();
    });
    await page.route(new RegExp(`${dasar}/barang/(b2|b3)$`), (route) => {
      const id = route.request().url().split('/').pop();
      daftar = daftar.filter((b) => b.id !== id);
      return route.fulfill({ json: { success: true, message: '', data: null } });
    });
    await page.goto(`${BASE}/kebutuhan-bmn/satker/${sid}`, { waitUntil: 'domcontentloaded' });

    await page.getByRole('button', { name: /Analisis kelayakan/ }).click();
    await expect(page.getByTestId('kebutuhan-analisis-cari')).toBeVisible({ timeout: 20000 });
    await page.getByRole('button', { name: /Daftar barang/ }).click();

    const tampak = page.locator('table tbody tr:visible');
    await expect(tampak).toHaveCount(3);
    await tampak.filter({ hasText: 'Printer' }).locator('button').click(); // analysis request no. 2: slow, still holds the meja
    await expect(tampak).toHaveCount(2, { timeout: 20000 });
    await tampak.filter({ hasText: 'Meja Kerja' }).locator('button').click(); // analysis request no. 3: fast, only the laptop
    await expect(tampak).toHaveCount(1, { timeout: 20000 });

    await page.getByRole('button', { name: /Analisis kelayakan/ }).click();
    await expect(page.getByTestId('kebutuhan-analisis-cari')).toBeVisible({ timeout: 20000 });
    await lambat; // the old answer has now been delivered to the page
    await page.waitForTimeout(500);
    const [berkas] = await Promise.all([page.waitForEvent('download'), page.getByTestId('kebutuhan-analisis-ekspor-csv').click()]);
    expect(
      lembar(readFileSync((await berkas.path())!)).map((b) => b[0]),
      'the late, old answer did not bring the meja back',
    ).toEqual(['Nama barang', 'Laptop']);
    expect(galat, 'no error thrown inside the page').toEqual([]);
  });
  // Meninggalkan halaman satker membuang sinyal-sinyal komponennya, tetapi tidak membatalkan pekerjaan `spawn_local`
  // yang sudah berjalan. Membaca sinyal yang sudah dibuang MENGHENTIKAN program (panik) di dalam callback peramban;
  // yang benar adalah membuang jawaban yang terlambat diam-diam. Halaman dimasuki dari halaman detail (navigasi
  // dalam aplikasi) lalu ditinggalkan dengan "Kembali": dengan `goto` langsung tak ada komponen yang dibuang.
  const masukSatkerDariDetail = async (page: import('@playwright/test').Page, sid: string, daftarAwal: ReturnType<typeof barangJson>[]) => {
    const dasar = '/api/v1/perlengkapan/kebutuhan-bmn';
    const satker = satkerJson(sid, '0200010', 'Kejaksaan Negeri Bandung', 2001, 1);
    let daftar = [...daftarAwal];
    const tahan = { satker: null as Promise<void> | null, analisis: null as Promise<void> | null, hapus: null as Promise<void> | null };
    let muatSatker = 0;
    let muatAnalisis = 0;
    await page.route(new RegExp(`${dasar}/pengajuan/p-uji$`), (route) =>
      route.fulfill({
        json: {
          success: true, message: '',
          data: {
            id: 'p-uji', nama: 'Kebutuhan BMN 2027', deskripsi: null, tahun: 2027, tgl_mulai: '2026-01-01', tgl_selesai: '2026-12-31',
            pilihan_satker: 'semua', id_jenis_asset: [], is_appv_daskrimti: false, status_kode: 2001, created_by: null, updated_by: null,
            created_at: waktu, updated_at: waktu, version: 1, assets: [], satkers: [satker], allowed_transitions: [],
          },
        },
      }),
    );
    await page.route(new RegExp(`${dasar}/satker/${sid}(\\?.*)?$`), async (route) => {
      muatSatker += 1;
      const potret = [...daftar];
      if (muatSatker >= 2 && tahan.satker) await tahan.satker;
      await route.fulfill({
        json: { success: true, message: '', data: { ...satker, barang_list: potret, total_barang: potret.length, total_jumlah: 0 } },
      });
    });
    await page.route(new RegExp(`${dasar}/satker/${sid}/aktivitas`), (route) => route.fulfill({ json: { success: true, message: '', data: [] } }));
    await page.route(new RegExp(`${dasar}/satker/${sid}/analisis`), async (route) => {
      muatAnalisis += 1;
      const potret = [...daftar];
      if (muatAnalisis >= 2 && tahan.analisis) await tahan.analisis;
      await route.fulfill({ json: { success: true, message: '', data: analisisJson(satker, potret) } });
    });
    await page.route(new RegExp(`${dasar}/barang/[a-z0-9]+$`), async (route) => {
      const id = route.request().url().split('/').pop();
      if (tahan.hapus) await tahan.hapus;
      daftar = daftar.filter((b) => b.id !== id);
      await route.fulfill({ json: { success: true, message: '', data: null } });
    });
    const rusak: string[] = [];
    page.on('pageerror', (e) => rusak.push(`pageerror: ${e}`));
    page.on('console', (m) => {
      if (m.type() === 'error' && /panicked|unreachable|already been disposed/i.test(m.text())) rusak.push(`console: ${m.text().slice(0, 160)}`);
    });
    await page.goto(`${BASE}/kebutuhan-bmn/detail/p-uji`, { waitUntil: 'domcontentloaded' });
    await page.getByRole('link', { name: 'Detail' }).click(); // in-app navigation: the satker page mounts
    await expect(page.locator('table tbody tr:visible')).toHaveCount(daftarAwal.length, { timeout: 20000 });
    return { tahan, rusak, diminta: () => ({ satker: muatSatker, analisis: muatAnalisis }) };
  };
  const tigaBarang = () => [barangJson('b1', 's-nav', 'Laptop', 5), barangJson('b2', 's-nav', 'Printer', 2), barangJson('b3', 's-nav', 'Meja Kerja', 10)];
  const lepasLagi = () => {
    let lepas!: () => void;
    const janji = new Promise<void>((r) => (lepas = r));
    return { janji, lepas };
  };

  test('an analysis answer that arrives after the user left the satker page is dropped quietly', async ({ page }) => {
    const { tahan, rusak } = await masukSatkerDariDetail(page, 's-nav', tigaBarang());
    const analisis = lepasLagi();
    tahan.analisis = analisis.janji; // the refresh after the delete will not answer until released
    await page.locator('table tbody tr:visible').filter({ hasText: 'Printer' }).locator('button').click();
    await expect(page.locator('table tbody tr:visible'), 'the goods table is back while the analysis is still pending').toHaveCount(2, { timeout: 20000 });
    await page.getByRole('button', { name: 'Kembali' }).click();
    await expect(page.getByTestId('kebutuhan-satker-cari'), 'back on the detail page').toBeVisible({ timeout: 20000 });
    analisis.lepas();
    await page.waitForTimeout(1000);
    expect(rusak, 'the late answer was dropped, not read from a disposed signal').toEqual([]);
  });

  test('a delete that finishes after the user left the satker page does not start a reload', async ({ page }) => {
    const { tahan, rusak, diminta } = await masukSatkerDariDetail(page, 's-nav', tigaBarang());
    const hapus = lepasLagi();
    tahan.hapus = hapus.janji; // the server answers the delete only when released
    await page.locator('table tbody tr:visible').filter({ hasText: 'Printer' }).locator('button').click();
    await page.getByRole('button', { name: 'Kembali' }).click();
    await expect(page.getByTestId('kebutuhan-satker-cari'), 'back on the detail page').toBeVisible({ timeout: 20000 });
    const sebelum = diminta();
    hapus.lepas();
    await page.waitForTimeout(1000);
    expect(rusak, 'the finished delete did not reload into a disposed page').toEqual([]);
    expect(diminta(), 'and it asked the server for nothing: no goods, no analysis').toEqual(sebelum);
  });

  test('a goods answer that arrives after the user left the satker page is dropped quietly', async ({ page }) => {
    const { tahan, rusak } = await masukSatkerDariDetail(page, 's-nav', tigaBarang());
    const satker = lepasLagi();
    tahan.satker = satker.janji;
    await page.locator('table tbody tr:visible').filter({ hasText: 'Printer' }).locator('button').click();
    await page.waitForTimeout(500); // the delete has answered; the reload of the goods is now held
    await page.goBack();
    await expect(page.getByTestId('kebutuhan-satker-cari'), 'back on the detail page').toBeVisible({ timeout: 20000 });
    satker.lepas();
    await page.waitForTimeout(1000);
    expect(rusak, 'the late goods answer was dropped, not read from a disposed signal').toEqual([]);
  });
});
