/**
 * Portal — the header.
 *
 * Real auth (UI login, real captcha), like portal-core-workflow.
 *
 * WHAT THIS GUARDS
 *   The header is 56 px tall and its content must not wrap. Under 1280 px the old header sat inside a
 *   `container` that shrank to 1024 px, which squeezed the title, the links, the search box and the
 *   user card into one row: "Portal SIMPEL" and the user's name wrapped to two and three lines and
 *   spilled out above and below the bar, from 1024 up to 1279 px (a 1838 px screenshot at 145% zoom is
 *   1268 px wide). Nothing in CI looked at the header at any width.
 *
 *   The logo is a fixed file, one per theme. It used to come from an address stored by the Custom
 *   Branding editor (since removed): a wrong address showed its alt text, cut off in the middle of the
 *   bar, and an address stored by an old version kept the old logo for good. A stored address is still
 *   in some browsers, so it must stay without effect.
 */
import { test, expect, type Page } from '@playwright/test';
import {
  OPERATOR_USER,
  PORTAL_URL,
  loginViaUi,
  setupAllProxies,
  skipUnlessCaptchaDebug,
} from './helpers/real-auth';

const KUNCI_BRANDING = 'simpelv2_branding_portal';

/** Header measurements, taken inside the page. */
const ukurHeader = (page: Page) =>
  page.evaluate(() => {
    const nav = document.querySelector('nav')!;
    const bar = (nav.querySelector('.h-14') as HTMLElement) || (nav as HTMLElement);
    const rb = bar.getBoundingClientRect();
    const meluap = [...bar.querySelectorAll('h1,p,span,a,button')]
      .filter((e) => {
        const r = e.getBoundingClientRect();
        return r.width > 0 && (r.bottom > rb.bottom + 1 || r.top < rb.top - 1);
      })
      .map((e) => (e.textContent || '').trim().slice(0, 20))
      .filter(Boolean);
    const h1 = nav.querySelector('[data-testid="nama-aplikasi"]');
    const logo = nav.querySelector('a[href="/portal"]');
    const cari = nav.querySelector('input');
    const nama = nav.querySelector('p.truncate');
    return {
      // Tepi kiri isi header: harus sejajar dengan tepi halaman (padding), bukan terdorong ke tengah.
      kiri: logo ? Math.round(logo.getBoundingClientRect().left) : -1,
      lebarCari: cari ? Math.round(cari.getBoundingClientRect().width) : 0,
      namaTampak: !!nama && nama.getBoundingClientRect().width > 0,
      tinggi: Math.round(rb.height),
      meluap: [...new Set(meluap)],
      judulTinggi: h1 ? Math.round(h1.getBoundingClientRect().height) : 0,
      gulirSamping: document.documentElement.scrollWidth > window.innerWidth + 1,
    };
  });

test.describe('Portal — header', () => {
  let getCaptchaAnswer: () => string | null;

  test.beforeEach(async ({ page }) => {
    ({ getCaptchaAnswer } = await setupAllProxies(page));
    await skipUnlessCaptchaDebug(page.request);
    await masuk(page);
  });

  async function masuk(page: Page) {
    await loginViaUi(page, OPERATOR_USER, getCaptchaAnswer);
  }

  // 1024-1279 is where it broke; 1280 and up is where it already held, so a fix that only moved the
  // problem would show here too.
  for (const lebar of [1024, 1100, 1200, 1268, 1280, 1440, 1920]) {
    test(`the header keeps its content inside its 56 px bar at ${lebar} px wide`, async ({ page }) => {
      await page.setViewportSize({ width: lebar, height: 800 });
      await page.goto(`${PORTAL_URL}/portal/dashboard`, { waitUntil: 'domcontentloaded' });
      await expect(page.locator('nav [data-testid="nama-aplikasi"]')).toBeVisible({ timeout: 30000 });
      await expect(page.locator('nav [data-testid="nama-aplikasi"]')).toHaveText(/^Portal$/);
      const ukuran = await ukurHeader(page);
      expect(ukuran.meluap, `elements outside the bar: ${ukuran.meluap.join(' | ')}`).toEqual([]);
      expect(ukuran.judulTinggi, 'the title is one line').toBeLessThanOrEqual(30);
      expect(ukuran.gulirSamping, 'no sideways scroll').toBe(false);
      // Sejajar dengan halaman: dalam `container` isi header mulai di (lebar - 1024..1280)/2 + 16, yaitu 96 px
      // pada 1440 dan 336 px pada 1920, sementara sidebar dan isi halaman mulai di tepi.
      expect(ukuran.kiri, 'the header content starts at the page edge, in line with the sidebar').toBeLessThanOrEqual(32);
      // Kolom cari tetap bisa dipakai (nama pengguna yang selalu tampil menyempitkannya sampai tak terbaca).
      expect(ukuran.lebarCari, 'the search box stays usable').toBeGreaterThanOrEqual(100);
      // Di bawah 1280 px kartu pengguna hanya avatar (nama ada di tooltip); dari 1280 px nama tampil lengkap.
      expect(ukuran.namaTampak, lebar >= 1280 ? 'the name shows from 1280 px' : 'the name is in the tooltip below 1280 px').toBe(lebar >= 1280);
    });
  }

  test('the header shows the SIMPEL v2 logo, a fixed file, and the word Portal, never an initial-letter badge', async ({ page }) => {
    // An address stored by the old Custom Branding editor (even a broken one) must not decide the logo.
    await page.evaluate(
      ([kunci]) => {
        localStorage.setItem(
          kunci,
          JSON.stringify({
            unit_name: 'Kejaksaan Agung RI',
            logo_url: '/portal/assets/tidak-ada.png',
            logo_dark_url: '/portal/assets/tidak-ada.png',
            accent_color: '#F59E0B',
            tagline: null,
          }),
        );
      },
      [KUNCI_BRANDING],
    );
    await page.goto(`${PORTAL_URL}/portal/dashboard`, { waitUntil: 'domcontentloaded' });
    await expect(page.locator('nav [data-testid="nama-aplikasi"]')).toBeVisible({ timeout: 30000 });
    await expect(page.locator('nav [data-testid="nama-aplikasi"]')).toHaveText(/^Portal$/);
    const gambar = page.locator('nav a[href="/portal"] [data-testid="logo-gambar"]');
    await expect(gambar).toHaveAttribute('src', /simpel-logo-kecil-terang\.png$/);
    await expect(gambar).toBeVisible();
    // The picture really loaded (a 404 would leave a zero natural width) and the old "K" badge is gone.
    await expect
      .poll(() => gambar.evaluate((el) => (el as HTMLImageElement).naturalWidth), { timeout: 15000 })
      .toBeGreaterThan(0);
    await expect(page.locator('nav [data-testid="logo-huruf"]')).toHaveCount(0);
    await expect(page.locator('nav')).not.toContainText('Kejaksaan Agung RI');
  });
});
