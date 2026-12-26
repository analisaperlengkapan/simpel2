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
      page.locator('table').getByRole('link', { name: '200000000000000001', exact: true }),
    ).toBeVisible({ timeout: 15000 });
  });

  test('admin creates a user; that user changes their password end-to-end', async ({
    page,
    browser,
  }) => {
    const username = `e2etmp${Date.now()}`;
    const email = `${username}@kejaksaan.go.id`;

    // 1. Create via the real admin modal. The portal generates a random
    //    password for the account and shows it to the admin once.
    await page.goto(`${PORTAL_URL}/portal/admin/users`, { waitUntil: 'domcontentloaded' });
    await page.getByRole('button', { name: /Tambah pengguna/ }).click();
    await expect(page.getByText('Tambah pengguna baru')).toBeVisible({ timeout: 10000 });
    const modal = page.locator('form', { has: page.getByText('Nama pengguna (wajib)') });
    await modal.getByTestId('new-user-username').fill(username);
    await modal.getByTestId('new-user-email').fill(email);
    // Who the account belongs to, and which satker it is scoped to.
    await modal.getByTestId('new-user-nip').fill('199001012015011001');
    await modal.getByTestId('new-user-jabatan').fill('Analis Perlengkapan');
    await modal.getByTestId('new-user-satker').fill('006019999010001KD');
    await page.getByRole('button', { name: 'Buat pengguna' }).click();
    await expect(page.getByText('Pengguna berhasil dibuat')).toBeVisible({ timeout: 15000 });

    // The one-time password: 20 characters from the generator's alphabet, never
    // the fixed literal every account used to share, and the account is marked
    // "must change at first login".
    const tempPassword = (await page.getByTestId('temp-password').innerText()).trim();
    expect(tempPassword).toMatch(/^[A-Za-z0-9!@#$%&*?\-_=+]{20}$/);
    expect(tempPassword).not.toBe('TempPass123!');
    await expect(page.getByText('Pengguna wajib menggantinya saat pertama kali masuk.')).toBeVisible();

    // Backend: the user exists and is enabled.
    const token = await pageToken(page);
    const found = await page.request.get(
      `${AUTHENC_URL}/api/v1/iam/users?search=${username}&page=1&per_page=10`,
      { headers: { Authorization: `Bearer ${token}` } },
    );
    expect(found.status()).toBe(200);
    // ...and carries the identity the form collected (blank fields would have been NULL).
    const foundUser = ((await found.json()).data as Array<Record<string, unknown>>).find(
      (u) => u.username === username,
    );
    expect(foundUser?.nip).toBe('199001012015011001');
    expect(foundUser?.jabatan).toBe('Analis Perlengkapan');
    expect(foundUser?.satker_code).toBe('006019999010001KD');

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

  test('admin provisions a user from MySIMKARI by NIP', async ({ page }) => {
    const nip = '200000000000000009';
    const token = await pageToken(page);

    // The fixture NIP has an employee row but no seeded account. A previous run
    // may have created one; soft-delete it so this test stays repeatable.
    const existing = await page.request.get(
      `${AUTHENC_URL}/api/v1/iam/users?search=${nip}&page=1&per_page=10`,
      { headers: { Authorization: `Bearer ${token}` } },
    );
    for (const user of ((await existing.json()).data ?? []) as Array<{
      id: string;
      username: string;
    }>) {
      if (user.username === nip) {
        await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${user.id}`, {
          headers: { Authorization: `Bearer ${token}` },
        });
      }
    }

    await page.goto(`${PORTAL_URL}/portal/admin/users`, { waitUntil: 'domcontentloaded' });
    await page.getByRole('button', { name: /Tambah pengguna/ }).click();
    await expect(page.getByText('Tambah pengguna baru')).toBeVisible({ timeout: 10000 });

    const modal = page.locator('form', { has: page.getByText('Cari pegawai dari MySIMKARI') });
    await modal.getByTestId('new-user-nip').fill(nip);
    await modal.getByTestId('lookup-pegawai').click();

    const preview = page.getByTestId('pegawai-preview');
    await expect(preview).toBeVisible({ timeout: 15000 });
    await expect(preview.getByText('E2E Pegawai Bandung')).toBeVisible();
    await expect(preview.getByText(/KEJAKSAAN NEGERI BANDUNG/)).toBeVisible();

    // Identity comes from MySIMKARI and is locked; the username is the NIP.
    await expect(modal.getByTestId('new-user-username')).toHaveValue(nip);
    await expect(modal.getByTestId('new-user-username')).toHaveAttribute('readonly', /.*/);
    await expect(modal.getByTestId('new-user-jabatan')).toHaveValue('Operator Satker');
    await expect(modal.getByTestId('new-user-satker')).toHaveValue('0300010');

    await page.getByRole('button', { name: 'Buat pengguna' }).click();
    await expect(page.getByText('Pengguna berhasil dibuat')).toBeVisible({ timeout: 15000 });
    await expect(page.getByTestId('temp-password')).toBeVisible();

    // Backend truth: the account is keyed by NIP and carries the roster's
    // identity, not a retyped copy.
    const found = await page.request.get(
      `${AUTHENC_URL}/api/v1/iam/users?search=${nip}&page=1&per_page=10`,
      { headers: { Authorization: `Bearer ${token}` } },
    );
    expect(found.status()).toBe(200);
    const created = ((await found.json()).data as Array<Record<string, unknown>>).find(
      (u) => u.username === nip,
    );
    expect(created?.nip).toBe(nip);
    expect(created?.nama).toBe('E2E Pegawai Bandung');
    expect(created?.jabatan).toBe('Operator Satker');
    expect(created?.satker_code).toBe('0300010');
  });

  test('lookup finds an existing account under a custom username by its NIP', async ({ page }) => {
    // A second roster row, so this test never touches the NIP the provisioning
    // test creates and deletes.
    const nip = '200000000000000010';
    const token = await pageToken(page);

    // Remove any account that already carries the fixture NIP, whatever its
    // username, so the test can create its own duplicate scenario.
    const existing = await page.request.get(
      `${AUTHENC_URL}/api/v1/iam/users?search=${nip}&page=1&per_page=50`,
      { headers: { Authorization: `Bearer ${token}` } },
    );
    for (const user of ((await existing.json()).data ?? []) as Array<{
      id: string;
      username: string;
      nip?: string | null;
    }>) {
      if (user.username === nip || user.nip === nip) {
        await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${user.id}`, {
          headers: { Authorization: `Bearer ${token}` },
        });
      }
    }

    // A prior admin used a custom username and a different email. The stored
    // NIP is the only link to the employee, so the lookup must find it.
    const created = await page.request.post(`${IAM_ADMIN_URL}/users`, {
      headers: { Authorization: `Bearer ${token}` },
      data: {
        username: 'budi_s',
        email: 'budi_s@kejaksaan.go.id',
        password: 'RahasiaKuat2026',
        first_name: 'Budi',
        last_name: 'Santoso',
        enabled: true,
        nama: 'Budi Santoso',
        nip,
        jabatan: 'Arsiparis',
        satker_code: '0300010',
      },
    });
    expect(created.status()).toBe(201);
    const createdId = ((await created.json()).data as { id: string }).id;

    try {
      await page.goto(`${PORTAL_URL}/portal/admin/users`, { waitUntil: 'domcontentloaded' });
      await page.getByRole('button', { name: /Tambah pengguna/ }).click();
      await expect(page.getByText('Tambah pengguna baru')).toBeVisible({ timeout: 10000 });

      const modal = page.locator('form', { has: page.getByText('Cari pegawai dari MySIMKARI') });
      await modal.getByTestId('new-user-nip').fill(nip);
      await modal.getByTestId('lookup-pegawai').click();

      const preview = page.getByTestId('pegawai-preview');
      await expect(preview).toBeVisible({ timeout: 15000 });
      await expect(preview.getByText('NIP ini sudah memiliki akun')).toBeVisible();
      await expect(page.getByRole('button', { name: 'Buat pengguna' })).toBeDisabled();

      // Clearing the preview must not turn the same NIP into a manual bypass.
      // The backend re-checks a known roster NIP on create, so a fresh
      // username and email cannot add a second account for the employee.
      await modal.getByRole('button', { name: 'Kosongkan dan isi manual' }).click();
      await expect(modal.getByTestId('new-user-nip')).toHaveValue(nip);
      await modal.getByTestId('new-user-username').fill('budi_manual');
      await modal.getByTestId('new-user-email').fill('budi_manual@kejaksaan.go.id');
      await modal.getByTestId('new-user-first-name').fill('Budi');
      await modal.getByTestId('new-user-last-name').fill('Manual');
      await modal.getByTestId('new-user-jabatan').fill('Arsiparis');
      await modal.getByTestId('new-user-satker').fill('0300010');
      await page.getByRole('button', { name: 'Buat pengguna' }).click();
      await expect(page.getByText('NIP ini sudah memiliki akun')).toBeVisible({
        timeout: 15000,
      });

      const afterBypass = await page.request.get(
        `${AUTHENC_URL}/api/v1/iam/users?search=budi_manual&page=1&per_page=50`,
        { headers: { Authorization: `Bearer ${token}` } },
      );
      const manualRows = ((await afterBypass.json()).data ?? []) as Array<{
        username: string;
      }>;
      expect(manualRows.some((user) => user.username === 'budi_manual')).toBe(false);
    } finally {
      const leftover = await page.request.get(
        `${AUTHENC_URL}/api/v1/iam/users?search=budi_manual&page=1&per_page=50`,
        { headers: { Authorization: `Bearer ${token}` } },
      );
      for (const user of ((await leftover.json()).data ?? []) as Array<{
        id: string;
        username: string;
      }>) {
        if (user.username === 'budi_manual') {
          await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${user.id}`, {
            headers: { Authorization: `Bearer ${token}` },
          });
        }
      }
      await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${createdId}`, {
        headers: { Authorization: `Bearer ${token}` },
      });
    }
  });

  test('search follows a renamed manual account', async ({ page }) => {
    const token = await pageToken(page);
    const username = `manual${Date.now()}`;
    const created = await page.request.post(`${IAM_ADMIN_URL}/users`, {
      headers: { Authorization: `Bearer ${token}` },
      data: {
        username,
        email: `${username}@kejaksaan.go.id`,
        password: 'RahasiaKuat2026',
        first_name: 'Budi',
        last_name: 'Santoso',
        enabled: true,
        satker_code: '0100000',
      },
    });
    expect(created.status()).toBe(201);
    const createdId = ((await created.json()).data as { id: string }).id;

    try {
      // A manual account keeps first/last only; the rename must move the
      // searchable name with it instead of leaving the old `nama` behind.
      const updated = await page.request.put(`${AUTHENC_URL}/api/v1/iam/users/${createdId}`, {
        headers: { Authorization: `Bearer ${token}` },
        data: { first_name: 'Budi', last_name: 'Pratama' },
      });
      expect(updated.status()).toBe(200);

      await page.goto(`${PORTAL_URL}/portal/admin/users`, { waitUntil: 'domcontentloaded' });
      const search = page.getByPlaceholder('Cari nama, NIP, atau email');
      await search.fill('Pratama');
      await page.getByRole('button', { name: /Cari/ }).click();
      await expect(page.locator('tr', { hasText: username })).toBeVisible({ timeout: 15000 });

      // The table shows first + last together, so the full name must match
      // even though `nama` is empty for a manual account.
      await search.fill('Budi Pratama');
      await page.getByRole('button', { name: /Cari/ }).click();
      await expect(page.locator('tr', { hasText: username })).toBeVisible({ timeout: 15000 });

      await search.fill('Santoso');
      await page.getByRole('button', { name: /Cari/ }).click();
      await expect(page.locator('tr', { hasText: username })).toHaveCount(0, {
        timeout: 15000,
      });
    } finally {
      await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${createdId}`, {
        headers: { Authorization: `Bearer ${token}` },
      });
    }
  });

  test('manual entry for an employee without a satker is refused', async ({ page }) => {
    const nip = '200000000000000011';
    const token = await pageToken(page);
    const cleanup = async () => {
      const found = await page.request.get(
        `${AUTHENC_URL}/api/v1/iam/users?search=${nip}&page=1&per_page=50`,
        { headers: { Authorization: `Bearer ${token}` } },
      );
      for (const user of ((await found.json()).data ?? []) as Array<{
        id: string;
        nip?: string | null;
      }>) {
        if (user.nip === nip) {
          await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${user.id}`, {
            headers: { Authorization: `Bearer ${token}` },
          });
        }
      }
    };
    await cleanup();

    try {
      await page.goto(`${PORTAL_URL}/portal/admin/users`, { waitUntil: 'domcontentloaded' });
      await page.getByRole('button', { name: /Tambah pengguna/ }).click();
      const modal = page.locator('form', { has: page.getByText('Cari pegawai dari MySIMKARI') });
      await modal.getByTestId('new-user-nip').fill(nip);
      await modal.getByTestId('lookup-pegawai').click();
      await expect(page.getByText('E2E Pegawai Tanpa Satker')).toBeVisible({ timeout: 15000 });
      await expect(page.getByRole('button', { name: 'Buat pengguna' })).toBeDisabled();

      // Clearing the preview must not let the same known employee through with
      // a blank work unit.
      await modal.getByRole('button', { name: 'Kosongkan dan isi manual' }).click();
      const username = `manualnosatker${Date.now()}`;
      await modal.getByTestId('new-user-username').fill(username);
      await modal.getByTestId('new-user-email').fill(`${username}@kejaksaan.go.id`);
      await modal.getByTestId('new-user-first-name').fill('Tanpa');
      await modal.getByTestId('new-user-last-name').fill('Satker');
      await page.getByRole('button', { name: 'Buat pengguna' }).click();
      await expect(modal.getByText('Satker pegawai belum terpetakan')).toBeVisible({
        timeout: 15000,
      });

      const after = await page.request.get(
        `${AUTHENC_URL}/api/v1/iam/users?search=${username}&page=1&per_page=50`,
        { headers: { Authorization: `Bearer ${token}` } },
      );
      const rows = ((await after.json()).data ?? []) as Array<{ username: string }>;
      expect(rows.some((user) => user.username === username)).toBe(false);
    } finally {
      await cleanup();
    }
  });

  test('two concurrent creates for the same NIP leave one account', async ({ page }) => {
    const token = await pageToken(page);
    const nip = '299999999999999999';
    const stamp = Date.now();
    const cleanup = async () => {
      const found = await page.request.get(
        `${AUTHENC_URL}/api/v1/iam/users?search=${nip}&page=1&per_page=50`,
        { headers: { Authorization: `Bearer ${token}` } },
      );
      for (const user of ((await found.json()).data ?? []) as Array<{
        id: string;
        nip?: string | null;
      }>) {
        if (user.nip === nip) {
          await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${user.id}`, {
            headers: { Authorization: `Bearer ${token}` },
          });
        }
      }
    };
    await cleanup();

    try {
      const create = (username: string) =>
        page.request.post(`${IAM_ADMIN_URL}/users`, {
          headers: { Authorization: `Bearer ${token}` },
          data: {
            username,
            email: `${username}@kejaksaan.go.id`,
            password: 'RahasiaKuat2026',
            first_name: 'Race',
            last_name: 'Employee',
            enabled: true,
            satker_code: '0100000',
            nip,
          },
        });
      const responses = await Promise.all([
        create(`racea${stamp}`),
        create(`raceb${stamp}`),
      ]);
      const statuses = responses.map((response) => response.status()).sort();
      expect(statuses).toEqual([201, 409]);
    } finally {
      await cleanup();
    }
  });

  test('creating a roster employee uses the current roster satker', async ({ page }) => {
    const token = await pageToken(page);
    const nip = '200000000000000009';
    const username = `stalesatker${Date.now()}`;
    const cleanup = async () => {
      const found = await page.request.get(
        `${AUTHENC_URL}/api/v1/iam/users?search=${nip}&page=1&per_page=50`,
        { headers: { Authorization: `Bearer ${token}` } },
      );
      for (const user of ((await found.json()).data ?? []) as Array<{
        id: string;
        nip?: string | null;
      }>) {
        if (user.nip === nip) {
          await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${user.id}`, {
            headers: { Authorization: `Bearer ${token}` },
          });
        }
      }
    };
    await cleanup();

    try {
      const response = await page.request.post(`${IAM_ADMIN_URL}/users`, {
        headers: { Authorization: `Bearer ${token}` },
        data: {
          username,
          email: `${username}@kejaksaan.go.id`,
          password: 'RahasiaKuat2026',
          first_name: 'Stale',
          last_name: 'Satker',
          enabled: true,
          // The form captured this before the roster moved the employee.
          satker_code: '9999999',
          nip,
        },
      });
      expect(response.status()).toBe(201);
      const user = (await response.json()).data as { satker_code?: string | null };
      expect(user.satker_code).toBe('0300010');
    } finally {
      await cleanup();
    }
  });

  test('a grouped NIP resolves the roster and cannot create a duplicate', async ({
    page,
  }) => {
    const token = await pageToken(page);
    const nip = '200000000000000009';
    const grouped = '20000000 000000 0009';
    const username = `grouped${Date.now()}`;
    const cleanup = async () => {
      const found = await page.request.get(
        `${AUTHENC_URL}/api/v1/iam/users?search=${nip}&page=1&per_page=50`,
        { headers: { Authorization: `Bearer ${token}` } },
      );
      for (const user of ((await found.json()).data ?? []) as Array<{
        id: string;
        nip?: string | null;
      }>) {
        if (user.nip === nip) {
          await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${user.id}`, {
            headers: { Authorization: `Bearer ${token}` },
          });
        }
      }
    };
    await cleanup();

    try {
      // The lookup normalizes the grouped spelling before the roster query.
      const lookup = await page.request.post(
        `${IAM_ADMIN_URL}/pegawai/lookup`,
        {
          headers: { Authorization: `Bearer ${token}` },
          data: { nip: grouped },
        },
      );
      expect(lookup.status()).toBe(200);
      const pegawai = (await lookup.json()).data as { nip: string; nama: string };
      expect(pegawai.nip).toBe(nip);
      expect(pegawai.nama).toContain('E2E Pegawai Bandung');

      const create = (username: string) =>
        page.request.post(`${IAM_ADMIN_URL}/users`, {
          headers: { Authorization: `Bearer ${token}` },
          data: {
            username,
            email: `${username}@kejaksaan.go.id`,
            password: 'RahasiaKuat2026',
            first_name: 'Grouped',
            last_name: 'Nip',
            enabled: true,
            satker_code: '0300010',
            nip: grouped,
          },
        });
      const first = await create(username);
      expect(first.status()).toBe(201);
      const firstUser = (await first.json()).data as { id: string; nip?: string | null };
      expect(firstUser.nip).toBe(nip);

      // The second create uses the same employee number, grouped differently.
      const second = await create(`${username}b`);
      expect(second.status()).toBe(409);
    } finally {
      await cleanup();
    }
  });

  test('create and lookup exist only behind the domain backend; authenc still decides and audits', async ({
    page,
  }) => {
    const adminToken = await pageToken(page);
    const nip = '200000000000000009';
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
      data: { username: `jalanlama${Date.now()}`, email: 'jalanlama@e2e.test' },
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
    // refuses it, for both operations. The refusal is on record with the operator's name.
    const operator = await loginViaApi(page, OPERATOR_B_USER);
    const operatorHeaders = { Authorization: `Bearer ${operator.access_token}` };
    const refusedUsername = `bukanadmin${Date.now()}`;
    const refused = [
      await page.request.post(`${IAM_ADMIN_URL}/pegawai/lookup`, {
        headers: operatorHeaders,
        data: { nip },
      }),
      await page.request.post(`${IAM_ADMIN_URL}/users`, {
        headers: operatorHeaders,
        data: { username: refusedUsername, email: `${refusedUsername}@e2e.test` },
      }),
    ];
    for (const response of refused) {
      expect(response.status()).toBe(403);
      expect((await response.json()).message).toBeTruthy();
    }
    const refusals = (await auditRows('AUTHZ_FAILURE')).filter(
      (row) => row.username === OPERATOR_B_USER.username && !row.success,
    );
    for (const method of ['LookupPegawai', 'CreateAccount']) {
      const row = refusals.find((r) => r.details?.includes(method));
      expect(row, `${method} refusal must be audited`).toBeTruthy();
      expect(row?.ip_address, 'the caller address must be recorded').toBeTruthy();
    }
    const leaked = await page.request.get(
      `${AUTHENC_URL}/api/v1/iam/users?search=${refusedUsername}&page=1&per_page=10`,
      { headers: { Authorization: `Bearer ${adminToken}` } },
    );
    expect((await leaked.json()).data).toEqual([]);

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
    const search = async (query: string) => {
      const response = await page.request.get(
        `${AUTHENC_URL}/api/v1/iam/users?search=${encodeURIComponent(query)}&page=1&per_page=50`,
        { headers: { Authorization: `Bearer ${token}` } },
      );
      expect(response.status()).toBe(200);
      return ((await response.json()).data ?? []) as Array<{ username: string }>;
    };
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

    // A numeric username must still match even when the account has no NIP.
    const numeric = String(Date.now()).slice(-8);
    const created = await page.request.post(`${IAM_ADMIN_URL}/users`, {
      headers: { Authorization: `Bearer ${token}` },
      data: {
        username: numeric,
        email: `${numeric}@kejaksaan.go.id`,
        password: 'RahasiaKuat2026',
        first_name: 'Numeric',
        last_name: 'User',
        enabled: true,
        satker_code: '0100000',
      },
    });
    expect(created.status()).toBe(201);
    const numericUser = (await created.json()).data as { id: string };
    try {
      expect((await search(numeric)).some((user) => user.username === numeric)).toBe(
        true,
      );
    } finally {
      await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${numericUser.id}`, {
        headers: { Authorization: `Bearer ${token}` },
      });
    }
  });

  test('editing an account to a taken NIP returns 409 and keeps the original', async ({
    page,
  }) => {
    const token = await pageToken(page);
    const stamp = Date.now();
    const nipA = '288888888888888801';
    const nipB = '288888888888888802';
    const usernameA = `nipeditA${stamp}`;
    const usernameB = `nipeditB${stamp}`;
    const cleanupNip = async (nip: string) => {
      const found = await page.request.get(
        `${AUTHENC_URL}/api/v1/iam/users?search=${nip}&page=1&per_page=50`,
        { headers: { Authorization: `Bearer ${token}` } },
      );
      for (const user of ((await found.json()).data ?? []) as Array<{
        id: string;
        nip?: string | null;
      }>) {
        if (user.nip === nip) {
          await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${user.id}`, {
            headers: { Authorization: `Bearer ${token}` },
          });
        }
      }
    };
    await cleanupNip(nipA);
    await cleanupNip(nipB);

    const created: string[] = [];
    try {
      const create = (username: string, nip: string) =>
        page.request.post(`${IAM_ADMIN_URL}/users`, {
          headers: { Authorization: `Bearer ${token}` },
          data: {
            username,
            email: `${username}@kejaksaan.go.id`,
            password: 'RahasiaKuat2026',
            first_name: 'Nip',
            last_name: 'Edit',
            enabled: true,
            satker_code: '0100000',
            nip,
          },
        });
      const responseA = await create(usernameA, nipA);
      const responseB = await create(usernameB, nipB);
      expect(responseA.status()).toBe(201);
      expect(responseB.status()).toBe(201);
      const userA = (await responseA.json()).data as { id: string };
      const userB = (await responseB.json()).data as { id: string; nip?: string | null };
      created.push(userA.id, userB.id);

      // The update trims the padded NIP, then the unique index rejects it.
      const update = await page.request.put(
        `${AUTHENC_URL}/api/v1/iam/users/${userB.id}`,
        {
          headers: { Authorization: `Bearer ${token}` },
          data: { nip: `  ${nipA}  ` },
        },
      );
      expect(update.status()).toBe(409);
      const body = (await update.json()) as { message?: string };
      expect(body.message ?? '').toContain('NIP ini sudah memiliki akun');

      const after = await page.request.get(`${AUTHENC_URL}/api/v1/iam/users/${userB.id}`, {
        headers: { Authorization: `Bearer ${token}` },
      });
      expect(after.status()).toBe(200);
      const afterBody = (await after.json()) as { nip?: string | null };
      expect(afterBody.nip).toBe(nipB);
    } finally {
      for (const id of created) {
        await page.request.delete(`${AUTHENC_URL}/api/v1/iam/users/${id}`, {
          headers: { Authorization: `Bearer ${token}` },
        });
      }
      await cleanupNip(nipA);
      await cleanupNip(nipB);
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
    const username = `e2ereset${Date.now()}`;
    const oldPassword = `E2e-lama-${Date.now()}!`;
    const createResp = await page.request.post(`${IAM_ADMIN_URL}/users`, {
      headers: { Authorization: `Bearer ${token}` },
      data: { username, email: `${username}@e2e.test`, password: oldPassword, enabled: true },
    });
    expect(createResp.status()).toBe(201);
    const created = (await createResp.json()).data;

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

  test('moving an account to another satker cuts the token it already holds', async ({
    page,
  }) => {
    // Bank Aset and friends scope by the satker code carried in the access token, so
    // a token minted before a move would keep showing the old satker's data.
    const token = await pageToken(page);
    const username = `e2emove${Date.now()}`;
    const password = `E2e-pindah-${Date.now()}!`;
    const createResp = await page.request.post(`${IAM_ADMIN_URL}/users`, {
      headers: { Authorization: `Bearer ${token}` },
      data: {
        username,
        email: `${username}@e2e.test`,
        password,
        enabled: true,
        satker_code: '006019999010001KD',
      },
    });
    expect(createResp.status()).toBe(201);
    const created = (await createResp.json()).data;

    const held = await loginViaApi(page, { username, password });
    const meBefore = await page.request.get(`${AUTHENC_URL}/api/v1/auth/me`, {
      headers: { Authorization: `Bearer ${held.access_token}` },
    });
    expect(meBefore.status()).toBe(200);

    // Saving the same satker again is not a move: the token must survive it.
    const same = await page.request.put(`${AUTHENC_URL}/api/v1/iam/users/${created.id}`, {
      headers: { Authorization: `Bearer ${token}` },
      data: { satker_code: '006019999010001KD' },
    });
    expect(same.status()).toBe(200);
    const meSame = await page.request.get(`${AUTHENC_URL}/api/v1/auth/me`, {
      headers: { Authorization: `Bearer ${held.access_token}` },
    });
    expect(meSame.status()).toBe(200);

    // The move itself.
    const move = await page.request.put(`${AUTHENC_URL}/api/v1/iam/users/${created.id}`, {
      headers: { Authorization: `Bearer ${token}` },
      data: { satker_code: '006019999020001KD' },
    });
    expect(move.status()).toBe(200);
    expect((await move.json()).satker_code).toBe('006019999020001KD');
    const meAfter = await page.request.get(`${AUTHENC_URL}/api/v1/auth/me`, {
      headers: { Authorization: `Bearer ${held.access_token}` },
    });
    expect(meAfter.status()).toBe(401);

    // Signing in again gives a token with the new satker.
    const fresh = await loginViaApi(page, { username, password });
    const claims = JSON.parse(
      Buffer.from(fresh.access_token.split('.')[1], 'base64url').toString(),
    );
    expect(claims.satker_code).toBe('006019999020001KD');

    // Cleanup as its own assertion: disable the temp account.
    const disableResp = await page.request.put(`${AUTHENC_URL}/api/v1/iam/users/${created.id}`, {
      headers: { Authorization: `Bearer ${token}` },
      data: { enabled: false },
    });
    expect(disableResp.status()).toBe(200);
  });

  test('role assignment on user detail is real end-to-end (assign → revoke)', async ({
    page,
  }) => {
    // Temp user via the real IAM API so this test owns its fixture.
    const token = await pageToken(page);
    const username = `e2erole${Date.now()}`;
    const createResp = await page.request.post(`${IAM_ADMIN_URL}/users`, {
      headers: { Authorization: `Bearer ${token}` },
      data: {
        username,
        email: `${username}@e2e.test`,
        password: 'TempPass123!',
        enabled: true,
      },
    });
    expect(createResp.status()).toBe(201);
    const created = (await createResp.json()).data;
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
