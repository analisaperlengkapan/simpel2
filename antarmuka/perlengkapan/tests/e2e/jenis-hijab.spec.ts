/**
 * Pilihan hijab menurut jenis pakaian dinas: admin mengaturnya di daftar jenis, dan pilihannya
 * tersimpan di server.
 *
 * Kolom "Berhijab (Y/T)" di layar pengisian dan di Excel ada hanya bila kampanye memuat jenis yang
 * menawarkannya (mis. PDH ya, PDL tidak). Aturan kolomnya diuji di tes unit dan integrasi layanan;
 * di sini yang dijaga adalah yang hanya bisa dilihat di peramban: formulir "Tambah Jenis" membawa
 * pilihannya, daftar menunjukkannya, saklar di daftar benar-benar menyimpan, dan yang bukan admin
 * hanya membaca.
 */
import { test, expect, type Page } from '@playwright/test';
import { storageStatePath, tokenFor, PERLENGKAPAN_API_URL } from './helpers/real-auth';

const BASE = '/perlengkapan/simpel';
const API = `${PERLENGKAPAN_API_URL}/api/v1/perlengkapan/pakaian-dinas`;

interface Jenis {
  id: string;
  nama: string;
  ada_pilihan_hijab: boolean;
}

async function cariJenis(request: import('@playwright/test').APIRequestContext, token: string, nama: string) {
  for (let halaman = 1; halaman <= 10; halaman++) {
    const res = await request.get(`${API}/jenis?page=${halaman}&per_page=100`, {
      headers: { Authorization: `Bearer ${token}` },
    });
    expect(res.ok(), await res.text()).toBeTruthy();
    const badan = await res.json();
    const baris: Jenis[] = Array.isArray(badan.data) ? badan.data : (badan.data?.items ?? []);
    const ada = baris.find((j) => j.nama === nama);
    if (ada) return ada;
    if (baris.length < 100) break;
  }
  return undefined;
}

const barisJenis = (page: Page, nama: string) => page.locator('tr', { hasText: nama });

test.describe('Admin mengatur pilihan hijab per jenis', () => {
  test.use({ storageState: storageStatePath('admin') });

  test('jenis baru tanpa pilihan hijab, lalu dinyalakan dari daftar, tersimpan di server', async ({ page, request }) => {
    const token = await tokenFor(request, 'admin');
    const nama = `E2E hijab ${Date.now()}`;
    try {
      await page.goto(`${BASE}/pakaian-dinas/jenis`, { waitUntil: 'domcontentloaded' });
      await page.getByRole('button', { name: 'Tambah Jenis', exact: true }).click();

      // Bawaan: jenis baru menawarkan hijab (seperti sebelum ada tandanya).
      const baru = page.getByTestId('jenis-hijab-baru');
      await expect(baru).toBeChecked();
      await baru.uncheck();
      await page.getByPlaceholder('Contoh: PDH, PDL, Toga').fill(nama);
      await page.getByRole('button', { name: 'Simpan', exact: true }).click();

      const baris = barisJenis(page, nama);
      await expect(baris).toBeVisible({ timeout: 20000 });
      const saklar = baris.getByTestId('jenis-hijab');
      await expect(saklar).not.toBeChecked();
      await expect(baris).toContainText('Tidak ada');
      expect((await cariJenis(request, token, nama))?.ada_pilihan_hijab).toBe(false);

      // Menyalakannya dari daftar menyimpan seketika.
      const simpan = page.waitForResponse(
        (r) => r.request().method() === 'PUT' && /\/pakaian-dinas\/jenis\//.test(r.url()),
      );
      await saklar.check();
      expect((await simpan).ok()).toBeTruthy();
      await expect(baris).toContainText('Ada');
      expect((await cariJenis(request, token, nama))?.ada_pilihan_hijab).toBe(true);

      // Dan tetap setelah halaman dimuat ulang: yang tampil adalah yang disimpan, bukan sisa layar.
      await page.reload({ waitUntil: 'domcontentloaded' });
      await expect(barisJenis(page, nama).getByTestId('jenis-hijab')).toBeChecked({ timeout: 20000 });
    } finally {
      const sisa = await cariJenis(request, token, nama);
      if (sisa) {
        await request.delete(`${API}/jenis/${sisa.id}`, { headers: { Authorization: `Bearer ${token}` } });
      }
    }
  });
});

test.describe('Yang bukan admin hanya membaca tanda hijab', () => {
  test.use({ storageState: storageStatePath('validator_pusat') });

  test('tanda tampil sebagai teks, bukan saklar', async ({ page }) => {
    await page.goto(`${BASE}/pakaian-dinas/jenis`, { waitUntil: 'domcontentloaded' });
    const tanda = page.getByTestId('jenis-hijab').first();
    await expect(tanda).toBeVisible({ timeout: 20000 });
    expect(await tanda.evaluate((e) => e.tagName.toLowerCase())).not.toBe('input');
    await expect(tanda).toHaveText(/^(Ada|Tidak ada)$/);
  });
});
