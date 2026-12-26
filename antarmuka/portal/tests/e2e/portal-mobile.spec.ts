/**
 * Portal — layar sempit (HP) dan menu aktif.
 *
 * WHAT THIS GUARDS (laporan penguji, 2026-12-14)
 *   1. Di HP, tombol "Kirim" milik CAPTCHA di halaman login keluar dari kartu: `<input class="flex-1">`
 *      punya lebar minimum bawaan, jadi baris flex melebar melewati layar 390 px (kanan 404 px).
 *   2. Di HP, drawer menu tetap terbuka setelah satu menu dipilih, menutupi layar yang sempit.
 *   3. Menu yang tampak aktif adalah menu halaman SEBELUMNYA: kelas "aktif" dihitung sekali saat
 *      render, padahal layout tetap terpasang antar-rute.
 *
 * Halaman login diuji tanpa masuk; sisanya memakai login nyata seperti spek portal lain.
 */
import { test, expect, type Page } from '@playwright/test';
import {
  OPERATOR_USER,
  PORTAL_URL,
  loginViaUi,
  setupAllProxies,
  skipUnlessCaptchaDebug,
} from './helpers/real-auth';

const HP = { width: 390, height: 780 };

/** Elemen yang kanannya melewati lebar layar, dan apakah halaman bergulir ke samping. */
const ukurLuapan = (page: Page) =>
  page.evaluate(() => {
    const lebar = document.documentElement.clientWidth;
    const melewati = [...document.querySelectorAll('main *, form *, button, input')]
      .filter((e) => {
        const r = e.getBoundingClientRect();
        return r.width > 0 && r.right > lebar + 1;
      })
      .slice(0, 6)
      .map((e) => `${e.tagName}.${String((e as HTMLElement).className).slice(0, 40)} kanan=${Math.round(e.getBoundingClientRect().right)}`);
    return { lebar, gulirSamping: document.documentElement.scrollWidth > lebar + 1, melewati };
  });

test.describe('portal login pada layar HP', () => {
  test.use({ viewport: HP });

  test('every control of the login card, the CAPTCHA submit button included, stays inside the screen', async ({ page }) => {
    await setupAllProxies(page);
    await page.goto(`${PORTAL_URL}/portal/login`, { waitUntil: 'domcontentloaded' });
    await expect(page.getByText('Masuk ke sistem')).toBeVisible({ timeout: 30000 });
    // Peramban yang mendukung passkey (origin aman: https atau localhost) menampilkan passkey dulu; kata sandi
    // dan CAPTCHA-nya baru terbuka lewat tautan ini. Di CI (http biasa) tautannya tidak ada.
    const kataSandi = page.getByText('Atau masuk dengan kata sandi');
    if (await kataSandi.isVisible()) await kataSandi.click();
    // Tantangan CAPTCHA memuat input jawaban dan tombol "Kirim".
    await expect(page.getByRole('button', { name: 'Kirim' })).toBeVisible({ timeout: 30000 });
    const u = await ukurLuapan(page);
    expect(u.melewati, `elemen di luar layar: ${u.melewati.join(' | ')}`).toEqual([]);
    expect(u.gulirSamping, 'tak ada gulir ke samping').toBe(false);
    const kirim = await page.getByRole('button', { name: 'Kirim' }).boundingBox();
    expect(kirim!.x + kirim!.width, 'tombol Kirim berakhir di dalam layar').toBeLessThanOrEqual(HP.width);
  });
});

test.describe('portal setelah masuk', () => {
  let getCaptchaAnswer: () => string | null;

  test.beforeEach(async ({ page }) => {
    ({ getCaptchaAnswer } = await setupAllProxies(page));
    await skipUnlessCaptchaDebug(page.request);
    await loginViaUi(page, OPERATOR_USER, getCaptchaAnswer);
  });

  test('on a phone the drawer closes once a menu is chosen', async ({ page }) => {
    await page.setViewportSize(HP);
    await page.goto(`${PORTAL_URL}/portal/dashboard`, { waitUntil: 'domcontentloaded' });
    // Bukan `button[aria-expanded]` pertama: lonceng notifikasi juga punya aria-expanded dan letaknya
    // lebih dulu di DOM, jadi klik itu membuka panel notifikasi yang lalu menutupi menu.
    const tombol = page.getByRole('button', { name: 'Buka menu navigasi' });
    await expect(tombol).toBeVisible({ timeout: 30000 });
    await tombol.click();
    await expect(tombol).toHaveAttribute('aria-expanded', 'true');

    // Pilih menu lain dari drawer.
    const tujuan = page.locator('nav .lg\\:hidden a[href="/portal/apps"]').first();
    await expect(tujuan).toBeVisible();
    await tujuan.click();
    await expect(page).toHaveURL(/\/portal\/apps/, { timeout: 15000 });
    await expect(tombol, 'drawer tertutup, tak menutupi layar').toHaveAttribute('aria-expanded', 'false', {
      timeout: 5000,
    });
  });

  test('the highlighted menu is the page that is open now, not the one before it', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(`${PORTAL_URL}/portal/dashboard`, { waitUntil: 'domcontentloaded' });
    const sidebar = page.locator('aside[aria-label="Menu portal"]');
    await expect(sidebar).toBeVisible({ timeout: 30000 });
    const aktif = () =>
      sidebar.locator('a').evaluateAll((els) =>
        els
          .filter((e) => (e as HTMLElement).dataset.active === 'true')
          .map((e) => (e as HTMLAnchorElement).getAttribute('href')),
      );
    await expect.poll(aktif, { timeout: 15000 }).toContain('/portal/dashboard');

    await sidebar.locator('a[href="/portal/apps"]').first().click();
    await expect(page).toHaveURL(/\/portal\/apps/, { timeout: 15000 });
    await expect.poll(aktif, { timeout: 15000 }).toContain('/portal/apps');
    expect(await aktif(), 'menu halaman sebelumnya tak lagi tampak aktif').not.toContain('/portal/dashboard');
  });
});
