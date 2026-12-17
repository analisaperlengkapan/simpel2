import { test, expect, type Page } from '@playwright/test';
import {
  loginViaSameOriginUi,
  skipUnlessCaptchaDebug,
  trackCaptchaChallenges,
} from './helpers/real-auth';

/**
 * Cross-app SSO — REAL end-to-end (F-GW PR-E), no mock token.
 *
 * Runs against the single-origin `cross-app-ingress` (mirrors the prod Istio
 * VirtualService: `/portal`, `/perlengkapan`, `/api/*` on ONE origin). That
 * single origin is what makes SSO work: the portal login writes the JWT to
 * `localStorage["auth_token"]` and redirects to `/perlengkapan/…`, which reads
 * the SAME-ORIGIN token and derives its whole session by decoding that JWT
 * (perlengkapan intentionally no longer reads any legacy session object — see
 * antarmuka/perlengkapan/src/features/auth.rs). The compose two-origin stack
 * can't exercise this (localStorage isn't shared), so this suite is its own
 * project (`portal-cross-app`) with the ingress as baseURL.
 *
 * The handoff is a TWO-HOP delegation (this is the real FE design, not a direct
 * bounce): perlengkapan does NOT redirect unauthenticated users straight to the
 * portal. It renders its OWN login page (`/perlengkapan/simpel/login`, see
 * antarmuka/perlengkapan/src/pages/login.rs) that carries a single "Masuk via
 * Portal" link → `/portal/login?redirect_uri=%2Fperlengkapan%2Fsimpel%2Fdashboard`.
 * The portal login validates that target (only same-origin `/perlengkapan…`
 * paths, see lib_core::perlengkapan::kembali) and saves it in the tab before the
 * request, so MFA verification and a required password change still return to
 * perlengkapan. Keluar in the profile menu sends the same URL. The completed
 * sign-in consumes the saved target.
 *
 * Flow asserted:
 *   1. Unauthenticated `/perlengkapan/simpel/` → perlengkapan's own login page, which
 *      offers a "Masuk via Portal" link with a `redirect_uri` back to perlengkapan.
 *   2. Follow that link → portal login → REAL login (authenc + captcha via the
 *      debug endpoint) as a dashboard-capable fixture user.
 *   3. Portal honors the redirect_uri → lands back on the perlengkapan dashboard;
 *      perlengkapan mounts from the same-origin JWT and its authed API calls
 *      succeed (the backend validated the SAME token) → the app chrome renders.
 *      Also when the sign-in detours through MFA verification or a required
 *      password change.
 *   4. Logout clears the session and returns to the portal login with the same
 *      redirect_uri; the next login lands back in perlengkapan.
 */

// Dashboard-capable fixture user (seed-multisatker.sql): validator_pusat,
// require_password_change=false, shared Argon2id password = the NIP string.
const USER = { username: '200000000000000004', password: '199203142014031001' };

test.describe('Cross-app SSO (real, single-origin ingress)', () => {
  // NOTE: do NOT clear storage with page.addInitScript — that init script re-runs
  // on EVERY navigation, so it would wipe the portal-issued auth_token on the hard
  // redirect into the perlengkapan dashboard (window.location.set_href), booting
  // the session the instant it lands. Playwright already isolates each test in a
  // fresh context, so localStorage starts empty; the SSO handoff must be allowed
  // to persist the token across the portal→perlengkapan navigation.

  /** Land on perlengkapan unauthenticated → its own login page → follow the
   *  "Masuk via Portal" link to the portal login. Leaves the page on the portal
   *  login with the `redirect_uri` back to the perlengkapan dashboard. */
  async function reachPortalLoginViaPerlengkapan(
    page: Page,
    getCaptchaAnswer: () => Promise<string | null>,
  ): Promise<void> {
    await page.goto('/perlengkapan/simpel/', { waitUntil: 'domcontentloaded' });
    // Perlengkapan bounces the unauthenticated user to ITS OWN login page
    // (it delegates auth to the portal rather than redirecting there directly).
    await expect(page).toHaveURL(/\/perlengkapan\/simpel\/login/, { timeout: 30000 });
    // Follow the single SSO entry point (a hard <a href> navigation).
    await page.getByRole('link', { name: /Masuk via Portal/i }).click();
    await expect(page).toHaveURL(/\/portal\/login\?redirect_uri=/, { timeout: 30000 });
  }

  test('unauthenticated perlengkapan shows its login with a portal SSO link carrying a redirect_uri back', async ({
    page,
  }) => {
    await page.goto('/perlengkapan/simpel/', { waitUntil: 'domcontentloaded' });
    // Its own login page, not a direct bounce to the portal.
    await expect(page).toHaveURL(/\/perlengkapan\/simpel\/login/, { timeout: 30000 });

    // The "Masuk via Portal" link is the SSO entry point; its href hands the
    // portal a redirect_uri that points back to the perlengkapan dashboard.
    const portalLink = page.getByRole('link', { name: /Masuk via Portal/i });
    await expect(portalLink).toBeVisible({ timeout: 15000 });
    const href = await portalLink.getAttribute('href');
    expect(href, 'portal SSO link present').toBeTruthy();
    expect(href).toMatch(/\/portal\/login\?redirect_uri=/);
    // redirect_uri is URL-encoded but must resolve back into perlengkapan.
    expect(decodeURIComponent(href!)).toMatch(/redirect_uri=\/perlengkapan/);
  });

  test('"Masuk via Portal" opened in a new tab still returns to perlengkapan after the login', async ({
    page,
    context,
  }) => {
    await skipUnlessCaptchaDebug(page.request, '');
    await page.goto('/perlengkapan/simpel/login', { waitUntil: 'domcontentloaded' });
    const portalLink = page.getByRole('link', { name: /Masuk via Portal/i });
    await expect(portalLink).toBeVisible({ timeout: 30000 });
    const tujuan = new URL((await portalLink.getAttribute('href')) ?? '', page.url()).toString();

    // A new tab loading the link target directly: no click is dispatched on the first page.
    const tabBaru = await context.newPage();
    const getCaptchaAnswer = trackCaptchaChallenges(tabBaru);
    await tabBaru.goto(tujuan, { waitUntil: 'domcontentloaded' });
    await expect(tabBaru).toHaveURL(/\/portal\/login\?redirect_uri=/, { timeout: 30000 });
    await loginViaSameOriginUi(tabBaru, USER, getCaptchaAnswer);
    await tabBaru.waitForURL(/\/perlengkapan\/.*dashboard/, { timeout: 30000 });
    await expect(tabBaru.locator('button[title="Profil"]')).toBeVisible({ timeout: 30000 });
  });

  test('opening the portal login again later in the same tab signs in to the portal, not perlengkapan', async ({
    page,
  }) => {
    await skipUnlessCaptchaDebug(page.request, '');
    let getCaptchaAnswer = trackCaptchaChallenges(page);
    await reachPortalLoginViaPerlengkapan(page, getCaptchaAnswer);

    // The user leaves without signing in, and later opens the portal login to sign in to the portal.
    await page.goto('/perlengkapan/simpel/login', { waitUntil: 'domcontentloaded' });
    getCaptchaAnswer = trackCaptchaChallenges(page);
    await page.goto('/portal/login', { waitUntil: 'domcontentloaded' });
    await loginViaSameOriginUi(page, USER, getCaptchaAnswer);
    await page.waitForURL(/\/portal\/dashboard/, { timeout: 30000 });
  });

  test('real portal login carries the JWT cross-app and mounts the perlengkapan dashboard', async ({
    page,
  }) => {
    await skipUnlessCaptchaDebug(page.request, '');
    // 1. perlengkapan → its own login → follow the SSO link to the portal login.
    //    The tracker must attach BEFORE the navigation: the captcha challenge
    //    fires as the login page loads.
    const getCaptchaAnswer = trackCaptchaChallenges(page);
    await reachPortalLoginViaPerlengkapan(page, getCaptchaAnswer);

    // 2. Real login (authenc + captcha-debug).
    await loginViaSameOriginUi(page, USER, getCaptchaAnswer);

    // 3. Portal honored the redirect_uri: it saved auth_token (same origin) and
    //    redirected back to the perlengkapan dashboard, which mounts from that
    //    JWT and calls its API with it (backend validates the SAME token).
    await page.waitForURL(/\/perlengkapan\/.*dashboard/, { timeout: 30000 });
    await expect(page.locator('button[title="Profil"]')).toBeVisible({ timeout: 30000 });
    // The same-origin token is present for perlengkapan's authed API calls.
    const token = await page.evaluate(() => localStorage.getItem('auth_token'));
    expect(token, 'perlengkapan sees the portal-issued JWT same-origin').toBeTruthy();
    expect(token).not.toBe('mock-jwt-token-for-e2e');
  });

  test('logout from perlengkapan returns to the portal login with the way back, and the next login lands in perlengkapan', async ({
    page,
  }) => {
    await skipUnlessCaptchaDebug(page.request, '');
    const getCaptchaAnswer = trackCaptchaChallenges(page);
    await reachPortalLoginViaPerlengkapan(page, getCaptchaAnswer);
    await loginViaSameOriginUi(page, USER, getCaptchaAnswer);
    await page.waitForURL(/\/perlengkapan\/.*dashboard/, { timeout: 30000 });
    expect(
      await page.evaluate(() => sessionStorage.getItem('post_login_redirect')),
      'the completed sign-in consumed the way back',
    ).toBeNull();

    await page.locator('button[title="Profil"]').click();
    await page.getByRole('button', { name: /keluar/i }).click();

    // Perlengkapan logout hard-redirects to the portal login (not its own), with the way back.
    await page.waitForURL(/\/portal\/login\?redirect_uri=/, { timeout: 30000 });
    const tujuan = new URL(page.url());
    expect(tujuan.searchParams.get('redirect_uri')).toBe('/perlengkapan/simpel/dashboard');
    const token = await page.evaluate(() => localStorage.getItem('auth_token'));
    expect(token, 'logout cleared the JWT').toBeFalsy();

    // Signing in again from that same page goes back to perlengkapan, not the portal dashboard.
    await loginViaSameOriginUi(page, USER, getCaptchaAnswer);
    await page.waitForURL(/\/perlengkapan\/.*dashboard/, { timeout: 30000 });
    await expect(page.locator('button[title="Profil"]')).toBeVisible({ timeout: 30000 });
  });

  // The two detours below answer the login call with the REAL tokens of a real login, reshaped into the
  // answer an MFA account or a forced password change gets, so the page that finishes the sign-in (and
  // the perlengkapan dashboard after it) runs on a token the backend accepts. Before the fix the login
  // page only used the way back when the sign-in completed at once; both detours ended on the portal
  // dashboard.

  test('a sign-in that goes through MFA verification still returns to perlengkapan', async ({ page }) => {
    await skipUnlessCaptchaDebug(page.request, '');
    let tokenAsli: Record<string, unknown> | null = null;
    await page.route('**/api/v1/auth/login', async (route) => {
      const asli = await route.fetch();
      tokenAsli = await asli.json();
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          access_token: null,
          refresh_token: null,
          temp_token: 'e2e-mfa-temp',
          mfa_required: true,
          mfa_setup_required: false,
          require_password_change: false,
          message: 'MFA required',
        }),
      });
    });
    await page.route('**/api/v1/auth/mfa/verify', (route) =>
      route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          access_token: tokenAsli?.access_token,
          refresh_token: tokenAsli?.refresh_token,
          token_type: 'Bearer',
          expires_in: 900,
        }),
      }),
    );

    const getCaptchaAnswer = trackCaptchaChallenges(page);
    await reachPortalLoginViaPerlengkapan(page, getCaptchaAnswer);
    await loginViaSameOriginUi(page, USER, getCaptchaAnswer);
    await page.waitForURL(/\/portal\/mfa\/verify/, { timeout: 30000 });
    await page.locator('input[inputmode="numeric"]').fill('123456');
    await page.getByRole('button', { name: /Verify & Continue/i }).click();

    await page.waitForURL(/\/perlengkapan\/.*dashboard/, { timeout: 30000 });
    await expect(page.locator('button[title="Profil"]')).toBeVisible({ timeout: 30000 });
  });

  test('a sign-in that must change the password first still returns to perlengkapan', async ({ page }) => {
    await skipUnlessCaptchaDebug(page.request, '');
    await page.route('**/api/v1/auth/login', async (route) => {
      const asli = await route.fetch();
      const body = await asli.json();
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({ ...body, require_password_change: true }),
      });
    });
    // The fixture password stays as it is: the change itself is answered here.
    await page.route('**/api/v1/auth/me/password', (route) =>
      route.fulfill({ status: 200, contentType: 'application/json', body: '{}' }),
    );

    const getCaptchaAnswer = trackCaptchaChallenges(page);
    await reachPortalLoginViaPerlengkapan(page, getCaptchaAnswer);
    await loginViaSameOriginUi(page, USER, getCaptchaAnswer);
    await page.waitForURL(/\/portal\/password/, { timeout: 30000 });
    const sandi = page.locator('form input[type="password"]');
    await sandi.nth(0).fill(USER.password);
    await sandi.nth(1).fill('SandiBaru-e2e-2026');
    await sandi.nth(2).fill('SandiBaru-e2e-2026');
    await page.getByRole('button', { name: /Ubah Kata Sandi/i }).click();

    await page.waitForURL(/\/perlengkapan\/.*dashboard/, { timeout: 30000 });
    await expect(page.locator('button[title="Profil"]')).toBeVisible({ timeout: 30000 });
  });
});
