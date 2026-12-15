/**
 * Portal admin — skors tegas pada halaman detail pengguna.
 *
 * Real auth (UI login, real captcha) sebagai admin; panggilan IAM untuk dua akun uji DITIRUKAN di peramban
 * (`page.route`), jadi tak ada akun nyata yang berubah.
 *
 * WHAT THIS GUARDS
 *   Tombol "Tetapkan nonaktif oleh admin" dulu menaikkan pemicu yang dibaca sebuah efek, dan efek itu juga
 *   membaca `user_id()` dari parameter rute. Komponen yang sama dipakai ulang saat riwayat peramban melompat
 *   ke pengguna lain, jadi efek berjalan lagi dan mengirim skors untuk akun yang tak pernah diklik.
 *   Kini id akun dibawa dari klik. Tes ini melompat ke akun lain SESUDAH skors selesai dan menuntut tepat
 *   satu permintaan pembaruan, untuk akun yang diklik.
 */
import { test, expect, type Page } from '@playwright/test';
import {
  ADMIN_USER,
  PORTAL_URL,
  loginViaUi,
  setupAllProxies,
  skipUnlessCaptchaDebug,
} from './helpers/real-auth';

const AKUN_AKTIF = '00000000-0000-4000-8000-00000000b001'; // Budi: aktif
const AKUN_NONAKTIF = '00000000-0000-4000-8000-00000000b002'; // Sari: nonaktif (dimatikan otomatis)

const pengguna = (id: string, enabled: boolean) => ({
  id,
  username: id === AKUN_AKTIF ? 'budi.uji' : 'sari.uji',
  email: `${id.slice(-4)}@uji.invalid`,
  first_name: null,
  last_name: null,
  enabled,
  email_verified: true,
  mfa_enabled: false,
  created_at: '2026-01-01T00:00:00Z',
  last_login_at: null,
  roles: [],
  nip: null,
  jabatan: null,
  satker_code: 'SKR001',
});

test.describe('Portal admin — skors tegas', () => {
  let getCaptchaAnswer: () => string | null;

  test.beforeEach(async ({ page }) => {
    ({ getCaptchaAnswer } = await setupAllProxies(page));
    await skipUnlessCaptchaDebug(page.request);
    await loginViaUi(page, ADMIN_USER, getCaptchaAnswer);
  });

  async function tiruAkun(page: Page, pembaruan: string[]) {
    const status = new Map([
      [AKUN_AKTIF, true],
      [AKUN_NONAKTIF, false],
    ]);
    await page.route('**/api/v1/iam/users/*', async (route) => {
      const id = route.request().url().split('/').pop()!.split('?')[0];
      if (!status.has(id)) return route.fallback();
      if (route.request().method() === 'PUT') {
        pembaruan.push(id);
        const badan = route.request().postDataJSON() as { enabled?: boolean };
        if (typeof badan.enabled === 'boolean') status.set(id, badan.enabled);
      }
      return route.fulfill({ json: pengguna(id, status.get(id)!) });
    });
  }

  const lompat = (page: Page, id: string) =>
    page.evaluate((jalur) => {
      history.pushState({}, '', jalur);
      window.dispatchEvent(new PopStateEvent('popstate'));
    }, `/portal/admin/users/${id}`);

  test('a history jump to another account after a suspension does not suspend that account', async ({ page }) => {
    const pembaruan: string[] = [];
    await tiruAkun(page, pembaruan);

    await page.goto(`${PORTAL_URL}/portal/admin/users/${AKUN_AKTIF}`, { waitUntil: 'domcontentloaded' });
    await expect(page.getByText('budi.uji').first()).toBeVisible({ timeout: 30000 });

    // Ke akun nonaktif lewat navigasi sisi klien (komponen yang sama dipakai ulang), lalu skors tegas.
    await lompat(page, AKUN_NONAKTIF);
    const tombol = page.getByTestId('suspend-user-explicit');
    await expect(tombol).toBeVisible({ timeout: 30000 });
    await tombol.click();
    await expect.poll(() => pembaruan.length, { timeout: 15000 }).toBe(1);
    expect(pembaruan).toEqual([AKUN_NONAKTIF]);

    // Riwayat peramban melompat kembali ke akun aktif: tak ada permintaan baru.
    await page.goBack();
    await expect(page.getByText('budi.uji').first()).toBeVisible({ timeout: 30000 });
    await page.waitForTimeout(1500);
    expect(pembaruan, 'akun yang tak diklik tidak boleh diperbarui').toEqual([AKUN_NONAKTIF]);
  });
});
