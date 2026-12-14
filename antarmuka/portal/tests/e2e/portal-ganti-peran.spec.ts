/**
 * Portal — ganti peran aktif memperbarui refresh token yang dipakai BERSAMA oleh Portal dan Perlengkapan.
 *
 * WHAT THIS GUARDS
 *   A role switch makes authenc revoke the refresh token it replaces. Both apps read the same `refresh_token`
 *   key, so if Portal stored the new one only inside its own `user_session`, the next refresh from
 *   Perlengkapan (or from Portal after a reload that prefers the shared key) would present a revoked token
 *   and log the user out in the other app.
 *
 * HOW
 *   Real login (UI + captcha) so the page is a genuine session, then `user_session` is rewritten to look like
 *   a single-active-role token (the CI authenc runs with enforcement off, so the server cannot mint one).
 *   The active-role endpoint is stubbed; the test asserts what the browser stores afterwards.
 */
import { test, expect } from '@playwright/test';
import { OPERATOR_USER, loginViaUi, setupAllProxies, skipUnlessCaptchaDebug } from './helpers/real-auth';

const ACTIVE_ROLE_URL = '**/api/v1/auth/session/active-role';
const ASSIGNED = ['operator_satker', 'validator_satker'];

const b64url = (o: object) => Buffer.from(JSON.stringify(o)).toString('base64url');
function forge(active: string): string {
  const now = Math.floor(Date.now() / 1000);
  return [
    b64url({ alg: 'HS256', typ: 'JWT' }),
    b64url({
      sub: 'e2e-ganti-peran',
      preferred_username: 'e2e-ganti-peran',
      name: 'E2E Ganti Peran',
      iss: 'e2e',
      iat: now,
      exp: now + 3600,
      realm_access: { roles: [active] },
      assigned_roles: ASSIGNED,
      active_role: active,
    }),
    'sig',
  ].join('.');
}

test.describe('Portal — ganti peran aktif', () => {
  let getCaptchaAnswer: () => string | null;

  test.beforeEach(async ({ page }) => {
    ({ getCaptchaAnswer } = await setupAllProxies(page));
    await skipUnlessCaptchaDebug(page.request);
    await loginViaUi(page, OPERATOR_USER, getCaptchaAnswer);
  });

  test('refresh token baru ditulis ke kunci bersama dan ke sesi Portal', async ({ page }) => {
    // Make the session look like a single-active-role token so the switcher renders.
    await page.evaluate(
      ([asal, lama]) => {
        const sesi = JSON.parse(localStorage.getItem('user_session') || '{}');
        sesi.roles = [asal];
        sesi.assigned_roles = ['operator_satker', 'validator_satker'];
        sesi.active_role = asal;
        sesi.refresh_token = lama;
        localStorage.setItem('user_session', JSON.stringify(sesi));
        localStorage.setItem('refresh_token', lama);
      },
      ['operator_satker', 'refresh-lama'],
    );
    await page.reload({ waitUntil: 'domcontentloaded' });

    let dikirim: { refresh_token?: string; role?: string } = {};
    await page.route(ACTIVE_ROLE_URL, async (route) => {
      dikirim = route.request().postDataJSON();
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          access_token: forge('validator_satker'),
          refresh_token: 'refresh-baru',
          token_type: 'Bearer',
          expires_in: 900,
        }),
      });
    });

    await page.locator('#role-switcher').selectOption('validator_satker');
    await expect.poll(() => dikirim.role, { timeout: 15000 }).toBe('validator_satker');
    expect(dikirim.refresh_token, 'server diminta dengan refresh token sesi').toBe('refresh-lama');

    // The page navigates right after storing, so a read can land mid-navigation; read again until settled.
    await expect
      .poll(() => page.evaluate(() => localStorage.getItem('refresh_token')).catch(() => null), { timeout: 15000 })
      .toBe('refresh-baru');
    await page.waitForLoadState('domcontentloaded');
    const sesi = await page.evaluate(() => JSON.parse(localStorage.getItem('user_session') || '{}'));
    expect(sesi.refresh_token, 'salinan di sesi Portal ikut diperbarui').toBe('refresh-baru');
  });
});
