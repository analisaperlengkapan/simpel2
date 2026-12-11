/**
 * Portal — the login page looks the same in the light and the dark theme.
 *
 * The page has to stay exactly as designed whatever theme the user chose elsewhere: the card, the
 * fields and the CAPTCHA frame carry `dark:` classes, so the page pins `<html>` to the light theme
 * while it is mounted. The user's stored choice is not touched.
 *
 * No login: the page is public. The captcha request may fail without a backend; the frame around it
 * is still on the page and is what is measured.
 */
import { test, expect, type Page } from '@playwright/test';
import { PORTAL_URL } from './helpers/real-auth';

const KUNCI_TEMA = 'simpelv2_theme';

const kecerahan = (css: string): number => {
  const p = (css.match(/[\d.]+/g) || []).map(Number);
  if (p.length < 3 || (p.length > 3 && p[3] === 0)) return 0;
  return 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2];
};

/** Open the login page as someone whose last session left `<html>` in the given theme. */
async function bukaMasuk(page: Page, tema: 'light' | 'dark') {
  await page.addInitScript(
    ([kunci, mode]) => {
      localStorage.setItem(kunci, mode);
      // `<html>` belum ada saat skrip ini jalan; pasang tema begitu dokumen diurai, sebelum wasm memasang halaman.
      const pasang = () => {
        const html = document.documentElement;
        html.classList.remove('light', 'dark');
        html.classList.add(mode);
        html.setAttribute('data-theme', mode);
      };
      if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', pasang);
      else pasang();
    },
    [KUNCI_TEMA, tema],
  );
  await page.goto(`${PORTAL_URL}/portal/login`, { waitUntil: 'domcontentloaded' });
  await expect(page.getByRole('heading', { name: 'Masuk ke Sistem' })).toBeVisible({ timeout: 30_000 });
}

test.describe('Portal — halaman masuk tak berubah mengikuti tema', () => {
  for (const tema of ['light', 'dark'] as const) {
    test(`kartu masuk tetap terang dan teksnya gelap (tema tersimpan ${tema})`, async ({ page }) => {
      await bukaMasuk(page, tema);
      const kartu = page.getByRole('heading', { name: 'Masuk ke Sistem' }).locator('xpath=..');
      const latar = kecerahan(await kartu.evaluate((e) => getComputedStyle(e).backgroundColor));
      expect(latar, 'kartu berlatar terang').toBeGreaterThan(240);
      const judul = kecerahan(
        await page.getByRole('heading', { name: 'Masuk ke Sistem' }).evaluate((e) => getComputedStyle(e).color),
      );
      expect(judul, 'judul kartu gelap di atas kartu terang').toBeLessThan(100);
      // Seluruh halaman terkunci terang: tak ada kelas `dark` yang tersisa untuk kelas `dark:` mana pun.
      expect(await page.evaluate(() => document.documentElement.classList.contains('dark'))).toBe(false);
      // Judul besar di atas latar navy terang di kedua tema.
      const h1 = kecerahan(await page.locator('h1').first().evaluate((e) => getComputedStyle(e).color));
      expect(h1, 'judul halaman terang di atas navy').toBeGreaterThan(200);
    });

    test(`pilihan tema pengguna tidak diubah oleh halaman masuk (tema tersimpan ${tema})`, async ({ page }) => {
      await bukaMasuk(page, tema);
      expect(await page.evaluate((k) => localStorage.getItem(k), KUNCI_TEMA)).toBe(tema);
    });
  }
});
