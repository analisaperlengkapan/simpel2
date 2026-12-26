/**
 * The admin Audit Log page must show what the system audits.
 *
 * The page used to call `/admin/audit`, which read `workflow_transitions` JOIN
 * `workflow_instances` — two tables no code path ever INSERTs into — so it said
 * "Menampilkan 0 entri" in every environment while `perlengkapan.audit_log`
 * held every real event. Nothing failed: guards-rbac and nav-access only ask who
 * may OPEN the page (and the former even claimed the page "renders real data"),
 * so a page that was empty by construction stayed green.
 *
 * This spec files its own audited event through the API, then asserts the page
 * lists it, that every dropdown option is an option that really selects rows
 * (the old lists named `bank_aset`, `login`, ... that nothing ever logs), and
 * that the date filter filters (a bare `YYYY-MM-DD` was once ignored server-side
 * while the page claimed a range was applied).
 *
 * Self-contained: it creates its own ticket, so it does not depend on the order
 * other specs ran in.
 */
import { test, expect, type Page } from '@playwright/test';
import { storageStatePath, tokenFor, PERLENGKAPAN_API_URL } from './helpers/real-auth';

const BASE = '/perlengkapan/simpel';
const API = `${PERLENGKAPAN_API_URL}/api/v1/perlengkapan`;
const PAGE = `${BASE}/admin/audit`;

const total = (page: Page) => page.getByTestId('audit-total');
const rows = (page: Page) => page.getByTestId('audit-row');

/** Option values of a dropdown, minus the "Semua" (all) entry. */
async function optionsOf(page: Page, label: string): Promise<string[]> {
  // `evaluateAll` on a locator that matched nothing answers `[]`, which is also
  // what a dropdown with no options looks like — so insist the control exists,
  // or "the select was not found" reads as "the facets never arrived".
  const select = page.getByLabel(label, { exact: true });
  await expect(select, `no <select> named "${label}"`).toHaveCount(1);
  const values = await select
    .locator('option')
    .evaluateAll((os) => os.map((o) => (o as HTMLOptionElement).value));
  return values.filter((v) => v !== '');
}

/** Today as the BROWSER's calendar sees it — the zone the page builds day bounds in. */
async function browserDate(page: Page, plusDays = 0): Promise<string> {
  return page.evaluate((d) => {
    const t = new Date();
    t.setDate(t.getDate() + d);
    const p = (n: number) => String(n).padStart(2, '0');
    return `${t.getFullYear()}-${p(t.getMonth() + 1)}-${p(t.getDate())}`;
  }, plusDays);
}

/** The date fields are DD/MM/YYYY text fields (`DateInput`); the helpers here speak ISO. */
const dmy = (iso: string): string => iso.split('-').reverse().join('/');

test.describe('Admin audit log shows the real trail', () => {
  test.use({ storageState: storageStatePath('admin') });

  let subject: string;
  let ticketId: string;
  // The jenis this run creates for a role-carrying audit row. Left behind, staging keeps it forever and every
  // run's `E2E <token>` sorts before the seeded PDH in the jenis table (20 rows a page, ordered by name), which
  // is what pushed PDH to page 2 and rolled v0.1.7-rc5 back (#1294).
  let jenisId: string | undefined;

  test.beforeAll(async ({ request }) => {
    // Any audited action will do; a helpdesk ticket writes module=bantuan,
    // resource_type=tiket, action=create, message="subject=<subject>".
    subject = `E2E audit ${Date.now()}`;
    const token = await tokenFor(request, 'operator_b');
    const created = await request.post(`${API}/bantuan/tiket`, {
      headers: { Authorization: `Bearer ${token}` },
      data: { subject, description: 'Peristiwa untuk uji halaman audit.', priority: 'low' },
    });
    expect(created.ok(), await created.text()).toBeTruthy();
    ticketId = (await created.json()).data.id as string;
  });

  // Remove the jenis the role test created, whatever the tests did: a master row nobody needs, and the one row
  // this spec leaves that other specs notice. The audit rows stay — a trail is append-only, and the delete's own
  // message ("Menghapus jenis pakaian dinas") carries no token, so it cannot move a count this spec asserts on.
  // A failed cleanup is a warning, not a failure: the row is inert, and the next spec pages past it.
  test.afterAll(async ({ request }) => {
    if (!jenisId) return;
    const adminToken = await tokenFor(request, 'admin');
    const res = await request.delete(`${API}/pakaian-dinas/jenis/${jenisId}`, {
      headers: { Authorization: `Bearer ${adminToken}` },
    });
    if (!res.ok()) {
      console.warn(`[e2e] could not delete jenis ${jenisId}: ${res.status()} ${await res.text()}`);
    }
  });

  test('an audited event is listed, with who/what/which record', async ({ page }) => {
    await page.goto(PAGE, { waitUntil: 'domcontentloaded' });
    await expect(page.getByText('Aktivitas').first()).toBeVisible({ timeout: 20000 });

    // The headline defect: the count was 0 whatever had happened.
    await expect(total(page)).toHaveText(/^[1-9]\d*$/, { timeout: 20000 });

    // Find OUR event by its unique subject (free-text search = message ILIKE).
    await page.getByPlaceholder(/ringkasan/i).fill(subject);
    await page.getByRole('button', { name: 'Terapkan' }).click();
    const row = page.locator(`[data-testid="audit-row"][data-resource-id="${ticketId}"]`);
    await expect(row).toBeVisible({ timeout: 20000 });
    await expect(row).toHaveAttribute('data-module', 'bantuan');
    await expect(row).toHaveAttribute('data-entity', 'tiket');
    await expect(row).toHaveAttribute('data-action', 'create');
    await expect(row).toContainText('tiket.create');
    await expect(row).toContainText(subject);
    await expect(row).toContainText('Berhasil');
  });

  test('dropdowns offer exactly what the trail holds, and each option selects rows', async ({
    page,
  }) => {
    await page.goto(PAGE, { waitUntil: 'domcontentloaded' });
    await expect(total(page)).toHaveText(/^[1-9]\d*$/, { timeout: 20000 });

    // The vocabulary comes from the data: what we just wrote is offered …
    await expect.poll(() => optionsOf(page, 'Modul'), { timeout: 20000 }).toContain('bantuan');
    expect(await optionsOf(page, 'Jenis entitas')).toContain('tiket');
    expect(await optionsOf(page, 'Aksi')).toContain('create');
    // … and the values the old hand-written lists invented are not. `delete` is
    // NOT in this list: pakaian dinas now audits its deletes, so the trail can
    // legitimately hold that verb.
    for (const [label, invented] of [
      ['Jenis entitas', ['bank_aset', 'master_data', 'user', 'workflow']],
      ['Aksi', ['login', 'logout']],
    ] as const) {
      const offered = await optionsOf(page, label);
      for (const v of invented) {
        expect(offered, `${label} must not offer "${v}", nothing is logged under it`).not.toContain(v);
      }
    }

    // Each option, once chosen, narrows the table to rows that carry that value —
    // and to AT LEAST one row. `poll` waits out the previous answer, so stale rows
    // from the earlier filter read as "mixed" until the new answer lands, and an
    // option that matches nothing stays "empty" and fails.
    for (const [label, attr] of [
      ['Modul', 'data-module'],
      ['Jenis entitas', 'data-entity'],
      ['Aksi', 'data-action'],
    ] as const) {
      for (const value of await optionsOf(page, label)) {
        await page.getByLabel(label, { exact: true }).selectOption(value);
        await expect
          .poll(
            async () => {
              const seen = await rows(page).evaluateAll(
                (els, a) => els.map((e) => e.getAttribute(a)),
                attr,
              );
              if (seen.length === 0) return 'empty';
              return seen.every((s) => s === value) ? 'ok' : 'mixed';
            },
            { message: `${label}=${value} must list rows that all carry it`, timeout: 20000 },
          )
          .toBe('ok');
      }
      await page.getByLabel(label, { exact: true }).selectOption('');
    }
  });

  test('the date filter filters: a future day is empty, today holds our event', async ({
    page,
  }) => {
    await page.goto(PAGE, { waitUntil: 'domcontentloaded' });
    await expect(total(page)).toHaveText(/^[1-9]\d*$/, { timeout: 20000 });

    const today = await browserDate(page);
    const tomorrow = await browserDate(page, 1);

    // From tomorrow on: nothing has happened yet. (A bare date the server ignores
    // would leave the full list standing here.)
    await page.getByTestId('audit-dari').fill(dmy(tomorrow));
    await page.getByRole('button', { name: 'Terapkan' }).click();
    await expect(total(page)).toHaveText('0', { timeout: 20000 });
    await expect(page.getByText('Tidak ada aktivitas')).toBeVisible();

    // Today only: our event is inside the whole-day window.
    await page.getByTestId('audit-dari').fill(dmy(today));
    await page.getByTestId('audit-sampai').fill(dmy(today));
    await page.getByPlaceholder(/ringkasan/i).fill(subject);
    await page.getByRole('button', { name: 'Terapkan' }).click();
    await expect(
      page.locator(`[data-testid="audit-row"][data-resource-id="${ticketId}"]`),
    ).toBeVisible({ timeout: 20000 });

    // Reset puts everything back.
    await page.getByRole('button', { name: 'Reset' }).click();
    await expect(total(page)).toHaveText(/^[1-9]\d*$/, { timeout: 20000 });
  });

  // Editing the MIDDLE of a date used to regroup every digit and send the caret to the end, so
  // replacing the day of `15/08/2026` produced `20/82/0260`. Real keystrokes, not `fill`, because
  // `fill` writes the whole value and never exercises the caret.
  test('replacing a selected day or month with real keystrokes edits just that part', async ({
    page,
  }) => {
    await page.goto(PAGE, { waitUntil: 'domcontentloaded' });
    await expect(total(page)).toHaveText(/^[1-9]\d*$/, { timeout: 20000 });
    const dari = page.getByTestId('audit-dari');
    await dari.fill('15/08/2026');

    await dari.evaluate((el: HTMLInputElement) => el.setSelectionRange(0, 2));
    await page.keyboard.type('20');
    await expect(dari, 'the day was replaced, the month and year untouched').toHaveValue('20/08/2026');

    await dari.evaluate((el: HTMLInputElement) => el.setSelectionRange(3, 5));
    await page.keyboard.type('11');
    await expect(dari).toHaveValue('20/11/2026');
    expect(await dari.evaluate((el: HTMLInputElement) => el.validity.valid)).toBe(true);

    // Typing a date from nothing still works as before.
    await dari.fill('');
    await page.keyboard.type('01122026');
    await expect(dari).toHaveValue('01/12/2026');
  });

  // Backspace right after a slash used to put the slash straight back and leave the caret after
  // it, so repeated presses never reached the digit before. Real key presses, both separators.
  test('Backspace crosses the separators instead of stalling on them', async ({ page }) => {
    await page.goto(PAGE, { waitUntil: 'domcontentloaded' });
    await expect(total(page)).toHaveText(/^[1-9]\d*$/, { timeout: 20000 });
    const dari = page.getByTestId('audit-dari');

    await dari.fill('15/08/2026');
    await dari.evaluate((el: HTMLInputElement) => el.setSelectionRange(3, 3));
    await page.keyboard.press('Backspace');
    await expect(dari, 'the 5 before the first slash is deleted, the slash stays').toHaveValue('1/08/2026');
    expect(await dari.evaluate((el: HTMLInputElement) => el.selectionStart)).toBe(1);
    await page.keyboard.press('Backspace');
    await expect(dari, 'a second press keeps going').toHaveValue('/08/2026');

    await dari.fill('15/08/2026');
    await dari.evaluate((el: HTMLInputElement) => el.setSelectionRange(6, 6));
    await page.keyboard.press('Backspace');
    await expect(dari, 'the 8 before the second slash').toHaveValue('15/0/2026');
  });

  // The same text and caret result from Backspace after a slash, Delete before it, and deleting a
  // selected slash; only the key says which digit (if any) the person meant. Delete used to be
  // taken for Backspace and erased the digit on its LEFT, which was never touched.
  test('Delete before a slash never takes the digit on its left', async ({ page }) => {
    await page.goto(PAGE, { waitUntil: 'domcontentloaded' });
    await expect(total(page)).toHaveText(/^[1-9]\d*$/, { timeout: 20000 });
    const dari = page.getByTestId('audit-dari');
    const kursor = () => dari.evaluate((el: HTMLInputElement) => el.selectionStart);

    await dari.fill('15/08/2026');
    await dari.evaluate((el: HTMLInputElement) => el.setSelectionRange(2, 2));
    await page.keyboard.press('Delete');
    await expect(dari, 'the 5 stays; the digit AFTER the slash goes').toHaveValue('15/8/2026');
    expect(await kursor(), 'the caret has not moved').toBe(2);
    await page.keyboard.press('Delete');
    await expect(dari, 'pressed again it keeps going to the right').toHaveValue('15//2026');
    await page.keyboard.press('Delete');
    await expect(dari, 'nothing after the slash: it is stepped over, no digit is lost').toHaveValue('15//2026');
    expect(await kursor()).toBe(3);

    // Over the second slash.
    await dari.fill('15/08/2026');
    await dari.evaluate((el: HTMLInputElement) => el.setSelectionRange(5, 5));
    await page.keyboard.press('Delete');
    await expect(dari, 'the 8 stays').toHaveValue('15/08/026');

    // A selected slash, deleted by either key, changes nothing.
    for (const tecan of ['Backspace', 'Delete']) {
      await dari.fill('15/08/2026');
      await dari.evaluate((el: HTMLInputElement) => el.setSelectionRange(2, 3));
      await page.keyboard.press(tecan);
      await expect(dari, `selected slash + ${tecan}`).toHaveValue('15/08/2026');
    }
  });

  // Choosing a facet fetches immediately. On page 2, a role with fewer than a
  // page of matches used to be requested against page 2: the server counted the
  // matches but returned no rows, and the empty table hid the pager.
  //
  // Everything this test counts is rows it wrote itself, found by one token in their text. It used to look for a
  // role with fewer than a page of rows in the WHOLE trail: true on CI's empty database, false on staging, whose
  // trail only grows (v0.1.6-rc5 failed there with `system` at 26 rows, the smallest role). The e2e seed now starts
  // CI with more than a page of rows for every role (seed-perlengkapan-workflow.sql section 11), so a version that
  // leans on the trail being short fails in CI too.
  test('choosing a role on page 2 returns to page 1 with the matching rows', async ({
    page,
    request,
  }) => {
    const operatorToken = await tokenFor(request, 'operator_b');
    const adminToken = await tokenFor(request, 'admin');
    // One word (the search matches each typed word), unique to this run.
    const token = `hlmperan${Date.now()}`;
    const milik = (filter = '') =>
      request.get(`${API}/audit?q=${token}&per_page=1${filter}`, {
        headers: { Authorization: `Bearer ${adminToken}` },
      });

    // 26 ticket creations (more than one page of 25) ...
    const tickets = await Promise.all(
      Array.from({ length: 26 }, (_, i) =>
        request.post(`${API}/bantuan/tiket`, {
          headers: { Authorization: `Bearer ${operatorToken}` },
          data: {
            subject: `E2E ${token} ${i}`,
            description: 'Baris untuk mengisi halaman kedua audit.',
            priority: 'low',
          },
        }),
      ),
    );
    for (const res of tickets) expect(res.ok(), await res.text()).toBeTruthy();

    // ... and one row that certainly names its role: an administrator creating a type of Pakaian Dinas (ticket
    // audits may carry no role). Its message holds the name, so the same token finds it.
    const jenis = await request.post(`${API}/pakaian-dinas/jenis`, {
      headers: { Authorization: `Bearer ${adminToken}` },
      data: { nama: `E2E ${token}`, is_active: true },
    });
    expect(jenis.ok(), await jenis.text()).toBeTruthy();
    jenisId = (await jenis.json()).data.id as string;

    // Ticket audits are dispatched asynchronously; wait until all 27 of ours are in the trail.
    let ours = 0;
    await expect
      .poll(
        async () => {
          ours = (await (await milik()).json()).total as number;
          return ours;
        },
        { timeout: 20000 },
      )
      .toBeGreaterThanOrEqual(27);

    // The role to choose: the least-used one AMONG OUR ROWS, which is at most the administrator's single row.
    const facetRes = await request.get(`${API}/audit/facets`, {
      headers: { Authorization: `Bearer ${adminToken}` },
    });
    expect(facetRes.ok(), await facetRes.text()).toBeTruthy();
    // The server wraps its answer in { success, data, message }: the lists are under `data`.
    const roles = ((await facetRes.json()).data?.roles ?? []) as string[];
    expect(roles.length, 'the trail lists at least one role').toBeGreaterThan(0);
    const hitungan: { role: string; total: number }[] = [];
    for (const role of roles) {
      const res = await milik(`&actor_role=${encodeURIComponent(role)}`);
      expect(res.ok(), await res.text()).toBeTruthy();
      hitungan.push({ role, total: (await res.json()).total as number });
    }
    const terkecil = hitungan.filter((h) => h.total > 0).sort((x, y) => x.total - y.total)[0];
    expect(
      terkecil && terkecil.total < 25,
      `one of our rows must carry a role that fewer than a page of them carry; counts: ${JSON.stringify(hitungan)}`,
    ).toBeTruthy();

    // Our rows on the page: more than one page of them.
    await page.goto(PAGE, { waitUntil: 'domcontentloaded' });
    await expect(total(page)).toHaveText(/^[1-9]\d*$/, { timeout: 20000 });
    await page.getByPlaceholder(/ringkasan/i).fill(token);
    await page.getByRole('button', { name: 'Terapkan' }).click();
    await expect(total(page)).toHaveText(String(ours), { timeout: 20000 });
    await expect(
      page.getByLabel('Peran', { exact: true }).locator(`option[value="${terkecil.role}"]`),
    ).toHaveCount(1, { timeout: 20000 });
    await page.getByRole('button', { name: 'Selanjutnya' }).click();
    await expect(page.getByText(/Halaman\s*2\s*dari/)).toBeVisible();

    await page.getByLabel('Peran', { exact: true }).selectOption(terkecil.role);

    // Back on page 1 of the filtered trail, with ALL of that role's rows on it (the old behaviour asked
    // page 2 of a one-page result: the count was right and the table was empty).
    await expect(page.getByText(/Halaman\s*1\s*dari/)).toBeVisible({ timeout: 20000 });
    await expect(total(page)).toHaveText(String(terkecil.total), { timeout: 20000 });
    await expect(rows(page)).toHaveCount(terkecil.total, { timeout: 20000 });
  });

  // An unfinished date reports "no date" to the page; Reset must clear the draft too, or the
  // field stays invalid and the browser blocks the next "Terapkan".
  test('Reset clears a half-typed date and the filter can be applied again', async ({ page }) => {
    await page.goto(PAGE, { waitUntil: 'domcontentloaded' });
    await expect(total(page)).toHaveText(/^[1-9]\d*$/, { timeout: 20000 });
    const dari = page.getByTestId('audit-dari');
    await dari.click();
    await page.keyboard.type('120');
    await expect(dari).toHaveValue('12/0');
    expect(await dari.evaluate((el: HTMLInputElement) => el.validity.valid)).toBe(false);

    await page.getByRole('button', { name: 'Reset' }).click();
    await expect(dari, 'the draft is gone').toHaveValue('');
    expect(await dari.evaluate((el: HTMLInputElement) => el.validity.valid)).toBe(true);
    await page.getByRole('button', { name: 'Terapkan' }).click();
    await expect(total(page)).toHaveText(/^[1-9]\d*$/, { timeout: 20000 });
  });
});
