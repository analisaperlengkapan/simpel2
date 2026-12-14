/**
 * Draf pesan Helpdesk bertahan saat halaman dimuat ulang.
 *
 * Mengganti peran aktif memuat ulang halaman, dan draf yang sedang diketik hilang begitu saja.
 * Draf kini disimpan di `sessionStorage` (per tab, tidak dibawa ke pengguna lain) dan dihapus saat
 * kolomnya kosong lagi.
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

  test('draf tidak dibawa ke tab lain (sessionStorage per tab)', async ({ page, context }) => {
    await page.goto(URL, { waitUntil: 'domcontentloaded' });
    await expect(page.getByTestId('helpdesk-subject')).toBeVisible({ timeout: 30000 });
    await page.getByTestId('helpdesk-subject').fill('Rahasia tab pertama');
    const lain = await context.newPage();
    await lain.goto(URL, { waitUntil: 'domcontentloaded' });
    await expect(lain.getByTestId('helpdesk-subject')).toHaveValue('', { timeout: 30000 });
  });
});
