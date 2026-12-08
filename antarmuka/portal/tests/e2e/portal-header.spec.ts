/**
 * Portal — the header.
 *
 * Real auth (UI login, real captcha), like portal-core-workflow.
 *
 * WHAT THIS GUARDS
 *   The header is 64 px tall and its content must not wrap. Under 1280 px the old header sat inside a
 *   `container` that shrank to 1024 px, which squeezed the title, the links, the search box and the
 *   user card into one row: "Portal SIMPEL" and the user's name wrapped to two and three lines and
 *   spilled out above and below the bar, from 1024 up to 1279 px (a 1838 px screenshot at 145% zoom is
 *   1268 px wide). Nothing in CI looked at the header at any width.
 *
 *   The logo is a picture from an address that can be wrong (the Custom Branding editor takes any URL).
 *   A picture that fails to load used to show its alt text, cut off in the middle of the bar. And the
 *   storage hook wrote the default logo into localStorage on the first visit, so anyone who had opened
 *   the portal on v0.1.1 kept the old logo address for good and never saw the SIMPEL v2 logo.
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
const LOGO_LAMA = '/portal/assets/kejaksaan-logo.png';

/** Header measurements, taken inside the page. */
const ukurHeader = (page: Page) =>
  page.evaluate(() => {
    const nav = document.querySelector('nav')!;
    const bar = (nav.querySelector('.h-16') as HTMLElement) || (nav as HTMLElement);
    const rb = bar.getBoundingClientRect();
    const meluap = [...bar.querySelectorAll('h1,p,span,a,button')]
      .filter((e) => {
        const r = e.getBoundingClientRect();
        return r.width > 0 && (r.bottom > rb.bottom + 1 || r.top < rb.top - 1);
      })
      .map((e) => (e.textContent || '').trim().slice(0, 20))
      .filter(Boolean);
    const h1 = nav.querySelector('h1');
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
    test(`the header keeps its content inside its 64 px bar at ${lebar} px wide`, async ({ page }) => {
      await page.setViewportSize({ width: lebar, height: 800 });
      await page.goto(`${PORTAL_URL}/portal/dashboard`, { waitUntil: 'domcontentloaded' });
      await expect(page.locator('nav h1')).toBeVisible({ timeout: 30000 });
      await expect(page.locator('nav h1')).toHaveText(/Portal SIMPEL/);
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

  test('a logo address that fails to load is replaced by the initial-letter badge, not by raw alt text', async ({ page }) => {
    await page.evaluate(
      ([kunci]) => {
        localStorage.setItem(
          kunci,
          JSON.stringify({
            unit_name: 'Kejaksaan Agung RI',
            logo_url: '/portal/assets/tidak-ada.png',
            logo_dark_url: '/portal/assets/tidak-ada.png',
            primary_color: '#DC2626',
            secondary_color: '#1E40AF',
            accent_color: '#F59E0B',
            tagline: null,
          }),
        );
      },
      [KUNCI_BRANDING],
    );
    await page.goto(`${PORTAL_URL}/portal/dashboard`, { waitUntil: 'domcontentloaded' });
    await expect(page.locator('nav h1')).toBeVisible({ timeout: 30000 });
    await expect(page.locator('nav a[href="/portal"] div.bg-primary'), 'the badge replaces the picture').toHaveText('K', {
      timeout: 15000,
    });
    await expect(page.locator('nav a[href="/portal"] img'), 'no broken picture is left').toHaveCount(0);
    const ukuran = await ukurHeader(page);
    expect(ukuran.meluap).toEqual([]);
  });

  // The editor takes a separate address for each theme, and BOTH pictures are loaded (CSS only hides the
  // unused one), so a broken dark address raises its error while the light theme is on screen. The first
  // version recorded the failed PAIR and replaced both pictures, taking the working light logo with it
  // (review of #1204). The light address here is a real file that is not the bundled light default, so
  // the dark navbar surface honours it in the light theme.
  test('a broken address for one theme leaves the working logo of the other theme alone', async ({ page }) => {
    await page.evaluate(
      ([kunci]) => {
        localStorage.setItem(
          kunci,
          JSON.stringify({
            unit_name: 'Kejaksaan Agung RI',
            logo_url: '/portal/assets/simpel-logo-kecil.png',
            logo_dark_url: '/portal/assets/tidak-ada.png',
            primary_color: '#DC2626',
            secondary_color: '#1E40AF',
            accent_color: '#F59E0B',
            tagline: null,
          }),
        );
      },
      [KUNCI_BRANDING],
    );
    await page.goto(`${PORTAL_URL}/portal/dashboard`, { waitUntil: 'domcontentloaded' });
    await expect(page.locator('nav h1')).toBeVisible({ timeout: 30000 });
    const gambar = page.locator('nav a[href="/portal"] [data-testid="logo-gambar"]');
    const huruf = page.locator('nav a[href="/portal"] [data-testid="logo-huruf"]');
    // The broken dark address has raised its error and been replaced by the badge of the dark side...
    await expect(huruf).toHaveCount(1, { timeout: 15000 });
    // ...in the light theme the working light logo is what is on screen, and the badge is not.
    await page.evaluate(() => document.documentElement.classList.remove('dark'));
    await expect(gambar).toHaveAttribute('src', /simpel-logo-kecil\.png$/);
    await expect(gambar, 'the light logo survives its neighbour failing').toBeVisible();
    await expect(huruf, 'the dark side badge stays hidden in the light theme').toBeHidden();
    // In the dark theme it is the other way round.
    await page.evaluate(() => document.documentElement.classList.add('dark'));
    await expect(huruf).toBeVisible();
    await expect(huruf).toHaveText('K');
    await expect(gambar).toBeHidden();
  });

  test('the old bundled logo stored by an earlier version becomes the SIMPEL v2 logo', async ({ page }) => {
    await page.evaluate(
      ([kunci, lama]) => {
        localStorage.setItem(
          kunci,
          JSON.stringify({
            unit_name: 'Kejaksaan Agung RI',
            logo_url: lama,
            logo_dark_url: lama,
            primary_color: '#DC2626',
            secondary_color: '#1E40AF',
            accent_color: '#F59E0B',
            tagline: 'Sistem Informasi Manajemen Pengelolaan BMN',
          }),
        );
      },
      [KUNCI_BRANDING, LOGO_LAMA],
    );
    await page.goto(`${PORTAL_URL}/portal/dashboard`, { waitUntil: 'domcontentloaded' });
    const gambar = page.locator('nav a[href="/portal"] img').first();
    await expect(gambar).toHaveAttribute('src', /simpel-logo-kecil\.png$/, { timeout: 15000 });
    await expect
      .poll(() => page.evaluate((k) => localStorage.getItem(k), KUNCI_BRANDING), { timeout: 15000 })
      .not.toContain('kejaksaan-logo.png');
  });
});
