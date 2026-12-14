/* Mendaftarkan service worker. Berkas eksternal (bukan skrip sebaris) supaya CSP `script-src 'self'`
 * dan mode hash CSP tidak perlu diubah. Alamat 'sw.js' dibaca terhadap <base href>, jadi lingkupnya
 * otomatis /portal/ atau /perlengkapan/simpel/.
 *
 * Di mesin pengembang (localhost / 127.*) TIDAK didaftarkan kecuali localStorage['simpel_pwa']='1':
 * service worker yang menyimpan berkas membuat `trunk serve` dan e2e membaca versi lama. */
(function () {
  if (!('serviceWorker' in navigator)) return;
  var h = location.hostname;
  var lokal = h === 'localhost' || h === '[::1]' || /^127\./.test(h);
  var aktif = false;
  try { aktif = localStorage.getItem('simpel_pwa') === '1'; } catch (e) { }
  if (lokal && !aktif) return;
  window.addEventListener('load', function () {
    navigator.serviceWorker.register('sw.js').catch(function () { /* tanpa SW aplikasi tetap jalan */ });
  });
})();
