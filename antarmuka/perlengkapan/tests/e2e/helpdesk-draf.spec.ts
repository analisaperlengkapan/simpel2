/**
 * Draf pesan Helpdesk bertahan saat halaman dimuat ulang.
 *
 * Mengganti peran aktif memuat ulang halaman, dan draf yang sedang diketik hilang begitu saja.
 * Draf kini disimpan di `sessionStorage` (per tab, tidak dibawa ke pengguna lain) dan dihapus saat
 * kolomnya kosong lagi. Prioritas yang dipilih ikut bertahan, dan draf milik satu akun: draf akun lain
 * dibuang, tidak dipulihkan.
 */
import { test, expect } from '@playwright/test';

const BASE = '/perlengkapan/simpel';
const URL = `${BASE}/bantuan/helpdesk`;

test.describe('Helpdesk — draf pesan', () => {
  test('subjek dan pesan yang diketik tetap ada setelah muat ulang, lalu hilang bila dikosongkan', async ({ page }) => {
    await page.goto(URL, { waitUntil: 'domcontentloaded' });
    const subjek = page.getByTestId('helpdesk-subject');
    const pesan = page.getByTestId('helpdesk-message');
    await expect(subjek).toBeVisible({ timeout: 30000 });
    await subjek.fill('Kendala ganti peran');
    await pesan.fill('Halaman dimuat ulang saat saya menekan peran lain.');

    await page.reload({ waitUntil: 'domcontentloaded' });
    await expect(subjek).toHaveValue('Kendala ganti peran', { timeout: 30000 });
    await expect(pesan).toHaveValue('Halaman dimuat ulang saat saya menekan peran lain.');

    await subjek.fill('');
    await pesan.fill('');
    await page.reload({ waitUntil: 'domcontentloaded' });
    await expect(subjek).toHaveValue('', { timeout: 30000 });
    await expect(pesan).toHaveValue('');
    expect(await page.evaluate(() => sessionStorage.getItem('simpel_helpdesk_draf'))).toBeNull();
  });

  test('prioritas yang dipilih bertahan bersama draf, dan kembali ke normal setelah dikosongkan', async ({ page }) => {
    await page.goto(URL, { waitUntil: 'domcontentloaded' });
    const prioritas = page.getByTestId('helpdesk-priority');
    await expect(prioritas).toBeVisible({ timeout: 30000 });
    await page.getByTestId('helpdesk-subject').fill('Mendesak');
    await prioritas.selectOption('high');

    await page.reload({ waitUntil: 'domcontentloaded' });
    await expect(page.getByTestId('helpdesk-subject')).toHaveValue('Mendesak', { timeout: 30000 });
    await expect(prioritas, 'prioritas bukan kembali ke normal').toHaveValue('high');

    await page.getByTestId('helpdesk-subject').fill('');
    await page.reload({ waitUntil: 'domcontentloaded' });
    await expect(prioritas).toHaveValue('normal', { timeout: 30000 });
  });

  test('draf akun lain di tab yang sama dibuang, tidak dipulihkan', async ({ page }) => {
    await page.goto(URL, { waitUntil: 'domcontentloaded' });
    await expect(page.getByTestId('helpdesk-subject')).toBeVisible({ timeout: 30000 });
    // Draf yang ditinggalkan akun lain: pemilik berbeda dari akun yang masuk.
    await page.evaluate(() =>
      sessionStorage.setItem('simpel_helpdesk_draf', ['akun-lain', 'high', 'Subjek rahasia', 'Isi rahasia'].join('\u001f')),
    );
    await page.reload({ waitUntil: 'domcontentloaded' });
    await expect(page.getByTestId('helpdesk-subject')).toHaveValue('', { timeout: 30000 });
    await expect(page.getByTestId('helpdesk-message')).toHaveValue('');
    await expect(page.getByTestId('helpdesk-priority')).toHaveValue('normal');
    expect(await page.evaluate(() => sessionStorage.getItem('simpel_helpdesk_draf'))).toBeNull();
  });

  test('draf tidak dibawa ke tab lain (sessionStorage per tab)', async ({ page, context }) => {
    await page.goto(URL, { waitUntil: 'domcontentloaded' });
    await expect(page.getByTestId('helpdesk-subject')).toBeVisible({ timeout: 30000 });
    await page.getByTestId('helpdesk-subject').fill('Rahasia tab pertama');
    const lain = await context.newPage();
    await lain.goto(URL, { waitUntil: 'domcontentloaded' });
    await expect(lain.getByTestId('helpdesk-subject')).toHaveValue('', { timeout: 30000 });
  });
});
