/**
 * Role switching in the profile menu.
 *
 * WHAT THIS GUARDS
 *   The menu lists "Role Anda". The old picker only wrote `ui_active_role` to localStorage while the
 *   server ignored it, so anyone could "choose" a role they did not hold (removed, see role_identity.rs).
 *   The replacement is real: when the issuer enforces a single active role the token holds ONE role although
 *   the user is assigned several, each assigned role is a button, and a pick asks authenc for new tokens
 *   (`POST /api/v1/auth/session/active-role`, Bearer + refresh token). When nothing can be switched (one
 *   role, or enforcement off, where every role is already in the token) there must be NO button, because
 *   the server would refuse it.
 *
 * HOW
 *   The CI stack runs authenc with enforcement off, so a single-role token cannot be minted by the server.
 *   For the switching tests the browser's session is a forged single-role token (it only drives what the
 *   page believes about the session) and every API call is forwarded with the REAL token of the storage
 *   state, so the page loads for real. The active-role endpoint is stubbed; the test asserts what the
 *   browser sends to it and what it stores afterwards. The enforcement-off test uses the real token.
 */
import { test, expect, type BrowserContext, type Page } from '@playwright/test';
import { storageStatePath, AUTH_TOKEN_KEY, REFRESH_TOKEN_KEY } from './helpers/real-auth';

const BASE = '/perlengkapan/simpel';
const ASSIGNED = ['admin', 'validator_pusat'];
const ACTIVE_ROLE_URL = '**/api/v1/auth/session/active-role';

const b64url = (o: object) => Buffer.from(JSON.stringify(o)).toString('base64url');
function forge(active: string, assigned: string[] = ASSIGNED): string {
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
      satker_code: '0100000',
      realm_access: { roles: [active] },
      assigned_roles: assigned,
      active_role: active,
    }),
    'sig',
  ].join('.');
}

const profil = (page: Page) => page.getByTitle('Profil', { exact: true });
const pilihan = (page: Page, role: string) => page.getByTestId(`role-pilihan-${role}`);

/** Load the app for real, then make the page believe it holds a single-role token. */
async function masukSebagaiPeranTunggal(page: Page, active: string): Promise<string> {
  await page.goto(`${BASE}/dashboard`, { waitUntil: 'domcontentloaded' });
  await expect(page.locator('header').getByTestId('logo-simpel')).toBeVisible({ timeout: 30000 });
  const asli = await page.evaluate((k) => localStorage.getItem(k), AUTH_TOKEN_KEY);
  expect(asli, 'the storage state carries a real token').toBeTruthy();
  // Every API call carries the real token, so the page loads; only the client-side session is forged.
  await page.route('**/api/v1/**', async (route) => {
    const headers = { ...route.request().headers() };
    if (headers['authorization']) headers['authorization'] = `Bearer ${asli}`;
    await route.fallback({ headers });
  });
  const palsu = forge(active);
  await page.evaluate(
    ([a, r, t, rt]) => {
      localStorage.setItem(a, t);
      localStorage.setItem(r, rt);
    },
    [AUTH_TOKEN_KEY, REFRESH_TOKEN_KEY, palsu, 'refresh-lama'],
  );
  await page.reload({ waitUntil: 'domcontentloaded' });
  await expect(page.locator('header').getByTestId('logo-simpel')).toBeVisible({ timeout: 30000 });
  return palsu;
}

test.describe('Profile menu — switching the active role', () => {
  test.use({ storageState: storageStatePath('admin') });

  test('every assigned role is a button, the active one is marked, and a pick swaps the tokens', async ({ page }) => {
    const palsuAdmin = await masukSebagaiPeranTunggal(page, 'admin');
    let dikirim: { auth?: string; body?: { role?: string; refresh_token?: string } } = {};
    await page.route(ACTIVE_ROLE_URL, async (route) => {
      dikirim = {
        auth: route.request().headers()['authorization'],
        body: route.request().postDataJSON(),
      };
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          access_token: forge('validator_pusat'),
          refresh_token: 'refresh-baru',
          token_type: 'Bearer',
          expires_in: 900,
          active_role: 'validator_pusat',
          assigned_roles: ASSIGNED,
        }),
      });
    });

    await profil(page).click();
    await expect(pilihan(page, 'admin'), 'the role being acted as').toHaveAttribute('aria-checked', 'true');
    await expect(pilihan(page, 'validator_pusat')).toHaveAttribute('aria-checked', 'false');
    await expect(pilihan(page, 'admin'), 'the active role is not a target').toBeDisabled();

    await pilihan(page, 'validator_pusat').click();
    await expect.poll(() => dikirim.body?.role, { timeout: 15000 }).toBe('validator_pusat');
    // The server is asked with the CURRENT access token and the session's refresh token.
    expect(dikirim.auth).toBe(`Bearer ${palsuAdmin}`);
    expect(dikirim.body?.refresh_token).toBe('refresh-lama');

    // The new tokens are stored and the page reloads as the new role.
    // The page reloads right after the tokens are stored, so a read can land in the middle of the navigation
    // ("Execution context was destroyed"); that is not a failure, it is read again until the page is settled.
    await expect
      .poll(() => page.evaluate((k) => localStorage.getItem(k), REFRESH_TOKEN_KEY).catch(() => null), { timeout: 15000 })
      .toBe('refresh-baru');
    await page.waitForLoadState('domcontentloaded');
    await expect(page.locator('header').getByTestId('logo-simpel')).toBeVisible({ timeout: 30000 });
    await profil(page).click();
    await expect(pilihan(page, 'validator_pusat')).toHaveAttribute('aria-checked', 'true');
    await expect(pilihan(page, 'admin')).toHaveAttribute('aria-checked', 'false');
  });

  test('an open tab that sees the new access token already sees the new refresh token', async ({ page }) => {
    // Satker report (2026-12-17): with a Portal tab open, picking Operator Satker landed on the login page and
    // the next login came back as Validator Wilayah. The switch revokes the refresh token it replaces, and the
    // Portal renews as soon as it sees a new `auth_token`, with whatever `refresh_token` holds at that moment.
    // Written access-first, that was the revoked one: the renewal failed and the Portal logged the whole
    // session out. The pair must be written refresh-first so a tab reacting to the access token never pairs
    // it with the old refresh token.
    await masukSebagaiPeranTunggal(page, 'admin');
    await page.route(ACTIVE_ROLE_URL, (route) =>
      route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          access_token: forge('validator_pusat'),
          refresh_token: 'refresh-baru',
          token_type: 'Bearer',
          expires_in: 900,
          active_role: 'validator_pusat',
          assigned_roles: ASSIGNED,
        }),
      }),
    );

    // Another tab on the same origin (same localStorage) that records what it reads when the access token moves.
    const tabLain = await page.context().newPage();
    await tabLain.route('**/__tab-lain', (route) =>
      route.fulfill({ status: 200, contentType: 'text/html', body: '<!doctype html><title>tab lain</title>' }),
    );
    await tabLain.goto(`${BASE}/__tab-lain`);
    await tabLain.evaluate(
      ([a, r]) => {
        const w = window as unknown as { dilihat: (string | null)[] };
        w.dilihat = [];
        window.addEventListener('storage', (e) => {
          if (e.key === a && e.newValue) w.dilihat.push(localStorage.getItem(r));
        });
      },
      [AUTH_TOKEN_KEY, REFRESH_TOKEN_KEY],
    );

    await profil(page).click();
    await pilihan(page, 'validator_pusat').click();
    const dilihat = () => tabLain.evaluate(() => (window as unknown as { dilihat: (string | null)[] }).dilihat);
    await expect.poll(async () => (await dilihat()).length, { timeout: 15000 }).toBeGreaterThan(0);
    expect((await dilihat())[0], 'the refresh token the other tab would renew with').toBe('refresh-baru');
    await tabLain.close();
  });

  test('a switch the server refuses shows its message and leaves the session as it was', async ({ page }) => {
    const palsuAdmin = await masukSebagaiPeranTunggal(page, 'admin');
    await page.route(ACTIVE_ROLE_URL, (route) =>
      route.fulfill({
        status: 409,
        contentType: 'application/json',
        body: JSON.stringify({ error: 'active_role_disabled', message: 'Pergantian role aktif tidak diaktifkan pada lingkungan ini.' }),
      }),
    );
    await profil(page).click();
    await pilihan(page, 'validator_pusat').click();
    await expect(page.getByTestId('role-galat')).toHaveText(/tidak diaktifkan/i, { timeout: 15000 });
    expect(await page.evaluate((k) => localStorage.getItem(k), AUTH_TOKEN_KEY), 'the token is untouched').toBe(palsuAdmin);
    await expect(pilihan(page, 'admin')).toHaveAttribute('aria-checked', 'true');
  });
});

test.describe('Profile menu — nothing is offered that the server would refuse', () => {
  test.use({ storageState: storageStatePath('operator_a') });

  test('with every role already in the token the roles are listed but none is a button', async ({ page }) => {
    // operator_a holds two roles; the CI authenc does not enforce a single active role, so both are in the token.
    await page.goto(`${BASE}/dashboard`, { waitUntil: 'domcontentloaded' });
    await expect(page.locator('header').getByTestId('logo-simpel')).toBeVisible({ timeout: 30000 });
    await profil(page).click();
    await expect(page.getByTestId('daftar-role')).toBeVisible();
    expect(await page.getByTestId('daftar-role').locator('> *').count(), 'the roles are shown').toBeGreaterThanOrEqual(2);
    await expect(page.locator('[data-testid^="role-pilihan-"]'), 'nothing to switch to').toHaveCount(0);
  });
});

test.describe('Profile menu — the employee photo', () => {
  test.use({ storageState: storageStatePath('operator_a') });

  // The photo is kepegawaian data. The frontend may not read it from authenc (only the Portal IAM console may call
  // authenc), so Perlengkapan reads it through its own backend: GET /api/v1/perlengkapan/profil/foto returns `foto`
  // (a MySIMKARI FILE NAME) for the NIP in the validated token. The Portal already shows the same photo in its bar;
  // the Perlengkapan profile button used to show a fixed icon whatever the user.
  const fotoProfil = (foto: string | null) => async (route: import('@playwright/test').Route) => {
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({ success: true, data: { foto }, message: 'ok' }),
    });
  };

  test('an employee with a photo sees it on the profile button and in the menu header', async ({ page }) => {
    await page.route('**/api/v1/perlengkapan/profil/foto', fotoProfil('uji-foto.jpg'));
    // The picture itself is not under test (the media host is another origin): answer with a 1x1 image.
    await page.route('**/app-storage/pegawai/images/**', (route) =>
      route.fulfill({
        contentType: 'image/png',
        body: Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==', 'base64'),
      }),
    );
    await page.goto(`${BASE}/dashboard`, { waitUntil: 'domcontentloaded' });
    await expect(page.locator('header').getByTestId('logo-simpel')).toBeVisible({ timeout: 30000 });
    const tombol = profil(page);
    await expect(tombol.locator('img')).toHaveAttribute('src', /app-storage\/pegawai\/images\/uji-foto\.jpg$/, { timeout: 15000 });
    await tombol.click();
    await expect(page.getByTestId('daftar-role')).toBeVisible();
    await expect(page.locator('[role="menu"] img').first()).toHaveAttribute('src', /uji-foto\.jpg$/);
  });

  test('an employee without a photo keeps the icon', async ({ page }) => {
    await page.route('**/api/v1/perlengkapan/profil/foto', fotoProfil(null));
    await page.goto(`${BASE}/dashboard`, { waitUntil: 'domcontentloaded' });
    await expect(page.locator('header').getByTestId('logo-simpel')).toBeVisible({ timeout: 30000 });
    const tombol = profil(page);
    await expect(tombol).toBeVisible();
    await expect(tombol.locator('img')).toHaveCount(0);
    await expect(tombol.locator('svg')).toHaveCount(1);
  });

  test('a failing profile call does not break the button', async ({ page }) => {
    await page.route('**/api/v1/perlengkapan/profil/foto', (route) =>
      route.fulfill({
        status: 500,
        contentType: 'application/json',
        body: JSON.stringify({ success: false, message: 'boom' }),
      }),
    );
    await page.goto(`${BASE}/dashboard`, { waitUntil: 'domcontentloaded' });
    await expect(page.locator('header').getByTestId('logo-simpel')).toBeVisible({ timeout: 30000 });
    const tombol = profil(page);
    await expect(tombol).toBeVisible();
    await expect(tombol.locator('img')).toHaveCount(0);
    await expect(tombol.locator('svg')).toHaveCount(1);
  });
});

/** The way back that Perlengkapan notes in the tab: the dashboard and when it was noted (it lapses). */
const JALAN_KEMBALI = /^\/perlengkapan\/simpel\/dashboard\|\d+$/;

/** Stand-in for the Portal login. Perlengkapan is tested on its own here, and the real Portal login
 *  takes the note out of the tab as it opens; the stand-in leaves it for the assertion. */
async function portalLoginTiruan(context: BrowserContext): Promise<void> {
  await context.route('**/portal/login', (route) =>
    route.fulfill({
      status: 200,
      contentType: 'text/html',
      body: '<!doctype html><title>Portal</title><p>Portal login</p>',
    }),
  );
}

test.describe('Profile menu — signing out', () => {
  test.use({ storageState: storageStatePath('operator_a') });

  test('Keluar goes to the Portal login and notes the way back to Perlengkapan in the tab', async ({
    page,
    context,
  }) => {
    // The next login used to land on the Portal. The way back now travels in sessionStorage (same origin,
    // same tab), so the Portal login URL carries nothing.
    // The logout call is answered here so the shared storage-state session is not revoked for later specs.
    await page.route('**/api/v1/auth/logout', (route) =>
      route.fulfill({ status: 200, contentType: 'application/json', body: '{}' }),
    );
    await portalLoginTiruan(context);
    await page.goto(`${BASE}/dashboard`, { waitUntil: 'domcontentloaded' });
    await expect(page.locator('header').getByTestId('logo-simpel')).toBeVisible({ timeout: 30000 });
    await profil(page).click();
    await page.getByRole('button', { name: 'Keluar' }).click();
    await page.waitForURL(/\/portal\/login/, { timeout: 15000 });
    const tujuan = new URL(page.url());
    expect(tujuan.pathname).toBe('/portal/login');
    expect(tujuan.search, 'nothing added to the login URL').toBe('');
    expect(await page.evaluate(() => sessionStorage.getItem('post_login_redirect'))).toMatch(JALAN_KEMBALI);
  });
});

test.describe('Login page — "Masuk via Portal"', () => {
  test.use({ storageState: { cookies: [], origins: [] } });

  test('the link goes through the hand-off page, which notes the way back and leaves no step in history', async ({
    page,
    context,
  }) => {
    await portalLoginTiruan(context);
    await page.goto(`${BASE}/login`, { waitUntil: 'domcontentloaded' });
    const masuk = page.getByRole('link', { name: /Masuk via Portal/i });
    await expect(masuk).toBeVisible({ timeout: 30000 });
    expect(await masuk.getAttribute('href')).toBe('/perlengkapan/simpel/masuk-portal');

    await masuk.click();
    await page.waitForURL(/\/portal\/login$/, { timeout: 30000 });
    expect(new URL(page.url()).search, 'nothing added to the login URL').toBe('');
    expect(await page.evaluate(() => sessionStorage.getItem('post_login_redirect'))).toMatch(JALAN_KEMBALI);

    // The hand-off replaced itself: Back returns to the Perlengkapan login, not to the hand-off again.
    await page.goBack();
    await expect(page).toHaveURL(/\/perlengkapan\/simpel\/login$/, { timeout: 30000 });
  });

  test('opened in a new tab (no click on this page), the link still notes the way back in that tab', async ({
    page,
    context,
  }) => {
    // "Open in new tab", a middle click or a copied address load the link target in another tab with its
    // own sessionStorage, and nothing on this page runs. The old link noted the way back on click, so that
    // tab signed in and stayed on the Portal.
    await portalLoginTiruan(context);
    await page.goto(`${BASE}/login`, { waitUntil: 'domcontentloaded' });
    const masuk = page.getByRole('link', { name: /Masuk via Portal/i });
    await expect(masuk).toBeVisible({ timeout: 30000 });
    const tujuan = new URL((await masuk.getAttribute('href')) ?? '', page.url()).toString();

    const tabBaru = await context.newPage();
    await tabBaru.goto(tujuan, { waitUntil: 'domcontentloaded' });
    await tabBaru.waitForURL(/\/portal\/login$/, { timeout: 30000 });
    expect(new URL(tabBaru.url()).search, 'nothing added to the login URL').toBe('');
    expect(await tabBaru.evaluate(() => sessionStorage.getItem('post_login_redirect'))).toMatch(JALAN_KEMBALI);
    expect(
      await page.evaluate(() => sessionStorage.getItem('post_login_redirect')),
      'the first tab is left as it was',
    ).toBeNull();
  });
});
