import { defineConfig, devices } from '@playwright/test';

/**
 * Read environment variables from file.
 * https://github.com/motdotla/dotenv
 */
// require('dotenv').config();

/**
 * See https://playwright.dev/docs/test-configuration.
 */
export default defineConfig({
  testDir: '.',
  testMatch: ['**/*.spec.ts'],
  testIgnore: [
    '**/node_modules/**',
    '**/playwright-report/**',
    '**/test-results/**',
    '**/results/**',
  ],
  /* Files may run in parallel (see E2E_WORKERS); the tests of ONE file always run in order. */
  fullyParallel: false,
  /* Fail the build on CI if you accidentally left test.only in the source code. */
  forbidOnly: !!process.env.CI,
  /* Retry on CI only */
  retries: process.env.CI ? 2 : 0,
  /* One worker on CI. E2E_WORKERS (the perlengkapan setting) is NOT read here: the portal specs share state that a
     parallel run would break. portal-auth-e2e.spec.ts makes deliberate failed logins, and authenc answers
     `captcha_required` after several failures, so every other spec that logs in from the same address would be
     refused (the first staging run of v0.1.6-rc1 died of exactly that); portal-core-workflow.spec.ts creates
     users and changes passwords. Raise it only with E2E_PORTAL_WORKERS after isolating those. */
  workers: Number(process.env.E2E_PORTAL_WORKERS || 0) || (process.env.CI ? 1 : undefined),
  /* Reporter to use. See https://playwright.dev/docs/test-reporters */
  reporter: [
    ['html', { outputFolder: 'playwright-report' }],
    ['junit', { outputFile: 'results/junit.xml' }],
    ['list'],
  ],
  /* Shared settings for all the projects below. See https://playwright.dev/docs/api/class-testoptions. */
  use: {
    /* Base URL to use in actions like `await page.goto('/')`. */
    baseURL: process.env.FRONTEND_URL || process.env.BASE_URL || 'http://localhost:8080',

    /* Service worker PWA (lihat portal-pwa.spec.ts) menyimpan berkas; di semua spek lain diblokir supaya cache
       tak mengubah hasilnya dan page.route() tetap melihat setiap permintaan. */
    serviceWorkers: 'block',

    /* Collect trace when retrying the failed test. See https://playwright.dev/docs/trace-viewer */
    trace: 'on-first-retry',

    /* Screenshot on failure */
    screenshot: 'only-on-failure',

    /* Video on failure */
    video: 'retain-on-failure',

    /* Maximum time each action can take */
    actionTimeout: 10000,

    /* Maximum time for navigation */
    navigationTimeout: 30000,
  },

  /* Configure projects by test category.
   *
   * `portal-chromium` + `portal-core` are the CI gate (e2e-portal job): real
   * portal FE auth + core-route workflows (captcha via debug endpoint, /api/**
   * proxied to authenc by page.route) — need only portal + authenc. The other
   * specs need MORE than the portal stack and are split into their own
   * non-gating projects so the gate's stack matches what it runs:
   *   - portal-cross-app  (auth-login-flow): REAL cross-app SSO, portal →
   *     perlengkapan via the same-origin JWT. Runs in the e2e-portal-cross-app
   *     job against the single-origin `cross-app-ingress` (both FEs + /api on
   *     one origin, mirroring the prod Istio VS); baseURL is that ingress
   *     (BASE_URL env).
   *   - portal-integration (integrasi-authenc-e2e): gRPC against
   *     layanan-integrasi → needs that service up (backend integration).
   * (portal-screenshots was deleted in F-E2E E-6: screenshots are failure
   * artifacts, not tests.)
   */
  projects: [
    {
      name: 'portal-chromium',
      use: { ...devices['Desktop Chrome'] },
      testMatch: ['**/portal-auth-e2e.spec.ts', '**/portal-login-tema.spec.ts', '**/portal-pwa.spec.ts'],
    },
    // F-E2E E-6 — portal core workflows: dashboard (real /me + admin stats),
    // click-driven sidebar navigation, sessions self-service lifecycle,
    // admin users/roles/audit, RBAC negatives, logout + cross-tab.
    {
      name: 'portal-core',
      use: { ...devices['Desktop Chrome'] },
      testMatch: [
        '**/portal-core-workflow.spec.ts',
        '**/portal-notification-bell.spec.ts',
        '**/portal-header.spec.ts',
        '**/portal-mobile.spec.ts',
        '**/portal-skors-tegas.spec.ts',
        '**/portal-peran-dari-token-bersama.spec.ts',
      ],
    },
    {
      name: 'portal-cross-app',
      use: { ...devices['Desktop Chrome'] },
      testMatch: ['**/auth-login-flow.spec.ts'],
    },
    {
      name: 'portal-integration',
      use: { ...devices['Desktop Chrome'] },
      testMatch: ['**/integrasi-authenc-e2e.spec.ts'],
    },
  ],

  /* Run your local dev server before starting the tests */
  // webServer: {
  //   command: 'npm run start',
  //   url: 'http://127.0.0.1:8080',
  //   reuseExistingServer: !process.env.CI,
  // },

  /* Global timeout for each test */
  timeout: 60000,

  /* Expect timeout */
  expect: {
    timeout: 5000,
  },

  /* Output folder for test artifacts */
  outputDir: 'test-results/',
});
