/**
 * PWA — Perlengkapan dapat dipasang dan cangkangnya tetap terbuka saat sinyal putus.
 *
 * Yang dijaga bukan "ada berkas manifest", melainkan hal yang membuat pemasangan gagal diam-diam:
 * manifest tersaji dengan jenis yang benar dan ikonnya benar-benar ada; sw.js TIDAK ikut aturan
 * `immutable 1y` (versi rusak yang tersangkut setahun tak bisa diganti); service worker terdaftar
 * pada lingkup aplikasi ini saja; berkas ber-hash dilayani dari service worker saat luring; dan
 * tak satu pun jawaban /api/ masuk ke cache peramban (data pegawai/aset dan token).
 *
 * Tanpa login: hanya butuh aplikasi tersaji. Service worker dibolehkan di sini; spek lain memblokirnya
 * (playwright.config: serviceWorkers 'block') supaya cache tak mengubah hasil mereka.
 */
import { test, expect } from '@playwright/test';

const BASE = '/perlengkapan/simpel';

// Service worker hanya tersedia di konteks aman. Di CI aplikasi dijangkau lewat nama layanan compose
// (http://portal:8080), bukan localhost, jadi `navigator.serviceWorker` tak ada tanpa tanda ini. Asal itu
// DITURUNKAN dari baseURL yang sama dengan config (tak ditulis ulang), dan hanya berlaku untuk spek ini.
// `channel: 'chromium'` memilih Chromium penuh (mode headless baru): chrome-headless-shell, bawaan
// Playwright, mengabaikan tanda ini (terbukti: tetap tanpa serviceWorker di origin http non-localhost).
const ASAL = new URL(process.env.FRONTEND_URL || process.env.BASE_URL || 'http://localhost:8080').origin;
test.use({
  serviceWorkers: 'allow',
  channel: 'chromium',
  storageState: { cookies: [], origins: [] },
  launchOptions: { args: [`--unsafely-treat-insecure-origin-as-secure=${ASAL}`] },
});

test.describe('PWA Perlengkapan', () => {
  test('manifest tersaji, sah, dan semua ikonnya ada dengan ukuran yang dijanjikan', async ({ page, request }) => {
    await page.goto(`${BASE}/`);
    const href = await page.locator('link[rel="manifest"]').getAttribute('href');
    expect(href, 'index.html harus menautkan manifest').toBeTruthy();
    const url = new URL(href!, page.url()).toString();

    const r = await request.get(url);
    expect(r.status()).toBe(200);
    expect(r.headers()['content-type']).toContain('manifest+json');
    expect(r.headers()['cache-control']).toContain('no-cache');
    const m = await r.json();
    expect(m.display).toBe('standalone');
    expect(new URL(m.start_url, url).pathname).toBe(`${BASE}/`);
    expect(new URL(m.scope, url).pathname).toBe(`${BASE}/`);
    // Identitas pemasangan: `id` dibaca terhadap ASAL start_url, bukan folder manifest. "./" jatuh ke akar
    // situs, dan di domain bersama Portal dan Perlengkapan lalu menjadi aplikasi yang sama bagi Chrome
    // (yang kedua dianggap sudah terpasang).
    expect(new URL(m.id, new URL(m.start_url, url).origin).pathname, 'id pemasangan khas aplikasi ini').toBe(`${BASE}/`);

    const kombinasi = m.icons.map((i: { sizes: string; purpose?: string }) => `${i.sizes}/${i.purpose ?? 'any'}`);
    expect(kombinasi).toEqual(expect.arrayContaining(['192x192/any', '512x512/any', '512x512/maskable']));
    for (const ik of m.icons) {
      const res = await request.get(new URL(ik.src, url).toString());
      expect(res.status(), ik.src).toBe(200);
      expect(res.headers()['content-type']).toBe('image/png');
      const png = await res.body();
      const [w, h] = ik.sizes.split('x').map(Number);
      expect([png.readUInt32BE(16), png.readUInt32BE(20)], `ukuran piksel ${ik.src}`).toEqual([w, h]);
    }
  });

  test('service worker dan pendaftarnya tidak di-cache setahun', async ({ request }) => {
    for (const berkas of ['sw.js', 'daftar-pwa.js']) {
      const r = await request.get(`${BASE}/${berkas}`);
      expect(r.status(), berkas).toBe(200);
      expect(r.headers()['content-type'], berkas).toMatch(/javascript/);
      expect(r.headers()['cache-control'], berkas).toContain('no-cache');
      expect(r.headers()['cache-control'], berkas).not.toContain('immutable');
    }
  });

  test('terdaftar pada lingkup aplikasi ini, dan luring tetap membuka cangkang tanpa menyimpan API', async ({ page, context }) => {
    // Di localhost pendaftaran sengaja mati kecuali dinyalakan (agar trunk serve/e2e lain tak membaca versi lama).
    await page.addInitScript(() => localStorage.setItem('simpel_pwa', '1'));
    await page.goto(`${BASE}/`);
    const lingkup = await page.evaluate(async () => (await navigator.serviceWorker.ready).scope);
    expect(new URL(lingkup).pathname).toBe(`${BASE}/`);

    // Muat ulang SEKALI saat daring: berkas yang dimuat sebelum service worker mengendalikan halaman
    // tidak lewat dia, jadi baru muat ulang ini yang mengisi cache.
    await page.reload({ waitUntil: 'networkidle' });
    expect(await page.evaluate(() => !!navigator.serviceWorker.controller)).toBe(true);

    await context.setOffline(true);
    const dariSW: string[] = [];
    page.on('response', (res) => {
      if (res.fromServiceWorker()) dariSW.push(new URL(res.url()).pathname);
    });
    await page.reload({ waitUntil: 'domcontentloaded' });
    await expect(page).toHaveTitle(/SIMPEL/);
    expect(dariSW.some((p) => p.endsWith('.wasm')), `WASM harus dilayani service worker saat luring: ${dariSW.join(', ')}`).toBe(true);
    await context.setOffline(false);

    const kunciCache: string[] = await page.evaluate(async () => {
      const hasil: string[] = [];
      for (const nama of await caches.keys()) {
        for (const req of await (await caches.open(nama)).keys()) hasil.push(new URL(req.url).pathname);
      }
      return hasil;
    });
    expect(kunciCache.length, 'cache terisi').toBeGreaterThan(0);
    expect(kunciCache.filter((p) => p.includes('/api/') || p.endsWith('config.json')), 'tak boleh ada API di cache').toEqual([]);
  });

  test('WASM disajikan Brotli bila klien menerimanya, tanpa mengubah isinya', async ({ page, request }) => {
    const wasm: string[] = [];
    page.on('response', (r) => {
      if (r.url().endsWith('_bg.wasm')) wasm.push(r.url());
    });
    await page.goto(`${BASE}/`, { waitUntil: 'networkidle' });
    expect(wasm.length, 'halaman harus memuat WASM-nya').toBeGreaterThan(0);

    const br = await request.get(wasm[0], { headers: { 'Accept-Encoding': 'br' } });
    expect(br.headers()['content-encoding'], 'Dockerfile harus membuat .wasm.br dan nginx menegosiasikannya').toBe('br');
    expect(br.headers()['content-type']).toBe('application/wasm');
    expect(br.headers()['vary']).toContain('Accept-Encoding');

    // Klien yang menolak br tak boleh menerimanya, dan klien tanpa kompresi mendapat berkas asli.
    const polos = await request.get(wasm[0], { headers: { 'Accept-Encoding': 'identity' } });
    expect(polos.headers()['content-encoding']).toBeUndefined();
    const tolak = await request.get(wasm[0], { headers: { 'Accept-Encoding': 'gzip;q=1.0, br;q=0' } });
    expect(tolak.headers()['content-encoding']).not.toBe('br');

    // Terdekode, isinya WASM yang sama persis dengan berkas asli, dan jauh lebih kecil di kabel.
    const a = await br.body();
    const b = await polos.body();
    expect([...a.subarray(0, 4)], 'magic WASM').toEqual([0x00, 0x61, 0x73, 0x6d]);
    expect(Buffer.compare(a, b), 'isi terdekode == berkas asli').toBe(0);
    expect(Number(br.headers()['content-length'])).toBeLessThan(Number(polos.headers()['content-length']) * 0.5);

    // `.wasm.br` hanya untuk dialihkan nginx, bukan untuk diminta langsung.
    expect((await request.get(`${wasm[0]}.br`)).status()).toBe(404);
  });

  test('peluncuran luring PERTAMA setelah dipasang membuka cangkang, tanpa muat ulang daring di antaranya', async ({ page, context }) => {
    await page.addInitScript(() => localStorage.setItem('simpel_pwa', '1'));
    await page.goto(`${BASE}/`);
    await page.evaluate(async () => (await navigator.serviceWorker.ready).scope);
    // Pemasangan selesai dan service worker mengendalikan halaman, tetapi halaman ini TIDAK dimuat ulang:
    // cache harus sudah terisi oleh pemasangan itu sendiri.
    await page.waitForFunction(() => !!navigator.serviceWorker.controller, null, { timeout: 30000 });

    await context.setOffline(true);
    const peluncuran = await context.newPage();
    const dariSW: string[] = [];
    peluncuran.on('response', (res) => {
      if (res.fromServiceWorker()) dariSW.push(new URL(res.url()).pathname);
    });
    await peluncuran.goto(`${BASE}/`, { waitUntil: 'domcontentloaded' });
    // Judul halaman "tidak ada sambungan" juga memuat kata SIMPEL, jadi yang dibuktikan adalah WASM aplikasi.
    await expect(peluncuran).not.toHaveTitle(/luring/i);
    await expect
      .poll(() => dariSW.some((p) => p.endsWith('.wasm')), { message: `WASM harus dilayani service worker: ${dariSW.join(', ')}` })
      .toBe(true);
    await context.setOffline(false);
  });
});
