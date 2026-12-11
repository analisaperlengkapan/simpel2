/**
 * The feature matrix is data on the server, so the browser cannot know what a
 * non-administrator may open until `GET /authz/features` has answered. The code
 * default for such a role is "nothing", which is NOT the same as "refused":
 * a page the role is granted must never flash "Akses Ditolak" while the answer
 * is on its way, and when the answer never comes the gate must refuse (fail
 * closed) rather than wait forever.
 *
 * Real auth, per-role storageState (operator_a holds the Pakaian Dinas grant
 * from the V027 seed plus the E2E-only business role).
 */
import { test, expect } from '@playwright/test';
import { storageStatePath } from './helpers/real-auth';

const BASE = '/perlengkapan/simpel';
const GATED = `${BASE}/pakaian-dinas/pengajuan`;
const FITUR = '**/authz/features*';
const FORBIDDEN = /Akses Ditolak/i;

test.use({ storageState: storageStatePath('operator_a') });

test.describe('Feature gate — waits for the grants before it decides', () => {
  test('a granted page shows a loading panel, never "Akses Ditolak", while the grants are in flight', async ({
    page,
  }) => {
    // Hold the answer back long enough to observe the waiting state.
    await page.route(FITUR, async (route) => {
      await new Promise((resolve) => setTimeout(resolve, 2500));
      await route.continue();
    });

    await page.goto(GATED, { waitUntil: 'domcontentloaded' });
    await expect(page.getByTestId('fitur-memuat'), 'waiting for the grants').toBeVisible({
      timeout: 20000,
    });
    await expect(page.getByText(FORBIDDEN), 'a granted page is not refused while waiting').toHaveCount(0);

    // The answer arrives: the panel goes, the page opens, and it was never refused on the way.
    await expect(page.getByTestId('fitur-memuat')).toHaveCount(0, { timeout: 20000 });
    await expect(page.getByText(FORBIDDEN)).toHaveCount(0);
    expect(page.url()).toContain('/pakaian-dinas/pengajuan');
  });

  test('when the grants cannot be loaded the gated page is refused, not left waiting', async ({ page }) => {
    await page.route(FITUR, (route) => route.abort('failed'));

    await page.goto(GATED, { waitUntil: 'domcontentloaded' });
    await expect(page.getByText(FORBIDDEN), 'fail closed once the request has failed').toBeVisible({
      timeout: 20000,
    });
    await expect(page.getByTestId('fitur-memuat')).toHaveCount(0);
  });

  test('a page that is always reachable never waits', async ({ page }) => {
    await page.route(FITUR, async (route) => {
      await new Promise((resolve) => setTimeout(resolve, 2500));
      await route.continue();
    });
    await page.goto(`${BASE}/dashboard`, { waitUntil: 'domcontentloaded' });
    await expect(page.locator('header').getByTestId('logo-simpel')).toBeVisible({ timeout: 20000 });
    await expect(page.getByTestId('fitur-memuat')).toHaveCount(0);
    await expect(page.getByText(FORBIDDEN)).toHaveCount(0);
  });
});
