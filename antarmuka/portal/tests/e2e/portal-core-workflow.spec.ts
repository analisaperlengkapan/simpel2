/**
 * F-E2E E-6 — Portal core workflows (replaces portal-screenshots-e2e.spec.ts).
 *
 * Assertion-based end-to-end coverage of every portal core route with REAL
 * auth + REAL backend state (authenc via the /api proxy — see
 * helpers/real-auth.ts; user creation and the employee lookup go through the
 * domain backend, layanan-perlengkapan). Navigation is driven by CLICKING the app's real
 * sidebar/menu links wherever one exists (FE-audit lesson: goto()-only specs
 * cannot catch broken links), and every workflow asserts BOTH the UI change
 * and the backend state via API cross-checks.
 *
 * E-7 (post-#45-trim) is folded in: the Keycloak-mirror admin pages were
 * DELETED with the trim, and the surviving IAM surface (clients inspection,
 * role assignment on user detail, real audit-log rows) is asserted here —
 * portal route-coverage is BLOCKING from this suite on.
 *
 * Each describe logs in fresh (UI login, real captcha) so no test can poison
 * another test's session; tests that revoke sessions use OPERATOR_B and tests
 * that read shared state use OPERATOR/ADMIN.
 */
import { test, expect, Page } from '@playwright/test';
import {
  ADMIN_USER,
  AUTHENC_URL,
  IAM_ADMIN_URL,
  OPERATOR_B_USER,
  OPERATOR_USER,
  PORTAL_URL,
  loginViaApi,
  loginViaUi,
  pageToken,
  setupAllProxies,
  skipUnlessCaptchaDebug,
} from './helpers/real-auth';

/** Decode a JWT payload without verifying (test-side introspection only). */
function jwtPayload(token: string): Record<string, unknown> {
  return JSON.parse(Buffer.from(token.split('.')[1], 'base64url').toString());
}

/**
 * Click a sidebar menu link by its href and wait for the URL.
 *
 * Must filter to VISIBLE links: `<nav>` renders the whole menu twice — the
 * desktop quick-links plus a `lg:hidden` mobile drawer — and the drawer copy
 * comes first in the DOM, so an unfiltered `.first()` grabs a hidden element
 * and the click times out for every item that isn't a top-bar quick link.
 */
async function clickSidebarLink(page: Page, href: string): Promise<void> {
  await page
    .locator(`aside a[href="${href}"], nav a[href="${href}"]`)
    .locator('visible=true')
    .first()
    .click();
  await page.waitForURL(new RegExp(href.replace(/\//g, '\\/')), { timeout: 15000 });
}

/**
 * Employees the fixture gives no account. An account can only be made for somebody
 * MySIMKARI has, so a test that needs one of its own takes one of these.
 */
const PEGAWAI = {
  bandung: '200000000000000009',
  akunLama: '200000000000000010',
  tanpaSatker: '200000000000000011',
  reset: '200000000000000012',
  pindahan: '200000000000000013',
  tanpaEmail: '200000000000000014',
  nonaktif: '200000000000000015',
};

interface Akun {
  id: string;
  username: string;
  nip: string | null;
  nama: string | null;
  jabatan: string | null;
  email: string;
  satker_code: string;
  roles: string[];
}

const bearer = (token: string) => ({ Authorization: `Bearer ${token}` });

async function searchAccounts(page: Page, token: string, query: string): Promise<Akun[]> {
  const response = await page.request.get(
    `${AUTHENC_URL}/api/v1/iam/users?search=${encodeURIComponent(query)}&page=1&per_page=50`,
    { headers: bearer(token) },
  );
  expect(response.status()).toBe(200);
  return (await response.json()).data ?? [];
}

/** Remove every account of this employee, so a test never meets a previous run's. */
async function removeAccounts(page: Page, token: string, nip: string): Promise<void> {
  for (const akun of await searchAccounts(page, token, nip)) {
    if (akun.nip === nip || akun.username === nip) {
      await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${akun.id}`, {
        headers: bearer(token),
      });
    }
  }
}

/** A fresh account for one employee, through the real IAM route. */
async function createAccount(
  page: Page,
  token: string,
  nip: string,
  password: string,
): Promise<Akun> {
  await removeAccounts(page, token, nip);
  const response = await page.request.post(`${IAM_ADMIN_URL}/users`, {
    headers: bearer(token),
    data: { nip, password },
  });
  expect(response.status()).toBe(201);
  return (await response.json()).data;
}

/** Open the create dialog and look one employee up in it. */
async function lookupInDialog(page: Page, nip: string) {
  await page.goto(`${PORTAL_URL}/portal/admin/users`, { waitUntil: 'domcontentloaded' });
  await page.getByRole('button', { name: 'Tambah pengguna' }).click();
  const dialog = page.getByRole('dialog', { name: 'Tambah pengguna' });
  await dialog.getByTestId('new-user-nip').fill(nip);
  await dialog.getByTestId('lookup-pegawai').click();
  const preview = dialog.getByTestId('pegawai-preview');
  await expect(preview).toBeVisible({ timeout: 15000 });
  return { dialog, preview, buat: dialog.getByRole('button', { name: 'Buat pengguna' }) };
}

test.describe('Portal core — operator', () => {
  let getCaptchaAnswer: () => string | null;

  test.beforeEach(async ({ page }) => {
    ({ getCaptchaAnswer } = await setupAllProxies(page));
    await skipUnlessCaptchaDebug(page.request);
    await loginViaUi(page, OPERATOR_USER, getCaptchaAnswer);
  });

  test('dashboard shows real profile data and hides admin stats', async ({ page }) => {
    await expect(page).toHaveURL(/\/portal\/dashboard/);

    // Hero card renders the JWT-derived identity of the seeded operator.
    await expect(page.getByText('E2E Operator Jakpus').first()).toBeVisible({ timeout: 15000 });

    // "Ringkasan Akun" comes from a real GET /api/v1/auth/me — the seeded
    // email proves the fetch happened (not a placeholder render).
    await expect(page.getByText('Ringkasan akun')).toBeVisible();
    await expect(page.getByText('200000000000000001@kejaksaan.go.id')).toBeVisible({
      timeout: 15000,
    });

    // Non-admin must not see the admin-only stats section.
    await expect(page.getByText('Statistik sistem')).toHaveCount(0);
  });

  test('sidebar drives apps, notifications, settings, profile (click navigation)', async ({
    page,
  }) => {
    // Apps — static registry. SIMPEL is one application, named without a
    // version (the legacy v1 was removed on 2026-11-16), and its card is the
    // launch link.
    await clickSidebarLink(page, '/portal/apps');
    await expect(page.getByPlaceholder('Cari aplikasi')).toBeVisible({ timeout: 15000 });
    // Anchor the name assertions on the CARD, not on loose page text: a bare
    // `getByText` matched a hidden footer label first once, and the assertion
    // failed on the footer while the card it meant to check was present.
    const simpelCard = page.locator('a[href="/perlengkapan/simpel"]');
    await expect(simpelCard).toBeVisible();
    await expect(simpelCard).toContainText('SIMPEL');
    await expect(simpelCard).not.toContainText(/SIMPEL v\d/);
    await expect(page.locator('a[href^="/perlengkapan/simpel/v1"]')).toHaveCount(0);
    // The card opens in a new tab, so launching the app does not tear down the
    // portal.
    await expect(simpelCard).toHaveAttribute('target', '_blank');

    // Notifications — the notifikasi service is NOT part of the portal e2e
    // stack, so the page must show the HONEST unavailable/empty state and
    // must never fabricate items (the old mock generator produced
    // "Pembaruan Sistem"/"Peringatan Keamanan" rows — regression guard).
    await clickSidebarLink(page, '/portal/notifications');
    await expect(
      page.getByRole('heading', { name: 'Notifikasi', exact: true }),
    ).toBeVisible({ timeout: 15000 });
    await expect(
      page.getByText(/Notifikasi tidak tersedia|Tidak ada notifikasi/),
    ).toBeVisible({ timeout: 15000 });
    await expect(page.getByText('Pembaruan Sistem')).toHaveCount(0);
    await expect(page.getByText('Peringatan Keamanan')).toHaveCount(0);

    // Settings — account security and the theme choice. Who the account belongs to is on the profile page.
    await clickSidebarLink(page, '/portal/settings');
    await expect(page.getByRole('heading', { name: 'Pengaturan' })).toBeVisible({
      timeout: 15000,
    });
    await expect(page.getByRole('heading', { name: 'Kata sandi' })).toBeVisible();
    await expect(page.getByRole('group', { name: 'Tema' })).toBeVisible();

    // Profile — real /me fetch (NIP + satker fields from the seed).
    await clickSidebarLink(page, '/portal/profile');
    await expect(page.getByRole('heading', { name: 'Profil pengguna' })).toBeVisible({
      timeout: 15000,
    });
    await expect(page.getByText('E2E Operator Jakpus').first()).toBeVisible({ timeout: 15000 });
    await expect(page.locator('main').getByText('200000000000000001').first()).toBeVisible();
  });

  test('passkeys page lists credentials from the real WebAuthn API', async ({ page }) => {
    // The list fetch must succeed against the real backend (empty is fine —
    // asserting the response proves the wiring, not just the heading).
    const [credsResponse] = await Promise.all([
      page.waitForResponse(
        (resp) =>
          resp.url().includes('/api/v1/auth/webauthn/credentials') &&
          resp.request().method() === 'GET',
        { timeout: 15000 },
      ),
      clickSidebarLink(page, '/portal/passkeys'),
    ]);
    expect(credsResponse.status()).toBe(200);
    await expect(page.getByRole('heading', { name: 'Kelola passkey' })).toBeVisible({
      timeout: 15000,
    });
  });

  test('menu hides administration for non-admin; direct admin URL is forbidden', async ({
    page,
  }) => {
    // The RBAC-aware menu must not offer the admin section at all.
    await expect(page.locator('a[href="/portal/admin"]')).toHaveCount(0);
    await expect(page.locator('a[href="/portal/admin/users"]')).toHaveCount(0);

    // Direct URL access renders the ForbiddenPage (client gate; the iam-api
    // enforces server-side on every /api/v1/iam call).
    await page.goto(`${PORTAL_URL}/portal/admin/users`, { waitUntil: 'domcontentloaded' });
    await expect(page.getByText('Akses ditolak')).toBeVisible({ timeout: 15000 });

    // Regression for the double-base navigate() bug: "Kembali ke Dasbor"
    // must land on /portal/dashboard, not /portal/portal/dashboard.
    await page.getByRole('link', { name: /Kembali ke Dasbor/ }).click();
    await page.waitForURL(/\/portal\/dashboard$/, { timeout: 15000 });
    await expect(page.getByText('Ringkasan akun')).toBeVisible({ timeout: 15000 });
  });
});

test.describe('Portal core — sessions self-service (operator_b)', () => {
  let getCaptchaAnswer: () => string | null;

  test.beforeEach(async ({ page }) => {
    ({ getCaptchaAnswer } = await setupAllProxies(page));
    await skipUnlessCaptchaDebug(page.request);
    await loginViaUi(page, OPERATOR_B_USER, getCaptchaAnswer);
  });

  test('lists own sessions, terminates another session, current is protected', async ({
    page,
  }) => {
    // Mint a SECOND session for the same user via the API — its sid comes
    // from the returned JWT, giving a deterministic termination target.
    const second = await loginViaApi(page, OPERATOR_B_USER);
    const secondSid = String(jwtPayload(second.access_token).sid);
    expect(secondSid).toBeTruthy();

    await clickSidebarLink(page, '/portal/sessions');
    await expect(page.getByRole('heading', { name: 'Sesi aktif' })).toBeVisible({
      timeout: 15000,
    });

    // The current (UI) session is badged; the API-minted one is terminable.
    await expect(page.getByText('Sesi ini')).toBeVisible({ timeout: 15000 });
    const secondRow = page.locator(`[data-session-id="${secondSid}"]`);
    await expect(secondRow).toBeVisible({ timeout: 15000 });

    await secondRow.getByRole('button', { name: 'Hentikan' }).click();
    await expect(page.getByText('Sesi berhasil dihentikan')).toBeVisible({ timeout: 15000 });
    await expect(secondRow).toHaveCount(0);

    // Backend state: the terminated sid is gone from the authoritative list.
    const token = await pageToken(page);
    const listResp = await page.request.get(`${AUTHENC_URL}/api/v1/auth/sessions`, {
      headers: { Authorization: `Bearer ${token}` },
    });
    expect(listResp.status()).toBe(200);
    const sessions = (await listResp.json()).sessions as Array<{ id: string; is_current: boolean }>;
    expect(sessions.some((s) => s.id === secondSid)).toBe(false);

    // The CURRENT session must refuse self-termination (logout is the way).
    const currentSid = String(jwtPayload(token).sid);
    const delCurrent = await page.request.delete(
      `${AUTHENC_URL}/api/v1/auth/sessions/${currentSid}`,
      { headers: { Authorization: `Bearer ${token}` } },
    );
    expect(delCurrent.status()).toBe(400);
  });

  test('cannot terminate another user\'s session (404, existence not leaked)', async ({
    page,
  }) => {
    // A session belonging to OPERATOR (different user).
    const foreign = await loginViaApi(page, OPERATOR_USER);
    const foreignSid = String(jwtPayload(foreign.access_token).sid);

    const token = await pageToken(page);
    const resp = await page.request.delete(
      `${AUTHENC_URL}/api/v1/auth/sessions/${foreignSid}`,
      { headers: { Authorization: `Bearer ${token}` } },
    );
    expect(resp.status()).toBe(404);

    // The foreign session must still be alive for its owner.
    const foreignList = await page.request.get(`${AUTHENC_URL}/api/v1/auth/sessions`, {
      headers: { Authorization: `Bearer ${foreign.access_token}` },
    });
    expect(foreignList.status()).toBe(200);
    const sessions = (await foreignList.json()).sessions as Array<{ id: string }>;
    expect(sessions.some((s) => s.id === foreignSid)).toBe(true);
  });

  test('logout clears the session locally and returns to the login page', async ({ page }) => {
    // Draf Helpdesk Perlengkapan yang diketik akun ini tak boleh tertinggal untuk orang berikutnya di tab ini.
    await page.evaluate(() =>
      sessionStorage.setItem('simpel_helpdesk_draf', ['akun', 'normal', 'Subjek pribadi', 'Isi pribadi'].join('\u001f')),
    );
    await page.getByRole('button', { name: 'Keluar' }).click();

    // Back at the (inline or routed) login screen with storage cleared.
    await expect(page.getByText('Masuk ke sistem')).toBeVisible({ timeout: 15000 });
    await expect
      .poll(() => page.evaluate(() => window.localStorage.getItem('auth_token')), {
        timeout: 10000,
      })
      .toBeNull();
    expect(
      await page.evaluate(() => sessionStorage.getItem('simpel_helpdesk_draf')),
      'draf Helpdesk tertinggal sesudah keluar dari Portal',
    ).toBeNull();
  });

  test('cross-tab: logout in one tab signs the other tab out', async ({ page, context }) => {
    // Second tab, same context (shared localStorage → storage events fire).
    const page2 = await context.newPage();
    await setupAllProxies(page2);
    await page2.goto(`${PORTAL_URL}/portal/dashboard`, { waitUntil: 'domcontentloaded' });
    await expect(page2.getByText('Ringkasan akun')).toBeVisible({ timeout: 20000 });

    await page.getByRole('button', { name: 'Keluar' }).click();
    await expect(page.getByText('Masuk ke sistem')).toBeVisible({ timeout: 15000 });

    // The cross-tab storage listener must sign tab 2 out as well.
    await expect(page2.getByText('Masuk ke sistem')).toBeVisible({ timeout: 20000 });
    await page2.close();
  });
});

test.describe('Portal core — admin (IAM users/roles/audit)', () => {
  let getCaptchaAnswer: () => string | null;

  test.beforeEach(async ({ page }) => {
    ({ getCaptchaAnswer } = await setupAllProxies(page));
    await skipUnlessCaptchaDebug(page.request);
    await loginViaUi(page, ADMIN_USER, getCaptchaAnswer);
  });

  test('dashboard shows admin stats matching the real IAM stats API', async ({ page }) => {
    await expect(page.getByRole('heading', { name: 'Statistik sistem' })).toBeVisible({ timeout: 15000 });

    const token = await pageToken(page);
    const statsResp = await page.request.get(`${AUTHENC_URL}/api/v1/iam/admin/stats`, {
      headers: { Authorization: `Bearer ${token}` },
    });
    expect(statsResp.status()).toBe(200);
    const stats = await statsResp.json();
    expect(stats.total_users).toBeGreaterThan(0);

    // The rendered stats section shows the same number the API returns.
    await expect(
      page
        .locator('section', { hasText: 'Statistik sistem' })
        .getByText(String(stats.total_users), { exact: true })
        .first(),
    ).toBeVisible({ timeout: 15000 });
  });

  test('admin overview + users list render real IAM data (click navigation)', async ({
    page,
  }) => {
    await clickSidebarLink(page, '/portal/admin');
    await expect(page.getByRole('heading', { name: 'Ringkasan administrasi' })).toBeVisible({
      timeout: 15000,
    });

    // Overview nav card → users management.
    // visible=true for the same reason as clickSidebarLink: the mobile drawer
    // renders a hidden copy of this link earlier in the DOM.
    await page.locator('a[href="/portal/admin/users"]').locator('visible=true').first().click();
    await page.waitForURL(/\/portal\/admin\/users/, { timeout: 15000 });
    await expect(page.getByRole('heading', { name: 'Manajemen pengguna' })).toBeVisible({
      timeout: 15000,
    });

    // Search for a seeded fixture user — the row comes from the real
    // GET /api/v1/iam/users, not a static render.
    await page.getByPlaceholder('Cari nama, NIP, atau email').fill('200000000000000001');
    await page.getByRole('button', { name: /Cari/ }).click();
    await expect(
      page.locator('table').getByRole('link', { name: 'E2E Operator Jakpus', exact: true }),
    ).toBeVisible({ timeout: 15000 });
  });

  test('admin creates a user; that user changes their password end-to-end', async ({
    page,
    browser,
  }) => {
    const username = PEGAWAI.bandung;
    const token = await pageToken(page);
    await removeAccounts(page, token, username);

    // 1. Create via the real admin dialog. The NIP is the only thing there is to
    //    type; the rest is shown for the admin to check.
    const { dialog, preview, buat } = await lookupInDialog(page, username);
    await expect(preview).toContainText('E2E Pegawai Bandung');
    await expect(preview).toContainText('Operator Satker');
    await expect(preview).toContainText('KEJAKSAAN NEGERI BANDUNG (0300010)');
    await expect(preview).toContainText('Penata / III/c');
    await expect(preview).toContainText('200000000000000009@kejaksaan.go.id');
    await expect(preview).toContainText('081200000009');
    await expect(dialog.locator('input, select, textarea')).toHaveCount(1);
    await buat.click();
    await expect(page.getByText('Pengguna berhasil dibuat')).toBeVisible({ timeout: 15000 });

    // The one-time password: 20 characters from the generator's alphabet, never
    // the fixed literal every account used to share, and the account is marked
    // "must change at first login".
    const tempPassword = (await page.getByTestId('temp-password').innerText()).trim();
    expect(tempPassword).toMatch(/^[A-Za-z0-9!@#$%&*?\-_=+]{20}$/);
    expect(tempPassword).not.toBe('TempPass123!');
    await expect(page.getByText('Pengguna wajib menggantinya saat pertama kali masuk.')).toBeVisible();

    // Backend truth: the account is keyed by NIP and carries the roster's identity.
    const foundUser = (await searchAccounts(page, token, username)).find(
      (u) => u.username === username,
    );
    expect(foundUser).toMatchObject({
      nip: username,
      nama: 'E2E Pegawai Bandung',
      jabatan: 'Operator Satker',
      satker_code: '0300010',
      email: '200000000000000009@kejaksaan.go.id',
    });

    // 2. The new user logs in (fresh context) and changes their password
    //    through the real Ubah Kata Sandi form.
    const ctx2 = await browser.newContext();
    const page2 = await ctx2.newPage();
    const { getCaptchaAnswer: captcha2 } = await setupAllProxies(page2);
    const newPassword = `E2e-baru-${Date.now()}!`;

    await page2.goto(`${PORTAL_URL}/portal/login`, { waitUntil: 'domcontentloaded' });
    await expect(page2.getByText('Masuk ke sistem')).toBeVisible({ timeout: 30000 });
    const toggle2 = page2.getByText('Atau masuk dengan kata sandi');
    if (await toggle2.isVisible({ timeout: 3000 }).catch(() => false)) {
      await toggle2.click();
    }
    await expect(page2.locator('#captcha-title')).toBeVisible({ timeout: 15000 });
    await expect.poll(() => captcha2(), { timeout: 10000 }).toBeTruthy();
    await page2.locator('#username').fill(username);
    await page2.locator('#password').fill(tempPassword);
    await page2.locator('input[placeholder="Teks pada gambar"]').fill(captcha2()!);
    await Promise.all([
      page2.waitForResponse((r) => r.url().includes('/api/captcha/verify'), { timeout: 15000 }),
      page2.locator('.captcha-container button', { hasText: 'Kirim' }).click(),
    ]);
    await page2.waitForTimeout(500);
    const loginBtn2 = page2.getByRole('button', { name: /Masuk ke Portal/i });
    await expect(loginBtn2).toBeEnabled({ timeout: 10000 });
    const [loginResp2] = await Promise.all([
      page2.waitForResponse(
        (r) => r.url().includes('/login') && r.request().method() === 'POST',
        { timeout: 15000 },
      ),
      loginBtn2.click(),
    ]);
    expect(loginResp2.status()).toBe(200);
    // An account an admin just created carries the temporary password, so the
    // server must tell the client to force the change.
    expect((await loginResp2.json()).require_password_change).toBe(true);
    await page2.waitForURL(/\/(dashboard|password)/, { timeout: 15000 });
    await page2.goto(`${PORTAL_URL}/portal/password`, { waitUntil: 'domcontentloaded' });
    await expect(page2.getByRole('heading', { name: 'Ubah kata sandi' })).toBeVisible({
      timeout: 15000,
    });
    const pwInputs = page2.locator('form input[type="password"]');
    await pwInputs.nth(0).fill(tempPassword);
    await pwInputs.nth(1).fill(newPassword);
    await pwInputs.nth(2).fill(newPassword);
    const [changeResp] = await Promise.all([
      page2.waitForResponse(
        (r) => r.url().includes('/api/v1/auth/me/password') && r.request().method() === 'POST',
        { timeout: 15000 },
      ),
      page2.locator('form button[type="submit"]').click(),
    ]);
    expect(changeResp.status()).toBeLessThan(300);
    await expect(page2.getByText(/Kata sandi berhasil diubah/)).toBeVisible({ timeout: 15000 });
    await ctx2.close();

    // 3. Backend truth: the NEW password works, the OLD one is dead.
    const newLogin = await loginViaApi(page, { username, password: newPassword });
    expect(newLogin.access_token).toBeTruthy();
    // loginViaApi asserts 200, so the negative check goes through the raw API.
    const staleChallenge = await page.request.post(`${AUTHENC_URL}/api/captcha/challenge`, {
      data: { challenge_type: 'text_recognition', difficulty: 2 },
    });
    const staleId = (await staleChallenge.json()).challenge_id;
    const staleAnswer = (
      await (await page.request.get(`${AUTHENC_URL}/api/captcha/debug/${staleId}`)).json()
    ).answer;
    const staleVerify = await (
      await page.request.post(`${AUTHENC_URL}/api/captcha/verify`, {
        data: { challenge_id: staleId, answer: staleAnswer, session_id: `stale_${Date.now()}` },
      })
    ).json();
    const oldLogin = await page.request.post(`${AUTHENC_URL}/api/v1/auth/login`, {
      data: {
        username,
        password: tempPassword,
        realm: 'master',
        captcha_token: staleVerify.token,
      },
    });
    expect(oldLogin.status()).toBe(401);

    // 4. Admin disables the temp account (cleanup that is itself a test).
    await page.goto(`${PORTAL_URL}/portal/admin/users`, { waitUntil: 'domcontentloaded' });
    await page.getByPlaceholder('Cari nama, NIP, atau email').fill(username);
    await page.getByRole('button', { name: /Cari/ }).click();
    const row = page.locator('tr', { hasText: username });
    await expect(row).toBeVisible({ timeout: 15000 });
    await row.getByRole('button', { name: 'Nonaktifkan' }).click();
    await expect(page.getByText('Pengguna dinonaktifkan')).toBeVisible({ timeout: 15000 });
  });

  test('an employee who already has an account is led to it, not given a second one', async ({
    page,
  }) => {
    const nip = PEGAWAI.akunLama;
    const token = await pageToken(page);
    const akun = await createAccount(page, token, nip, 'RahasiaKuat2026');
    try {
      const { preview, buat } = await lookupInDialog(page, nip);
      const halangan = preview.getByTestId('pegawai-halangan');
      await expect(halangan).toContainText('Pegawai ini sudah memiliki akun.');
      await expect(halangan.getByRole('link', { name: 'Buka detail pengguna' })).toHaveAttribute(
        'href',
        `/portal/admin/users/${akun.id}`,
      );
      await expect(buat).toBeDisabled();

      // The dialog only explains; the server is what refuses. The same number
      // grouped the way people write it is still the same employee.
      for (const spelled of [nip, '20000000 000000 0010']) {
        const again = await page.request.post(`${IAM_ADMIN_URL}/users`, {
          headers: bearer(token),
          data: { nip: spelled, password: 'RahasiaKuat2026' },
        });
        expect(again.status()).toBe(409);
        expect((await again.json()).message).toContain('NIP ini sudah memiliki akun');
      }
    } finally {
      await removeAccounts(page, token, nip);
    }
  });

  test('an employee MySIMKARI has incomplete or inactive gets no account', async ({ page }) => {
    const token = await pageToken(page);
    for (const [nip, alasan] of [
      [PEGAWAI.tanpaSatker, 'Satker pegawai'],
      [PEGAWAI.nonaktif, 'berstatus tidak aktif di MySIMKARI'],
    ]) {
      const { preview, buat } = await lookupInDialog(page, nip);
      await expect(preview.getByTestId('pegawai-halangan')).toContainText(alasan);
      await expect(buat).toBeDisabled();
      const response = await page.request.post(`${IAM_ADMIN_URL}/users`, {
        headers: bearer(token),
        data: { nip, password: 'RahasiaKuat2026' },
      });
      expect(response.status()).toBe(400);
      expect((await response.json()).message).toContain(alasan);
      expect(await searchAccounts(page, token, nip)).toEqual([]);
    }

    // Nobody by that number: said so, and there is nothing to fill in instead.
    await page.goto(`${PORTAL_URL}/portal/admin/users`, { waitUntil: 'domcontentloaded' });
    await page.getByRole('button', { name: 'Tambah pengguna' }).click();
    const dialog = page.getByRole('dialog', { name: 'Tambah pengguna' });
    await dialog.getByTestId('new-user-nip').fill('299999999999999999');
    await dialog.getByTestId('new-user-nip').press('Enter');
    await expect(dialog.getByText('NIP 299999999999999999 tidak ditemukan di MySIMKARI.')).toBeVisible({
      timeout: 15000,
    });
    await expect(dialog.getByRole('button', { name: 'Buat pengguna' })).toBeDisabled();
    await expect(dialog.locator('input, select, textarea')).toHaveCount(1);

    // Esc closes the dialog.
    await page.keyboard.press('Escape');
    await expect(dialog).toHaveCount(0);
  });

  test('whatever a request types about the person is ignored: MySIMKARI decides', async ({
    page,
  }) => {
    const nip = PEGAWAI.tanpaEmail;
    const token = await pageToken(page);
    await removeAccounts(page, token, nip);
    try {
      const { preview } = await lookupInDialog(page, nip);
      // No address on record: the stand-in is shown, and said to be one.
      await expect(preview.getByTestId('email-pengganti')).toBeVisible();

      const response = await page.request.post(`${IAM_ADMIN_URL}/users`, {
        headers: bearer(token),
        data: {
          nip,
          password: 'RahasiaKuat2026',
          username: 'ketikan',
          email: 'ketikan@example.com',
          nama: 'Nama Ketikan',
          jabatan: 'Jabatan Ketikan',
          satker_code: '0100000',
        },
      });
      expect(response.status()).toBe(201);
      const akun = (await response.json()).data as Akun;
      expect(akun).toMatchObject({
        username: nip,
        nip,
        nama: 'E2E Pegawai Tanpa Email',
        jabatan: 'Arsiparis',
        satker_code: '0300010',
        email: `${nip}@kejaksaan.go.id`,
      });

      // Nor afterwards: the update route takes no identity field, and says so.
      for (const data of [
        { nama: 'Nama Ketikan' },
        { email: 'ketikan@example.com' },
        { satker_code: '0100000' },
        { nip: PEGAWAI.reset },
      ]) {
        const update = await page.request.put(`${AUTHENC_URL}/api/v1/iam/users/${akun.id}`, {
          headers: bearer(token),
          data,
        });
        expect(update.status(), JSON.stringify(data)).toBe(400);
        expect((await update.json()).message).toContain('MySIMKARI');
      }

      // The person cannot rename the account either.
      const own = await loginViaApi(page, { username: nip, password: 'RahasiaKuat2026' });
      const rename = await page.request.put(`${AUTHENC_URL}/api/v1/auth/me`, {
        headers: bearer(own.access_token),
        data: { display_name: 'Nama Ketikan', email: 'ketikan@example.com' },
      });
      expect(rename.status()).toBe(405);
      const after = await page.request.get(`${AUTHENC_URL}/api/v1/iam/users/${akun.id}`, {
        headers: bearer(token),
      });
      expect(await after.json()).toMatchObject({
        nama: 'E2E Pegawai Tanpa Email',
        email: `${nip}@kejaksaan.go.id`,
        satker_code: '0300010',
      });
    } finally {
      await removeAccounts(page, token, nip);
    }
  });

  test('two concurrent creates for the same NIP leave one account', async ({ page }) => {
    const token = await pageToken(page);
    const nip = PEGAWAI.reset;
    await removeAccounts(page, token, nip);
    try {
      const create = () =>
        page.request.post(`${IAM_ADMIN_URL}/users`, {
          headers: bearer(token),
          data: { nip, password: 'RahasiaKuat2026' },
        });
      const responses = await Promise.all([create(), create()]);
      expect(responses.map((r) => r.status()).sort()).toEqual([201, 409]);
      expect(await searchAccounts(page, token, nip)).toHaveLength(1);
    } finally {
      await removeAccounts(page, token, nip);
    }
  });

  test('create and lookup exist only behind the domain backend; authenc still decides and audits', async ({
    page,
  }) => {
    const adminToken = await pageToken(page);
    // Nobody else's fixture: that no account appears for it is part of the test.
    const nip = PEGAWAI.pindahan;
    const startedAt = new Date(Date.now() - 5_000).toISOString();
    const auditRows = async (eventType: string) => {
      const response = await page.request.get(
        `${AUTHENC_URL}/api/v1/iam/audit-logs?event_type=${eventType}` +
          `&from_date=${encodeURIComponent(startedAt)}&per_page=200`,
        { headers: { Authorization: `Bearer ${adminToken}` } },
      );
      expect(response.status()).toBe(200);
      return (await response.json()).data as Array<{
        username: string | null;
        ip_address: string | null;
        details: string | null;
        success: boolean;
      }>;
    };

    // The old way in is gone, even for an administrator.
    const oldCreate = await page.request.post(`${AUTHENC_URL}/api/v1/iam/users`, {
      headers: { Authorization: `Bearer ${adminToken}` },
      data: { nip },
    });
    expect(oldCreate.status()).toBe(405);
    const oldLookup = await page.request.post(`${AUTHENC_URL}/api/v1/iam/pegawai/lookup`, {
      headers: { Authorization: `Bearer ${adminToken}` },
      data: { nip },
    });
    expect(oldLookup.status()).toBe(404);

    // Nobody signed in: refused before authenc is asked anything.
    const anonymous = await page.request.post(`${IAM_ADMIN_URL}/pegawai/lookup`, {
      data: { nip },
    });
    expect(anonymous.status()).toBe(401);

    // An operator is signed in, so the domain backend forwards the call and authenc
    // refuses it, for every operation. The refusal is on record with the operator's name.
    const operator = await loginViaApi(page, OPERATOR_B_USER);
    const operatorHeaders = { Authorization: `Bearer ${operator.access_token}` };
    await removeAccounts(page, adminToken, nip);
    const anyAccount = '00000000-0000-4000-8000-00000000c0de';
    const refused = [
      await page.request.post(`${IAM_ADMIN_URL}/pegawai/lookup`, {
        headers: operatorHeaders,
        data: { nip },
      }),
      await page.request.post(`${IAM_ADMIN_URL}/users`, {
        headers: operatorHeaders,
        data: { nip },
      }),
      await page.request.post(`${IAM_ADMIN_URL}/users/${anyAccount}/mysimkari`, {
        headers: operatorHeaders,
        data: { nip },
      }),
    ];
    for (const response of refused) {
      expect(response.status()).toBe(403);
      expect((await response.json()).message).toBeTruthy();
    }
    const refusals = (await auditRows('AUTHZ_FAILURE')).filter(
      (row) => row.username === OPERATOR_B_USER.username && !row.success,
    );
    for (const method of ['LookupPegawai', 'CreateAccount', 'SyncAccount']) {
      const row = refusals.find((r) => r.details?.includes(method));
      expect(row, `${method} refusal must be audited`).toBeTruthy();
      expect(row?.ip_address, 'the caller address must be recorded').toBeTruthy();
    }
    expect(await searchAccounts(page, adminToken, nip)).toEqual([]);

    // The administrator's lookup answers, and leaves its own audit row.
    const lookup = await page.request.post(`${IAM_ADMIN_URL}/pegawai/lookup`, {
      headers: { Authorization: `Bearer ${adminToken}` },
      data: { nip },
    });
    expect(lookup.status()).toBe(200);
    const row = (await auditRows('USER_LOOKUP')).find(
      (r) => r.username === ADMIN_USER.username && r.details?.includes(nip),
    );
    expect(row, 'the lookup must be audited').toBeTruthy();
    expect(row?.success).toBe(true);
    expect(row?.ip_address).toBeTruthy();
  });

  test('search accepts reordered names and grouped NIPs', async ({ page }) => {
    const token = await pageToken(page);
    const search = (query: string) => searchAccounts(page, token, query);
    expect(
      (await search('Jakpus Operator')).some(
        (user) => user.username === '200000000000000001',
      ),
    ).toBe(true);
    expect(
      (await search('20000000 000000 0001')).some(
        (user) => user.username === '200000000000000001',
      ),
    ).toBe(true);
  });

  test('the detail page shows MySIMKARI data without a field to type it in, and refreshes it', async ({
    page,
  }) => {
    const nip = PEGAWAI.reset;
    const token = await pageToken(page);
    const akun = await createAccount(page, token, nip, 'RahasiaKuat2026');
    try {
      await page.goto(`${PORTAL_URL}/portal/admin/users/${akun.id}`, {
        waitUntil: 'domcontentloaded',
      });
      const data = page.getByTestId('data-pegawai');
      await expect(data).toContainText('E2E Pegawai Reset', { timeout: 15000 });
      await expect(data).toContainText(nip);
      await expect(data).toContainText('Arsiparis');
      await expect(data).toContainText('KEJAKSAAN NEGERI BANDUNG (0300010)');
      await expect(data).toContainText('081200000012');
      await expect(page.locator('main').locator('input, select, textarea')).toHaveCount(0);
      await expect(page.getByText('belum pernah masuk')).toBeVisible();

      await page.getByTestId('perbarui-mysimkari').click();
      await expect(page.getByText('Data akun diperbarui dari MySIMKARI')).toBeVisible({
        timeout: 15000,
      });

      await loginViaApi(page, { username: nip, password: 'RahasiaKuat2026' });
      await page.reload({ waitUntil: 'domcontentloaded' });
      await expect(page.getByText(/terakhir masuk \d/)).toBeVisible({ timeout: 15000 });

      // Switching the account off and on is what the admin does decide here.
      await page.getByTestId('ubah-status-akun').click();
      await expect(page.getByText('Akun dinonaktifkan')).toBeVisible({ timeout: 15000 });
      await expect(page.getByTestId('suspend-user-explicit')).toBeVisible();
      await page.getByTestId('ubah-status-akun').click();
      await expect(page.getByText('Akun diaktifkan')).toBeVisible({ timeout: 15000 });
    } finally {
      await removeAccounts(page, token, nip);
    }
  });

  test('an account without a NIP says so and offers the employee to link', async ({ page }) => {
    // Such accounts can no longer be made, so this one is an existing account whose
    // answer is stripped of its NIP on the way to the page.
    const nip = PEGAWAI.reset;
    const token = await pageToken(page);
    const akun = await createAccount(page, token, nip, 'RahasiaKuat2026');
    try {
      await page.route(`**/api/v1/iam/users/${akun.id}`, async (route) => {
        const response = await route.fetch();
        await route.fulfill({ response, json: { ...(await response.json()), nip: null } });
      });
      await page.goto(`${PORTAL_URL}/portal/admin/users/${akun.id}`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(
        page.getByText('Akun ini belum terhubung ke pegawai MySIMKARI'),
      ).toBeVisible({ timeout: 15000 });
      await expect(page.getByTestId('perbarui-mysimkari')).toHaveCount(0);
      const hubungkan = page.getByTestId('hubungkan-akun');
      await expect(hubungkan).toBeDisabled();

      // Its own employee is not "somebody else's account".
      await page.getByTestId('new-user-nip').fill(nip);
      await page.getByTestId('lookup-pegawai').click();
      await expect(page.getByTestId('pegawai-preview')).toBeVisible({ timeout: 15000 });
      await expect(hubungkan).toBeEnabled();
      // Somebody who has an account already is.
      await page.getByTestId('new-user-nip').fill(OPERATOR_USER.username);
      await expect(hubungkan).toBeDisabled();
      await page.getByTestId('lookup-pegawai').click();
      await expect(page.getByTestId('pegawai-halangan')).toContainText('sudah memiliki akun', {
        timeout: 15000,
      });
      await expect(hubungkan).toBeDisabled();

      await page.getByTestId('new-user-nip').fill(nip);
      await page.getByTestId('lookup-pegawai').click();
      await expect(hubungkan).toBeEnabled({ timeout: 15000 });
      await hubungkan.click();
      await expect(page.getByText('Akun terhubung ke pegawai MySIMKARI')).toBeVisible({
        timeout: 15000,
      });
    } finally {
      await page.unrouteAll({ behavior: 'ignoreErrors' });
      await removeAccounts(page, token, nip);
    }
  });

  test('roles page lists the real IAM roles', async ({ page }) => {
    await clickSidebarLink(page, '/portal/admin/roles');
    await expect(
      page.getByRole('heading', { name: 'Manajemen peran & hak akses' }),
    ).toBeVisible({ timeout: 15000 });

    // The four platform roles come from the seeded authenc.roles table.
    for (const role of ['admin', 'operator_satker', 'validator_wilayah', 'validator_pusat']) {
      await expect(page.getByText(role, { exact: true }).first()).toBeVisible({
        timeout: 15000,
      });
    }
  });

  test('audit page renders against the real audit-logs API', async ({ page }) => {
    const [auditResp] = await Promise.all([
      page.waitForResponse(
        (resp) =>
          resp.url().includes('/api/v1/iam/audit-logs') && resp.request().method() === 'GET',
        { timeout: 15000 },
      ),
      clickSidebarLink(page, '/portal/admin/audit'),
    ]);
    expect(auditResp.status()).toBe(200);
    await expect(page.getByRole('heading', { name: 'Jejak audit' })).toBeVisible({
      timeout: 15000,
    });

    // The audit trail is REAL now (PgAuditLogStore is injected and the
    // monitored-path prefixes match the mounted routes): the logins this
    // suite already performed must be recorded. Writes are async
    // (tokio::spawn), so poll briefly.
    const token = await pageToken(page);
    await expect
      .poll(
        async () => {
          const resp = await page.request.get(
            `${AUTHENC_URL}/api/v1/iam/audit-logs?per_page=5`,
            { headers: { Authorization: `Bearer ${token}` } },
          );
          if (resp.status() !== 200) return -1;
          const body = await resp.json();
          return Number(body.total);
        },
        { timeout: 20000 },
      )
      .toBeGreaterThan(0);
  });

  test('clients page lists the seeded OAuth2 client + read-only detail', async ({
    page,
  }) => {
    await clickSidebarLink(page, '/portal/admin/clients');
    await expect(
      page.getByRole('heading', { name: 'Manajemen klien OAuth2' }),
    ).toBeVisible({ timeout: 15000 });

    // The seeded `perlengkapan` client comes from the real GET
    // /api/v1/iam/clients (the old handler silently returned []).
    await expect(page.getByText('perlengkapan', { exact: true }).first()).toBeVisible({
      timeout: 15000,
    });

    // Detail page renders the same client read-only (id from the BE list).
    const token = await pageToken(page);
    const listResp = await page.request.get(`${AUTHENC_URL}/api/v1/iam/clients`, {
      headers: { Authorization: `Bearer ${token}` },
    });
    expect(listResp.status()).toBe(200);
    const clients = await listResp.json();
    expect(clients.length).toBeGreaterThan(0);
    const client = clients.find((c: { client_id: string }) => c.client_id === 'perlengkapan');
    expect(client).toBeTruthy();

    await page.goto(`${PORTAL_URL}/portal/admin/clients/${client.id}`, {
      waitUntil: 'domcontentloaded',
    });
    await expect(page.getByText('Konfigurasi klien')).toBeVisible({ timeout: 15000 });
    await expect(page.getByText('SIMPEL Perlengkapan').first()).toBeVisible({
      timeout: 15000,
    });
  });

  test('admin resets a password from the detail page: one-time panel, forced change', async ({
    page,
  }) => {
    // Temp user via the real IAM API so this test owns its fixture.
    const token = await pageToken(page);
    const username = PEGAWAI.reset;
    const oldPassword = `E2e-lama-${Date.now()}!`;
    const created = await createAccount(page, token, username, oldPassword);

    // UI: user detail -> Kredensial -> Reset Kata Sandi. The button used to send an
    // empty body and always answered 422.
    await page.goto(`${PORTAL_URL}/portal/admin/users/${created.id}`, {
      waitUntil: 'domcontentloaded',
    });
    await page.getByRole('button', { name: /Kredensial/ }).click();
    await page.getByRole('button', { name: /Reset kata sandi/ }).click();
    await expect(page.getByText('Kata sandi berhasil direset')).toBeVisible({ timeout: 15000 });
    const resetPassword = (await page.getByTestId('temp-password').innerText()).trim();
    expect(resetPassword).toMatch(/^[A-Za-z0-9!@#$%&*?\-_=+]{20}$/);
    await expect(page.getByText('Pengguna wajib menggantinya saat pertama kali masuk.')).toBeVisible();

    // Backend truth: the shown password is the real one, and it forces a change.
    const login = await loginViaApi(page, { username, password: resetPassword });
    const claims = JSON.parse(Buffer.from(login.access_token.split('.')[1], 'base64url').toString());
    expect(claims.require_password_change).toBe(true);

    // The panel holds the only copy: a second reset is refused while it is open and
    // leaves the shown password untouched.
    await page.getByRole('button', { name: /Reset kata sandi/ }).click();
    await expect(page.getByText(/Salin dulu kata sandi sementara/)).toBeVisible();
    expect((await page.getByTestId('temp-password').innerText()).trim()).toBe(resetPassword);

    // Cleanup as its own assertion: disable the temp account.
    const disableResp = await page.request.put(`${AUTHENC_URL}/api/v1/iam/users/${created.id}`, {
      headers: { Authorization: `Bearer ${token}` },
      data: { enabled: false },
    });
    expect(disableResp.status()).toBe(200);
  });

  test('an account moved to another satker loses the token it already holds', async ({ page }) => {
    // Bank Aset and friends scope by the satker code carried in the access token, so
    // a token minted before a move would keep showing the old satker's data.
    const token = await pageToken(page);
    const username = PEGAWAI.bandung; // 0300010
    const password = `E2e-pindah-${Date.now()}!`;
    await removeAccounts(page, token, PEGAWAI.pindahan);
    const akun = await createAccount(page, token, username, password);
    const sync = (data: object) =>
      page.request.post(`${IAM_ADMIN_URL}/users/${akun.id}/mysimkari`, {
        headers: bearer(token),
        data,
      });
    try {
      const held = await loginViaApi(page, { username, password });
      const me = () =>
        page.request.get(`${AUTHENC_URL}/api/v1/auth/me`, { headers: bearer(held.access_token) });
      expect((await me()).status()).toBe(200);

      // A refresh that moves nothing is not a move: the token must survive it.
      expect((await sync({})).status()).toBe(200);
      expect((await me()).status()).toBe(200);

      // An employee who has an account already cannot be given this one as well.
      const taken = await sync({ nip: OPERATOR_USER.username });
      expect(taken.status()).toBe(409);
      expect((await me()).status(), 'a refused link signs nobody out').toBe(200);

      // Linked to somebody of another satker: the old token is dead at once, and
      // nothing of the first employee is left on the account.
      const move = await sync({ nip: '20000000 000000 0013' });
      expect(move.status()).toBe(200);
      expect((await move.json()).data).toMatchObject({
        username,
        nip: PEGAWAI.pindahan,
        nama: 'E2E Pegawai Pindahan',
        satker_code: '0200020',
        email: '200000000000000013@kejaksaan.go.id',
      });
      expect((await me()).status()).toBe(401);

      // Signing in again gives a token with the new satker.
      const fresh = await loginViaApi(page, { username, password });
      expect(jwtPayload(fresh.access_token).satker_code).toBe('0200020');
    } finally {
      await removeAccounts(page, token, username);
      await removeAccounts(page, token, PEGAWAI.pindahan);
    }
  });

  test('role assignment on user detail is real end-to-end (assign → revoke)', async ({
    page,
  }) => {
    // Temp user via the real IAM API so this test owns its fixture.
    const token = await pageToken(page);
    const created = await createAccount(page, token, PEGAWAI.pindahan, 'TempPass123!');
    expect(created.roles).toEqual([]);

    // UI: user detail → Pemetaan Peran → Tetapkan operator_satker.
    await page.goto(`${PORTAL_URL}/portal/admin/users/${created.id}`, {
      waitUntil: 'domcontentloaded',
    });
    await page.getByRole('button', { name: 'Peran', exact: true }).click();
    const roleRow = page.locator('[data-role-name="operator_satker"]');
    await expect(roleRow).toBeVisible({ timeout: 15000 });
    await roleRow.getByRole('button', { name: 'Tetapkan' }).click();
    await expect(page.getByText('Peran permanen berhasil ditetapkan')).toBeVisible({
      timeout: 15000,
    });
    // The screen says the grant is permanent, not just that it exists.
    await expect(roleRow.getByTestId('masa-peran')).toHaveText('Permanen', { timeout: 15000 });

    // BE: the assignment is persisted on the same relation login reads.
    const afterAssign = await page.request.get(
      `${AUTHENC_URL}/api/v1/iam/users/${created.id}`,
      { headers: { Authorization: `Bearer ${token}` } },
    );
    expect(afterAssign.status()).toBe(200);
    expect((await afterAssign.json()).roles).toContain('operator_satker');

    // UI: turn it into a temporary grant ending on a chosen date (23.59 WIB); the screen shows it
    // and the server holds exactly that end.
    const akhir = new Date(Date.now() + 30 * 24 * 3600 * 1000).toISOString().slice(0, 10);
    await roleRow.getByTestId('jenis-peran').selectOption('sementara');
    await roleRow.getByTestId('tanggal-peran').fill(akhir.split('-').reverse().join('/'));
    await roleRow.getByTestId('tetapkan-peran').click();
    await expect(page.getByText('Peran sementara berhasil ditetapkan')).toBeVisible({
      timeout: 15000,
    });
    await expect(roleRow.getByTestId('masa-peran')).toContainText('Sementara · sampai', {
      timeout: 15000,
    });
    await expect(roleRow.getByTestId('masa-peran')).toContainText('23.59 WIB');
    const grants = await page.request.get(
      `${AUTHENC_URL}/api/v1/iam/users/${created.id}/role-grants`,
      { headers: { Authorization: `Bearer ${token}` } },
    );
    expect(grants.status()).toBe(200);
    const grant = (await grants.json()).find((g: { role: string }) => g.role === 'operator_satker');
    expect(grant.active).toBe(true);
    // 23:59:59 WIB = 16:59:59 UTC on the chosen date.
    expect(grant.valid_until).toMatch(new RegExp(`^${akhir}T16:59:59`));

    // UI: revoke it again; BE confirms the removal.
    await roleRow.getByRole('button', { name: 'Cabut' }).click();
    await expect(page.getByText('Peran berhasil dicabut')).toBeVisible({ timeout: 15000 });
    const afterRemove = await page.request.get(
      `${AUTHENC_URL}/api/v1/iam/users/${created.id}`,
      { headers: { Authorization: `Bearer ${token}` } },
    );
    expect((await afterRemove.json()).roles).not.toContain('operator_satker');

    // Cleanup as its own assertion: disable the temp account.
    const disableResp = await page.request.put(
      `${AUTHENC_URL}/api/v1/iam/users/${created.id}`,
      {
        headers: { Authorization: `Bearer ${token}` },
        data: { enabled: false },
      },
    );
    expect(disableResp.status()).toBe(200);
  });
});

test.describe('Portal core — public MFA pages', () => {
  test('mfa verify + backup-verify render the real (temp-token) flow pages', async ({
    page,
  }) => {
    await setupAllProxies(page);

    // Without a temp token both pages must render their honest state — a
    // Leptos-rendered flow page, not a blank mount or crash. Assert the page's
    // OWN heading: "an h1 is visible" also passes on the 404 fallback, which is
    // exactly what these routes served while their paths were unmatchable.
    await page.goto(`${PORTAL_URL}/portal/mfa/verify`, { waitUntil: 'domcontentloaded' });
    await expect(
      page.getByRole('heading', { name: 'Verifikasi dua langkah' }),
    ).toBeVisible({ timeout: 30000 });
    await expect(page.getByText('Halaman tidak ditemukan')).toHaveCount(0);

    await page.goto(`${PORTAL_URL}/portal/mfa/backup-verify`, { waitUntil: 'domcontentloaded' });
    await expect(
      page.getByRole('heading', { name: 'Masuk dengan kode cadangan' }),
    ).toBeVisible({ timeout: 30000 });
    await expect(page.getByText('Halaman tidak ditemukan')).toHaveCount(0);
  });
});

test.describe('Portal core — login is recorded (last_login_at)', () => {
  test.beforeEach(async ({ page }) => {
    await setupAllProxies(page);
    await skipUnlessCaptchaDebug(page.request);
  });

  test('a completed login stamps last_login_at, visible to the admin', async ({ page }) => {
    // `authenc.users.last_login_at` was never written for ANY login path, so "who has ever signed in" had
    // to be guessed from the audit log. A real login must leave a recent timestamp on the user.
    const startedAt = Date.now();
    await loginViaApi(page, OPERATOR_B_USER);

    const admin = await loginViaApi(page, ADMIN_USER);
    const found = await page.request.get(
      `${AUTHENC_URL}/api/v1/iam/users?search=${OPERATOR_B_USER.username}&page=1&per_page=10`,
      { headers: { Authorization: `Bearer ${admin.access_token}` } },
    );
    expect(found.status()).toBe(200);
    const user = ((await found.json()).data as Array<Record<string, unknown>>).find(
      (u) => u.username === OPERATOR_B_USER.username,
    );
    expect(user, 'operator_b must be listed').toBeTruthy();
    expect(user?.last_login_at, 'last_login_at must be set by the login').toBeTruthy();
    const stamp = Date.parse(String(user?.last_login_at));
    // Not older than this test (minus a little clock skew between the runner and the database).
    expect(stamp).toBeGreaterThan(startedAt - 30_000);
  });
});
