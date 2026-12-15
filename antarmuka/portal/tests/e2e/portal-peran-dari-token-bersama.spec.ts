/**
 * Portal — peran dari token akses BERSAMA dipakai tanpa menunggu pembaruan token.
 *
 * WHAT THIS GUARDS
 *   Perlengkapan switches the active role by replacing the shared access token (`auth_token`) and the shared
 *   refresh token. It cannot touch the serialized `user_session` Portal keeps. If Portal's loader trusts that
 *   blob, the saved roles stay those of the last renewal: a user who just became `admin` in Perlengkapan is
 *   refused ("Akses Ditolak") on the IAM pages until the next refresh, up to ten minutes and across reloads.
 *
 * HOW
 *   Real login as an operator, then `user_session` is rewritten as a saved non-admin session with ten minutes
 *   left, and `auth_token` is replaced by an `admin` token of the same person that expires later (what the other
 *   app leaves behind after a switch). Portal is reloaded straight onto an admin page, with no renewal in between.
 *   The token is unsigned: Portal only decodes its claims, the server stays the authority for data.
 */
import { test, expect } from '@playwright/test';
import { OPERATOR_USER, loginViaUi, setupAllProxies, skipUnlessCaptchaDebug } from './helpers/real-auth';

test.describe('Portal — peran dari token akses bersama', () => {
  let getCaptchaAnswer: () => string | null;

  test.beforeEach(async ({ page }) => {
    ({ getCaptchaAnswer } = await setupAllProxies(page));
    await skipUnlessCaptchaDebug(page.request);
    await loginViaUi(page, OPERATOR_USER, getCaptchaAnswer);
  });

  test('admin dari token bersama membuka halaman IAM tanpa menunggu pembaruan', async ({ page }) => {
    await page.evaluate(() => {
      const b64 = (o: object) =>
        btoa(JSON.stringify(o)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
      const sesi = JSON.parse(localStorage.getItem('user_session') || '{}');
      const sekarang = Math.floor(Date.now() / 1000);

      // What Portal last saved: a non-admin session with ten minutes left (no renewal is due yet).
      sesi.roles = ['operator_satker'];
      sesi.assigned_roles = ['admin', 'operator_satker'];
      sesi.active_role = 'operator_satker';
      sesi.expires_at = sekarang + 600;
      localStorage.setItem('user_session', JSON.stringify(sesi));

      // What the other app leaves behind after the user switches to admin there.
      const token = [
        b64({ alg: 'HS256', typ: 'JWT' }),
        b64({
          sub: sesi.id || sesi.username,
          preferred_username: sesi.username,
          name: sesi.name,
          email: sesi.email,
          nip: sesi.nip,
          iss: 'e2e',
          iat: sekarang,
          exp: sekarang + 3600,
          realm_access: { roles: ['admin'] },
          assigned_roles: ['admin', 'operator_satker'],
          active_role: 'admin',
        }),
        'sig',
      ].join('.');
      localStorage.setItem('auth_token', token);
    });

    await page.goto('/portal/admin', { waitUntil: 'domcontentloaded' });
    await expect(page.getByText('Akses Ditolak')).toHaveCount(0, { timeout: 15000 });
    expect(page.url()).toContain('/portal/admin');

    // The same holds after a reload: nothing in between renewed the saved session.
    await page.reload({ waitUntil: 'domcontentloaded' });
    await expect(page.getByText('Akses Ditolak')).toHaveCount(0, { timeout: 15000 });
  });
});
