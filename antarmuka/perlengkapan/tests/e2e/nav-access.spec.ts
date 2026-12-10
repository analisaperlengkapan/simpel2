/**
 * Route-coverage / navigation reachability (#33 / F5-C). Replaces the deleted
 * legacy MOCK ui-*.spec.ts (dead `helpers/session.ts` token + stale pre-v2
 * routes) with a real-auth pass: every main feature-module route must mount the
 * authenticated app shell for an authorized user — catching unregistered routes,
 * WASM crashes, and auth/guard misconfig.
 *
 * Signal: `app_chrome.rs` renders a sticky <header> containing the SIMPEL logo link on every
 * authenticated route (the AuthenticatedLayout wrapper), so it's a stable,
 * data-independent reachability marker — no FE→BE call required. Deep per-feature
 * WORKFLOWS (create→submit→approve state machines, SK generation, exports) are the
 * @staging comprehensive pass (F5-C Layer-3 / F5-E), authored against live data.
 *
 * Reuses the per-role storageState from auth.setup.ts.
 */
import { test, expect } from '@playwright/test';
import { storageStatePath } from './helpers/real-auth';

const BASE = '/perlengkapan/simpel';

// Feature modules every authenticated user can open (role-gating, where it
// applies, renders inside the shell — it does not redirect away).
const CORE_ROUTES = [
  `${BASE}/dashboard`,
  `${BASE}/bank-aset/dashboard`,
  `${BASE}/bank-aset/daftar`,
  `${BASE}/kebutuhan-bmn/daftar`,
  `${BASE}/pakaian-dinas/pengajuan`,
  `${BASE}/pakaian-dinas/referensi-ukuran`,
  `${BASE}/pengelolaan/pemakaian`,
  `${BASE}/pengelolaan/penghapusan`,
  // Every authenticated user's own audit trail (server-scoped to the caller).
  `${BASE}/aktivitas`,
];

// Cross-satker / admin-leaning modules (assert reachability with the admin user).
const ADMIN_ROUTES = [
  `${BASE}/analitik/roadmap`,
  `${BASE}/notifikasi`,
  `${BASE}/admin/roles`,
  `${BASE}/admin/audit`,
  `${BASE}/admin/master`,
  `${BASE}/admin/templates`,
  `${BASE}/admin/status-sinkronisasi`,
];

const LOGIN = /login/i;
const FORBIDDEN = /Akses Ditolak/i;
const shell = (page: import('@playwright/test').Page) =>
  page.locator('header').getByTestId('logo-simpel');

test.describe('Route coverage — admin user reaches every module', () => {
  test.use({ storageState: storageStatePath('admin') });

  for (const route of [...CORE_ROUTES, ...ADMIN_ROUTES]) {
    test(`shell mounts at ${route}`, async ({ page }) => {
      await page.goto(route, { waitUntil: 'domcontentloaded' });
      await expect(shell(page), `app shell should mount on ${route}`).toBeVisible({
        timeout: 20000,
      });
      expect(LOGIN.test(page.url()), `must not redirect to login (${page.url()})`).toBeFalsy();
      await expect(
        page.getByText(FORBIDDEN),
        `admin must not be forbidden on ${route}`,
      ).toHaveCount(0);
    });
  }
});

test.describe('Route coverage — operator reaches the core modules', () => {
  test.use({ storageState: storageStatePath('operator_a') });

  for (const route of CORE_ROUTES) {
    test(`shell mounts at ${route}`, async ({ page }) => {
      await page.goto(route, { waitUntil: 'domcontentloaded' });
      await expect(shell(page), `app shell should mount on ${route}`).toBeVisible({
        timeout: 20000,
      });
      // authZ (role-gating) renders inside the shell; it must NOT bounce an
      // authenticated operator back to login.
      expect(LOGIN.test(page.url()), `must not redirect to login (${page.url()})`).toBeFalsy();
    });
  }
});

test.describe('Sidebar — the group of the current page is open, the current entry is marked', () => {
  test.use({ storageState: storageStatePath('operator_a') });

  // `data-active` follows the highlight; the router's `aria-current` only exists on an exact URL
  // match, so a detail page that belongs to "Daftar" has none.
  const aktif = (page: import('@playwright/test').Page) => page.locator('nav a[data-active="true"]');

  test('a deep link to a Kebutuhan BMN detail page opens that group with Daftar marked', async ({ page }) => {
    // The page may say "not found" for this id; the sidebar is drawn around it either way, and that
    // is what is asserted. (Detail, edit and satker pages are not under the Daftar URL.)
    await page.goto(`${BASE}/kebutuhan-bmn/detail/00000000-0000-0000-0000-000000000000`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await expect(aktif(page)).toHaveCount(1);
    await expect(aktif(page)).toHaveText(/Daftar/);
    await expect(aktif(page), 'its group is open, so the link is visible').toBeVisible();
  });

  test('collapse the group, press Back to a sibling entry: the group reopens on it', async ({ page }) => {
    await page.goto(`${BASE}/pakaian-dinas/pengajuan`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await page.locator('nav a[href$="/pakaian-dinas/laporan"]').click();
    await expect(page).toHaveURL(/pakaian-dinas\/laporan$/);

    // Collapse by hand, then go back to the other entry of the same group.
    await page.locator('nav button', { hasText: 'Pakaian Dinas' }).click();
    await expect(page.locator('nav a[href$="/pakaian-dinas/pengajuan"]')).toBeHidden();
    await page.goBack();
    await expect(page).toHaveURL(/pakaian-dinas\/pengajuan$/);
    const pengajuan = page.locator('nav a[href$="/pakaian-dinas/pengajuan"]');
    await expect(pengajuan, 'the new current entry is visible again').toBeVisible();
    await expect(pengajuan).toHaveAttribute('aria-current', 'page');
  });
});
