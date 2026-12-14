/* Service worker SIMPEL (identik di portal dan perlengkapan; dijaga oleh check-pwa.py).
 *
 * Tujuannya SEMPIT dan disengaja: aplikasi dapat dipasang dan cangkangnya (HTML, JS, WASM, CSS,
 * gambar) cepat dimuat serta tetap terbuka saat sinyal putus. DATA tidak pernah disimpan:
 *
 *   - `/api/*` dan `config.json` tidak disentuh sama sekali (tak ada respondWith): jawaban API memuat
 *     data pegawai/aset dan token, dan jawaban basi di layar lebih buruk daripada galat yang jujur.
 *   - Hanya GET dan hanya satu origin.
 *   - Navigasi: jaringan dulu; cangkang tersimpan hanya dipakai bila jaringan gagal. Cangkang adalah
 *     index.html statis (tanpa data pengguna).
 *   - Berkas ber-hash (nama dari Trunk memuat 16 heksadesimal) tak pernah berubah isinya, jadi
 *     cache-dulu. Berkas lain: jaringan dulu, cache bila gagal.
 *
 * Naik versi `VERSI` hanya bila logika di bawah berubah; berkas aplikasi baru otomatis mendapat nama baru.
 */
const VERSI = 'v1';
const LINGKUP = new URL(self.registration.scope).pathname;
const CACHE = 'simpel-' + LINGKUP.replace(/\W+/g, '-') + VERSI;
const CANGKANG = new URL('index.html', self.registration.scope).href;
const BERHASH = /-[0-9a-f]{16}(?:_bg)?\.(?:js|wasm|css)$/;
const STATIS = /\.(?:wasm|js|css|png|jpg|jpeg|gif|ico|svg|woff2?|ttf|webmanifest)$/i;

const HALAMAN_LURING =
  '<!doctype html><html lang="id"><meta charset="utf-8">' +
  '<meta name="viewport" content="width=device-width,initial-scale=1">' +
  '<title>SIMPEL — luring</title>' +
  '<body style="font-family:system-ui,sans-serif;max-width:32rem;margin:15vh auto;padding:0 1rem;color:#1e293b">' +
  '<h1 style="font-size:1.25rem">Tidak ada sambungan</h1>' +
  '<p>SIMPEL memerlukan jaringan untuk menampilkan data terbaru. Periksa sambungan Anda, lalu muat ulang halaman ini.</p>' +
  '</body></html>';

self.addEventListener('install', (e) => {
  e.waitUntil(self.skipWaiting());
});

self.addEventListener('activate', (e) => {
  e.waitUntil(
    (async () => {
      for (const k of await caches.keys()) {
        // Hanya cache milik lingkup ini; lingkup aplikasi lain di origin yang sama tidak disentuh.
        if (k.startsWith('simpel-' + LINGKUP.replace(/\W+/g, '-')) && k !== CACHE) await caches.delete(k);
      }
      await self.clients.claim();
    })()
  );
});

async function simpan(request, response) {
  if (response && response.ok && response.type === 'basic' && !response.redirected) {
    const c = await caches.open(CACHE);
    await c.put(request, response.clone());
  }
  return response;
}

async function navigasi(request) {
  try {
    const r = await fetch(request);
    const jenis = r.headers.get('content-type') || '';
    if (r.ok && !r.redirected && jenis.includes('text/html')) await simpan(CANGKANG, r.clone());
    return r;
  } catch (_) {
    const c = await caches.open(CACHE);
    return (await c.match(CANGKANG)) || new Response(HALAMAN_LURING, {
      status: 503,
      headers: { 'content-type': 'text/html; charset=utf-8' },
    });
  }
}

async function cacheDulu(request) {
  const c = await caches.open(CACHE);
  const ada = await c.match(request);
  if (ada) return ada;
  return simpan(request, await fetch(request));
}

async function jaringanDulu(request) {
  try {
    return await simpan(request, await fetch(request));
  } catch (err) {
    const c = await caches.open(CACHE);
    const ada = await c.match(request);
    if (ada) return ada;
    throw err;
  }
}

self.addEventListener('fetch', (e) => {
  const req = e.request;
  if (req.method !== 'GET') return;
  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;
  if (url.pathname.includes('/api/') || url.pathname.endsWith('/config.json') || url.pathname.endsWith('/sw.js')) return;
  if (req.mode === 'navigate') {
    e.respondWith(navigasi(req));
  } else if (BERHASH.test(url.pathname)) {
    e.respondWith(cacheDulu(req));
  } else if (STATIS.test(url.pathname)) {
    e.respondWith(jaringanDulu(req));
  }
});
