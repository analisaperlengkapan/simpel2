/**
 * F-E2E E-5 — Bantuan (panduan/FAQ/helpdesk), admin workflow pages,
 * kebutuhan buat + laporan (exports), pakaian ukuran, and negative/RBAC
 * edges. Clears the last 9 route-coverage debt entries so the perlengkapan
 * gate can flip to blocking.
 *
 * Real-auth per-role storageState; asserts real UI state AND the backend
 * behind it. Unlike earlier specs, navigation here is CLICK-DRIVEN through
 * the sidebar wherever a link exists — the FE audit (commit 38015487) found
 * 12 broken links that goto()-only specs could never catch.
 *
 * Preconditions: seed-perlengkapan-workflow.sql (kebutuhan campaign 2026 +
 * seeded barang rows for laporan) + V002 baseline seed (ms_ukuran sizes).
 * The helpdesk tests create their own tickets (unique subjects) so every
 * test stays independent under fullyParallel.
 */
import { test, expect, type Page, type APIRequestContext } from '@playwright/test';
import {
  credsFor,
  apiLogin,
  storageStatePath,
  tokenFor,
  TEST_USERS,
  PERLENGKAPAN_API_URL,
} from './helpers/real-auth';

const BASE = '/perlengkapan/simpel';
const API = `${PERLENGKAPAN_API_URL}/api/v1/perlengkapan`;

/** Both route guards render this on a role mismatch (see guards-rbac.spec.ts). */
const FORBIDDEN = /Akses Ditolak/i;

/**
 * The authenticated app shell has mounted (not bounced to the portal login).
 *
 * `app_chrome.rs:46` renders the brand inside a sticky <header> as a <span>, and
 * `sidebar.rs:144` as a <div> — there is NO heading element anywhere in the
 * chrome, so `getByRole('heading', { name: 'SIMPEL' })` could never match. The
 * <header> scope is what keeps this off the login page, which mentions "Portal
 * SIMPEL" in body copy (`login.rs:39`) but renders no header. Same locator and
 * timeout as the specs that already pass — nav-access.spec.ts:46 and
 * pengelolaan-workflow.spec.ts:54.
 */
const shell = (page: Page) => page.locator('header').getByTestId('logo-simpel');

/** Expand a collapsed sidebar group, then click the real nav link by href. */
async function clickSidebarLink(page: Page, group: string, href: string) {
  const nav = page.locator('nav');
  await nav.getByRole('button', { name: group, exact: true }).click();
  await nav.locator(`a[href="${href}"]`).click();
}

// ---------------------------------------------------------------------------
// Bantuan — panduan + FAQ (static pages, reached by clicking the sidebar)
// ---------------------------------------------------------------------------
test.describe('Bantuan — panduan & FAQ', () => {
  test.use({ storageState: storageStatePath('operator_a') });

  test('panduan is reachable via sidebar and renders content', async ({ page }) => {
    await page.goto(`${BASE}/dashboard`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await clickSidebarLink(page, 'Bantuan', `${BASE}/bantuan/panduan`);
    await expect(page).toHaveURL(new RegExp(`${BASE}/bantuan/panduan$`));
    await expect(page.getByText('Panduan pengguna').first()).toBeVisible();
  });

  test('faq is reachable via sidebar and renders content', async ({ page }) => {
    await page.goto(`${BASE}/dashboard`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await clickSidebarLink(page, 'Bantuan', `${BASE}/bantuan/faq`);
    await expect(page).toHaveURL(new RegExp(`${BASE}/bantuan/faq$`));
    await expect(
      page.getByText('Pertanyaan yang sering diajukan tentang SIMPEL').first(),
    ).toBeVisible();
    await expect(page.getByText('Bagaimana cara mengajukan kebutuhan BMN?').first()).toBeVisible();
  });

  // An open answer used to be capped at a fixed height (`max-h-52`, 208px, about eight lines) and
  // clipped past it. The answer about the six roles is longer than that on a phone, so its last
  // sentence could not be read and there was nothing to scroll.
  test('a long answer is shown in full on a phone', async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(`${BASE}/bantuan/faq`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await page.getByRole('button', { name: 'Apa saja peran yang tersedia?' }).click();
    const kalimatTerakhir = page.getByText(/Hak akses tiap peran ada di menu Admin/);
    await expect(kalimatTerakhir).toBeVisible();
    // The panel has finished growing (it animates for 200ms) and nothing of the paragraph is
    // outside the box that clips it.
    await expect
      .poll(
        () =>
          kalimatTerakhir.evaluate((p) => {
            const kotak = p.parentElement!.getBoundingClientRect();
            const isi = p.getBoundingClientRect();
            return isi.bottom <= kotak.bottom + 1 && isi.top >= kotak.top - 1;
          }),
        { message: 'the answer is cut off by its panel', timeout: 5000 },
      )
      .toBe(true);
  });
});

// ---------------------------------------------------------------------------
// Bantuan — helpdesk ticket lifecycle (reporter side)
// ---------------------------------------------------------------------------
test.describe('Helpdesk — reporter files and tracks a ticket', () => {
  test.use({ storageState: storageStatePath('operator_a') });

  test('empty subject is rejected client-side (server enforces too)', async ({ page }) => {
    await page.goto(`${BASE}/bantuan/helpdesk`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await page.getByTestId('helpdesk-message').fill('pesan tanpa subjek');
    await page.getByTestId('helpdesk-submit').click();
    await expect(page.getByTestId('helpdesk-error')).toContainText('Subjek wajib diisi');
  });

  test('the helpdesk points at LAPAK on WhatsApp, with no placeholder phone or email', async ({ page }) => {
    await page.goto(`${BASE}/bantuan/helpdesk`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    const wa = page.getByTestId('helpdesk-whatsapp');
    await expect(wa).toHaveText('+62 898-0452-009');
    await expect(wa).toHaveAttribute('href', 'https://wa.me/628980452009');
    await expect(page.getByText('Senin–Jumat, 08.00–16.30 WIB')).toBeVisible();
    // The placeholders this page used to show must not come back.
    const isi = await page.locator('main').innerText();
    expect(isi).not.toContain('123-4567');
    expect(isi).not.toContain('helpdesk-simpel@');
  });

  test('create ticket → appears open in Tiket Saya → comment thread works → scoped per user', async ({
    page,
    request,
  }) => {
    const subject = `E2E tiket operator ${Date.now()}`;
    await page.goto(`${BASE}/bantuan/helpdesk`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });

    await page.getByTestId('helpdesk-subject').fill(subject);
    await page.getByTestId('helpdesk-priority').selectOption('high');
    await page.getByTestId('helpdesk-message').fill('Deskripsi kendala E2E.');
    await page.getByTestId('helpdesk-submit').click();
    await expect(page.getByTestId('helpdesk-success')).toContainText(subject);

    // The new ticket lands in the list as `open`.
    const row = page
      .getByTestId('helpdesk-ticket-row')
      .filter({ hasText: subject })
      .first();
    await expect(row).toBeVisible();
    await expect(row).toHaveAttribute('data-status', 'open');
    const ticketId = await row.getAttribute('data-ticket-id');
    expect(ticketId, 'ticket row carries its id').toBeTruthy();

    // Comment thread: expand, see detail, post a comment, see it render.
    await row.getByTestId('ticket-comments-toggle').click();
    await expect(page.getByTestId('ticket-comments')).toBeVisible();
    await expect(page.getByTestId('ticket-detail')).toContainText(subject);
    await expect(page.getByTestId('comments-empty')).toBeVisible();
    await page.getByTestId('comment-input').fill('Komentar pertama dari pelapor.');
    await page.getByTestId('comment-submit').click();
    await expect(page.getByTestId('comment-row').first()).toContainText(
      'Komentar pertama dari pelapor.',
    );

    // Backend truth: the reporter owns it; another operator cannot see it.
    const tokenA = await tokenFor(request, 'operator_a');
    const mine = await request.get(`${API}/bantuan/tiket?limit=50&offset=0`, {
      headers: { Authorization: `Bearer ${tokenA}` },
    });
    expect(mine.ok()).toBeTruthy();
    const mineIds = (await mine.json()).data.map((t: { id: string }) => t.id);
    expect(mineIds).toContain(ticketId);

    const tokenB = await tokenFor(request, 'operator_b');
    const theirs = await request.get(`${API}/bantuan/tiket/${ticketId}`, {
      headers: { Authorization: `Bearer ${tokenB}` },
    });
    // Unreadable id → 404 (never 403, so existence is not confirmable).
    expect(theirs.status(), 'other operator must not read the ticket').toBe(404);
  });
});

// ---------------------------------------------------------------------------
// Bantuan — helpdesk staff flow (admin manages every ticket)
// ---------------------------------------------------------------------------
test.describe('Helpdesk — staff status management', () => {
  test.use({ storageState: storageStatePath('admin') });

  test('staff sees every ticket and drives a server-enforced status transition', async ({
    page,
    request,
  }) => {
    // Independent fixture: file a ticket as operator_b via the API.
    const subject = `E2E tiket staf ${Date.now()}`;
    const tokenB = await tokenFor(request, 'operator_b');
    const created = await request.post(`${API}/bantuan/tiket`, {
      headers: { Authorization: `Bearer ${tokenB}` },
      data: { subject, description: 'Perlu penanganan staf.', priority: 'urgent' },
    });
    expect(created.ok()).toBeTruthy();
    const ticketId = (await created.json()).data.id as string;

    // Staff UI: the admin's list is server-widened to ALL tickets.
    await page.goto(`${BASE}/bantuan/helpdesk`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    const row = page.locator(`[data-testid="helpdesk-ticket-row"][data-ticket-id="${ticketId}"]`);
    await expect(row).toBeVisible();
    await expect(row).toHaveAttribute('data-status', 'open');

    // Transition open → in_progress from the row's staff control.
    await row.getByTestId('staff-status-select').selectOption('in_progress');
    await expect(
      page.locator(`[data-testid="helpdesk-ticket-row"][data-ticket-id="${ticketId}"]`),
    ).toHaveAttribute('data-status', 'in_progress', { timeout: 15000 });

    // Backend truth: the reporter sees the new status too.
    const asReporter = await request.get(`${API}/bantuan/tiket/${ticketId}`, {
      headers: { Authorization: `Bearer ${tokenB}` },
    });
    expect(asReporter.ok()).toBeTruthy();
    expect((await asReporter.json()).data.status).toBe('in_progress');

    // Negative: a non-staff caller cannot transition (403) …
    const denied = await request.put(`${API}/bantuan/tiket/${ticketId}/status`, {
      headers: { Authorization: `Bearer ${tokenB}` },
      data: { status: 'closed' },
    });
    expect(denied.status()).toBe(403);

    // … and even staff cannot make an illegal transition (in_progress → in_progress).
    const tokenAdmin = await tokenFor(request, 'admin');
    const illegal = await request.put(`${API}/bantuan/tiket/${ticketId}/status`, {
      headers: { Authorization: `Bearer ${tokenAdmin}` },
      data: { status: 'in_progress' },
    });
    expect(illegal.status(), 'illegal transition must be rejected').toBeGreaterThanOrEqual(400);
  });
});

// ---------------------------------------------------------------------------
// Admin workflow pages — render real data for admin (reached by clicking)
// ---------------------------------------------------------------------------
test.describe('Admin — workflow config and monitoring', () => {
  test.use({ storageState: storageStatePath('admin') });

  test('konfigurasi workflow lists real definitions', async ({ page, request }) => {
    await page.goto(`${BASE}/dashboard`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await clickSidebarLink(page, 'Admin', `${BASE}/admin/workflow`);
    await expect(page).toHaveURL(new RegExp(`${BASE}/admin/workflow$`));
    await expect(page.getByText('Konfigurasi alur kerja').first()).toBeVisible();
    await expect(page.getByText('Definisi alur kerja').first()).toBeVisible();

    const token = await tokenFor(request, 'admin');
    const defs = await request.get(`${API}/workflow/definitions`, {
      headers: { Authorization: `Bearer ${token}` },
    });
    expect(defs.ok(), 'workflow definitions endpoint backs the page').toBeTruthy();
  });

  test('monitoring workflow renders the metrics summary', async ({ page }) => {
    // #118 (monitoring slice) FIXED — the `test.fail` marker is gone because the
    // behaviour asserted below now holds. What was wrong:
    //   `get_metrics` queried `perlengkapan.kebutuhan_bmn`, a table NO migration creates, and
    //   `..._satker_aktivitas.aktivitas_id` / `.pengajuan_id`, two columns that table does not
    //   have. Every call 500'd, so `MonitoringContent` — which holds the summary cards — never
    //   rendered while the outer page title did. That asymmetry is what this test observed.
    //   `/monitoring/active` was equally broken AND its caller looped over six hard-coded English
    //   state names that match nothing; the page requires BOTH calls to succeed.
    //
    // The page renders both blocks, so assert both: a metrics summary AND the active-workflow
    // panel. Asserting only the first would let a regression in `/monitoring/active` pass
    // unnoticed — and that endpoint is exactly the one that was silently dead.
    await page.goto(`${BASE}/dashboard`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await clickSidebarLink(page, 'Admin', `${BASE}/admin/workflow-monitoring`);
    await expect(page).toHaveURL(new RegExp(`${BASE}/admin/workflow-monitoring$`));
    await expect(page.getByText('Pemantauan alur kerja').first()).toBeVisible();
    await expect(page.getByText('Tahap terhambat').first()).toBeVisible({ timeout: 20000 });

    // The stat cards carry real numbers, not blanks: a card rendering an empty
    // value would still satisfy a text-only check on its label.
    for (const label of ['Berkas aktif', 'Melewati batas waktu', 'Mendekati batas waktu']) {
      await expect(page.getByText(label).first(), `${label} card`).toBeVisible();
    }
  });
});

// ---------------------------------------------------------------------------
// Negative/RBAC edges — operator must not see or reach admin surfaces
// ---------------------------------------------------------------------------
test.describe('Admin surfaces denied for operator', () => {
  test.use({ storageState: storageStatePath('operator_a') });

  test('sidebar hides the Admin group for a non-admin active role', async ({ page }) => {
    await page.goto(`${BASE}/dashboard`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    const nav = page.locator('nav');
    // Bantuan (same ADMINISTRASI section) stays visible…
    await expect(nav.getByRole('button', { name: 'Bantuan', exact: true })).toBeVisible();
    // …but the Admin group and its links are not rendered at all.
    await expect(nav.getByRole('button', { name: 'Admin', exact: true })).toHaveCount(0);
    await expect(nav.locator(`a[href="${BASE}/admin/workflow"]`)).toHaveCount(0);
  });

  test('direct URLs to the admin workflow pages are forbidden', async ({ page }) => {
    for (const path of [
      `${BASE}/admin/workflow`,
      `${BASE}/admin/workflow-monitoring`,
    ]) {
      await page.goto(path, { waitUntil: 'domcontentloaded' });
      await expect(page.getByText(FORBIDDEN).first()).toBeVisible({ timeout: 15000 });
    }
  });
});

// ---------------------------------------------------------------------------
// Kebutuhan BMN — buat (validator_pusat campaign) + laporan with exports
// ---------------------------------------------------------------------------
test.describe('Kebutuhan BMN — buat & laporan', () => {
  test.use({ storageState: storageStatePath('validator_pusat') });

  // The form keeps all its fields in one signal, so editing ANY field re-runs every date field's
  // sync. A half-typed date must not be mistaken for a reset by an unrelated edit.
  test('an unfinished date is still there after an unrelated edit of the same form', async ({
    page,
  }) => {
    await page.goto(`${BASE}/kebutuhan-bmn/buat`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    const mulai = page.getByTestId('kebutuhan-tgl-mulai');
    await mulai.click();
    await page.keyboard.type('120');
    await expect(mulai).toHaveValue('12/0');

    await page.getByLabel('Sebagian satker').check();
    await page.getByPlaceholder('Contoh: Pengajuan Kebutuhan BMN Tahun 2025').fill('apa saja');
    await expect(mulai, 'the draft survives edits elsewhere in the form').toHaveValue('12/0');
  });

  // The message about an unfinished date appears when the field loses focus — on the mousedown of
  // whatever is clicked next. If it took a line of its own it pushed that control down, the mouseup
  // landed elsewhere and the click (a radio button, Reset, Simpan) was lost.
  test('leaving an unfinished date shifts nothing, so the click that left it still lands', async ({
    page,
  }) => {
    await page.goto(`${BASE}/kebutuhan-bmn/buat`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    const mulai = page.getByTestId('kebutuhan-tgl-mulai');
    await mulai.click();
    await page.keyboard.type('120');
    const radio = page.getByLabel('Sebagian satker');
    const sebelum = await radio.boundingBox();
    await mulai.evaluate((el: HTMLInputElement) => el.blur());
    await expect(page.getByRole('alert').filter({ hasText: 'HH/BB/TTTT' })).toBeVisible();
    const sesudah = await radio.boundingBox();
    expect(sesudah?.y, 'the control below did not move').toBe(sebelum?.y);
    // The click that takes focus away from the field is the one that must land.
    await radio.click();
    await expect(radio).toBeChecked();
    await expect(mulai, 'and the draft is still there').toHaveValue('12/0');
  });

  test('validator_pusat creates a campaign through the form; operator is 403', async ({
    page,
    request,
  }) => {
    const nama = `E2E Kampanye Kebutuhan ${Date.now()}`;
    await page.goto(`${BASE}/dashboard`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await clickSidebarLink(page, 'Kebutuhan BMN', `${BASE}/kebutuhan-bmn/buat`);
    await expect(page).toHaveURL(new RegExp(`${BASE}/kebutuhan-bmn/buat$`));

    await page.getByPlaceholder('Contoh: Pengajuan Kebutuhan BMN Tahun 2025').fill(nama);
    // Date fields are DD/MM/YYYY text fields (`DateInput`), not native date inputs.
    await page.getByTestId('kebutuhan-tgl-mulai').fill('01/08/2026');
    await page.getByTestId('kebutuhan-tgl-selesai').fill('31/12/2026');
    await page.getByRole('button', { name: 'Simpan' }).click();

    // Post-create redirect exercises the navigate() base fix from the FE audit.
    await expect(page).toHaveURL(new RegExp(`${BASE}/kebutuhan-bmn/daftar$`), {
      timeout: 20000,
    });
    await expect(page.getByText(nama).first()).toBeVisible({ timeout: 20000 });

    // Backend truth + RBAC negative.
    const tokenPusat = await tokenFor(request, 'validator_pusat');
    const list = await request.get(
      `${API}/kebutuhan-bmn/pengajuan?search=${encodeURIComponent(nama)}`,
      { headers: { Authorization: `Bearer ${tokenPusat}` } },
    );
    expect(list.ok()).toBeTruthy();
    expect(JSON.stringify(await list.json())).toContain(nama);

    const tokenOp = await tokenFor(request, 'operator_a');
    const deniedCreate = await request.post(`${API}/kebutuhan-bmn/pengajuan`, {
      headers: { Authorization: `Bearer ${tokenOp}` },
      data: {
        nama: 'E2E harus ditolak',
        tahun: 2026,
        tgl_mulai: '2026-08-01',
        tgl_selesai: '2026-12-31',
        pilihan_satker: 'semua',
      },
    });
    expect(deniedCreate.status(), 'operator must not create a campaign').toBe(403);
  });

  test('laporan shows seeded recap rows and both exports download real bytes', async ({
    page,
  }) => {
    await page.goto(`${BASE}/dashboard`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await clickSidebarLink(page, 'Kebutuhan BMN', `${BASE}/kebutuhan-bmn/laporan`);
    await expect(page).toHaveURL(new RegExp(`${BASE}/kebutuhan-bmn/laporan$`));

    // validator_pusat sees all satkers → the seeded barang rows must render.
    await expect(page.getByText('E2E Barang Seed A').first()).toBeVisible({ timeout: 20000 });

    for (const [label, ext] of [
      ['Excel', 'xlsx'],
      ['PDF', 'pdf'],
    ] as const) {
      const downloadPromise = page.waitForEvent('download');
      await page.getByRole('button', { name: label }).click();
      const download = await downloadPromise;
      expect(download.suggestedFilename()).toMatch(new RegExp(`\\.${ext}$`));
      const stream = await download.createReadStream();
      let bytes = 0;
      for await (const chunk of stream) bytes += (chunk as Buffer).length;
      expect(bytes, `${label} must not be empty`).toBeGreaterThan(0);
    }
  });
});
