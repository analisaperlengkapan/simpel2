/**
 * Tema terang/gelap — tombol di header, tema yang diingat, dan bahwa tema terang benar-benar terbaca.
 *
 * Keadaan awal terang (aplikasi lahir terang; sistem operasi yang gelap tidak boleh mengubahnya).
 * SELURUH tampilan berganti bersama: header, menu kiri, area konten, footer, halaman masuk, dan
 * logonya (satu berkas per tema).
 *
 * Real-auth stack required. Memakai storageState dari project `setup`.
 */
import { test, expect, type Page } from '@playwright/test';
import { teksTakTerbaca } from './helpers/kontras';

// Tanpa garis miring penutup: gerbang cakupan rute memakai SATU peta konstanta untuk seluruh spek, jadi
// nilai `BASE` yang berbeda di berkas ini menimpa yang dipakai spek lain dan merusak cakupan mereka.
const BASE = '/perlengkapan/simpel';
const KUNCI = 'simpelv2_theme';

/** Kecerahan 0..255 dari string `rgb(r, g, b)`; transparan dihitung gelap. */
const kecerahan = (css: string): number => {
  const p = (css.match(/[\d.]+/g) || []).map(Number);
  if (p.length < 3 || (p.length > 3 && p[3] === 0)) return 0;
  return 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2];
};

const tema = (page: Page) => page.locator('html').getAttribute('data-theme');
const latarBody = (page: Page) => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
/** Alamat gambar yang TERLIHAT dengan test id ini (tema memilih salah satu dari dua gambar). */
const logoTerlihat = (page: Page, testid: string) =>
  page.evaluate((id) => {
    const img = [...document.querySelectorAll<HTMLImageElement>(`[data-testid="${id}"]`)].find((e) => {
      const r = e.getBoundingClientRect();
      return r.width > 0 && r.height > 0 && getComputedStyle(e).display !== 'none';
    });
    return img?.getAttribute('src') ?? '';
  }, testid);
/** Berapa gambar dengan test id ini yang TERLIHAT: tepat satu per tema (yang lain tersembunyi). */
const jumlahLogoTerlihat = (page: Page, testid: string) =>
  page.evaluate((id) => {
    return [...document.querySelectorAll<HTMLImageElement>(`[data-testid="${id}"]`)].filter((e) => {
      const r = e.getBoundingClientRect();
      return r.width > 0 && r.height > 0 && getComputedStyle(e).display !== 'none';
    }).length;
  }, testid);
/**
 * Warna latar yang tampil: `background-color` bila buram, kalau tidak warna pertama gradiennya.
 * Menu kiri berlatar GRADIEN (`background-image`), sehingga `background-color`-nya transparan: dibaca
 * apa adanya ia selalu "gelap" dan pemeriksaan tema terang gagal (CI #1195), sedangkan pemeriksaan
 * tema gelap lolos tanpa mengukur apa pun.
 */
const latarEfektif = (page: Page, selektor: string) =>
  page.locator(selektor).first().evaluate((e) => {
    const cs = getComputedStyle(e);
    const warna = cs.backgroundColor;
    if (!/rgba\([^)]*,\s*0\)$/.test(warna) && warna !== 'transparent') return warna;
    return cs.backgroundImage.match(/rgba?\([^)]*\)/)?.[0] ?? warna;
  });
const latar = (page: Page, selektor: string) =>
  page.locator(selektor).first().evaluate((e) => getComputedStyle(e).backgroundColor);

async function buka(page: Page, path: string, tersimpan?: 'light' | 'dark') {
  if (tersimpan) {
    // Hanya bila belum ada: skrip ini jalan di SETIAP pemuatan (termasuk reload), dan menulis terus-menerus
    // menimpa pilihan dari tombol, sehingga "tema diingat" gagal karena tesnya sendiri.
    await page.addInitScript(([k, v]) => {
      try {
        if (localStorage.getItem(k) === null) localStorage.setItem(k, v);
      } catch {
        /* penyimpanan diblokir: halaman harus tetap tampil */
      }
    }, [KUNCI, tersimpan]);
  }
  await page.goto(`${BASE}/${path}`, { waitUntil: 'domcontentloaded' });
  await expect(page.getByTestId('tema-ganti')).toBeVisible({ timeout: 30_000 });
}

test.describe('Perlengkapan — tema terang/gelap', () => {
  test('awalnya terang, walau sistem operasinya gelap', async ({ browser, baseURL }) => {
    const ctx = await browser.newContext({ colorScheme: 'dark', storageState: 'results/.auth/perlengkapan.json', baseURL });
    const page = await ctx.newPage();
    await buka(page, 'dashboard');
    expect(await tema(page)).toBe('light');
    expect(kecerahan(await latarBody(page))).toBeGreaterThan(200);
    await ctx.close();
  });

  test('tombol mengganti tema; header, menu kiri, dan footer ikut berganti; pilihan diingat', async ({ page }) => {
    await buka(page, 'dashboard', 'dark');
    const tombol = page.getByTestId('tema-ganti');
    await expect(tombol).toHaveAccessibleName(/terang/i);

    await tombol.click();
    await expect.poll(() => tema(page)).toBe('light');
    await expect(tombol).toHaveAccessibleName(/gelap/i);
    expect(kecerahan(await latarBody(page))).toBeGreaterThan(200);
    expect(kecerahan(await latar(page, 'header'))).toBeGreaterThan(200);
    expect(kecerahan(await latarEfektif(page, '#sidebar-utama'))).toBeGreaterThan(200);
    expect(kecerahan(await latar(page, 'footer'))).toBeGreaterThan(200);
    expect(await logoTerlihat(page, 'logo-header')).toMatch(/simpel-logo-kecil-terang\.png$/);
    expect(await jumlahLogoTerlihat(page, 'logo-header'), 'satu logo terlihat, bukan dua').toBe(1);
    expect(await page.evaluate((k) => localStorage.getItem(k), KUNCI)).toBe('light');

    // Tema terpasang sebelum cat pertama: dibaca segera setelah dokumen di-parse, sebelum WASM jalan.
    await page.reload({ waitUntil: 'commit' });
    await page.waitForFunction(() => document.readyState !== 'loading');
    expect(await tema(page)).toBe('light');
    await expect(page.getByTestId('tema-ganti')).toBeVisible({ timeout: 30_000 });
    expect(kecerahan(await latarBody(page))).toBeGreaterThan(200);

    await page.getByTestId('tema-ganti').click();
    await expect.poll(() => tema(page)).toBe('dark');
    expect(await page.evaluate((k) => localStorage.getItem(k), KUNCI)).toBe('dark');
    expect(kecerahan(await latarBody(page))).toBeLessThan(60);
    expect(kecerahan(await latar(page, 'header'))).toBeLessThan(60);
    expect(kecerahan(await latarEfektif(page, '#sidebar-utama'))).toBeLessThan(60);
    expect(kecerahan(await latar(page, 'footer'))).toBeLessThan(60);
    expect(await logoTerlihat(page, 'logo-header')).toMatch(/simpel-logo-kecil\.png$/);
    expect(await jumlahLogoTerlihat(page, 'logo-header'), 'satu logo terlihat, bukan dua').toBe(1);
  });

  test('penyimpanan yang diblokir tidak merusak halaman', async ({ page }) => {
    await page.addInitScript(() => {
      Object.defineProperty(window, 'localStorage', {
        get() {
          throw new Error('SecurityError');
        },
      });
    });
    await page.goto(`${BASE}/dashboard`, { waitUntil: 'domcontentloaded' });
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  });

  for (const [nama, path] of [
    ['dashboard', 'dashboard'],
    ['daftar kebutuhan', 'kebutuhan-bmn/daftar'],
    ['daftar bank aset', 'bank-aset/daftar'],
    ['pengajuan pakaian dinas', 'pakaian-dinas/pengajuan'],
    ['laporan kebutuhan', 'kebutuhan-bmn/laporan'],
    ['bantuan: panduan', 'bantuan/panduan'],
  ] as const) {
    for (const mode of ['light', 'dark'] as const) {
      test(`teks terbaca di ${nama} (tema ${mode})`, async ({ page }) => {
        await buka(page, path, mode);
        await page.waitForLoadState('networkidle');
        // Grafik dasbor memuat datanya belakangan; audit hanya berarti bila nilainya sudah tergambar.
        if (path === 'dashboard') await expect(page.locator('svg text').first()).toBeVisible({ timeout: 30_000 });
        await page.waitForTimeout(800);
        expect(await tema(page)).toBe(mode);
        const temuan = await teksTakTerbaca(page, 3);
        expect(temuan, `teks dengan kontras < 3:1 di tema ${mode}:\n${JSON.stringify(temuan.slice(0, 8), null, 1)}`).toEqual([]);
      });
    }
  }
});

test.describe('Perlengkapan — halaman masuk: tampilan sama di kedua tema', () => {
  test.use({ storageState: { cookies: [], origins: [] } });
  test('halaman masuk punya tepat satu landmark utama', async ({ page }) => {
    // `App` menyediakan <main>; rute masuk dirender di dalamnya. Landmark kedua di halaman masuk membuat
    // pembaca layar menemukan dua "utama" tanpa nama.
    await page.goto(`${BASE}/login`, { waitUntil: 'domcontentloaded' });
    await expect(page.locator('h1').first()).toBeVisible({ timeout: 30_000 });
    await expect(page.getByRole('main')).toHaveCount(1);
    await expect(page.locator('main main, [role="main"] main, main [role="main"]')).toHaveCount(0);
  });

  for (const mode of ['light', 'dark'] as const) {
    test(`halaman masuk (tema tersimpan ${mode})`, async ({ page }) => {
      await page.addInitScript(([k, v]) => localStorage.setItem(k, v), [KUNCI, mode]);
      await page.goto(`${BASE}/login`, { waitUntil: 'domcontentloaded' });
      // Halaman masuk dikunci terang di kedua tema (sama dengan Portal); tema yang disimpan tak diubah.
      await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
      expect(await page.evaluate(() => document.documentElement.classList.contains('dark'))).toBe(false);
      expect(await page.evaluate((k) => localStorage.getItem(k), KUNCI), 'pilihan pengguna tak diubah').toBe(mode);
      const judul = page.locator('h1').first();
      await expect(judul).toBeVisible({ timeout: 30_000 });
      // Judul berada di atas latar navy, jadi terang.
      expect(kecerahan(await judul.evaluate((e) => getComputedStyle(e).color)), 'judul terang di atas navy').toBeGreaterThan(200);
      // Kartu putih dengan judul gelap, apa pun tema tersimpannya.
      const judulKartu = page.locator('h2').first();
      expect(kecerahan(await judulKartu.evaluate((e) => getComputedStyle(e).color)), 'judul kartu gelap').toBeLessThan(100);
      const kartu = judulKartu.locator('xpath=..');
      expect(kecerahan(await kartu.evaluate((e) => getComputedStyle(e).backgroundColor)), 'kartu terang').toBeGreaterThan(240);
      // Logo versi permukaan gelap (latarnya navy), tepat satu.
      expect(await logoTerlihat(page, 'logo-login')).toMatch(/simpel-logo\.png$/);
      expect(await jumlahLogoTerlihat(page, 'logo-login'), 'satu logo terlihat, bukan dua').toBe(1);
      // Tautan masuk tetap ada dan menuju Portal dengan tujuan kembali ke Perlengkapan.
      const masuk = page.getByRole('link', { name: /Masuk via Portal/i });
      await expect(masuk).toBeVisible();
      expect(decodeURIComponent((await masuk.getAttribute('href')) ?? '')).toMatch(/\/portal\/login\?redirect_uri=\/perlengkapan/);
      // Teks kartu terbaca di atas permukaannya.
      expect(await teksTakTerbaca(page, 3), `teks dengan kontras < 3:1 (tema tersimpan ${mode})`).toEqual([]);
    });
  }
});
