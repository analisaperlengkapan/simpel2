import { defineConfig, devices } from '@playwright/test';

/**
 * Read environment variables from file.
 * https://github.com/motdotla/dotenv
 */
// require('dotenv').config();

/**
 * E2E_WORKERS: how many specs run at once. Unset keeps today's behaviour (1 on CI, Playwright's default locally).
 *
 * Specs that read or change STATE SHARED ACROSS SPECS (a user's notification inbox and its unread count, the feature
 * list of a role, counted audit rows, the helpdesk queue, the integrasi sync records) must not overlap with anything
 * else, because other specs produce or change the same rows. They are all collected by ONE project,
 * `perlengkapan-admin-bantuan`, and with E2E_WORKERS above 1 it runs on its own, in a phase after the others:
 *
 *   E2E_PHASE=parallel   every project except `perlengkapan-admin-bantuan`, E2E_WORKERS at once
 *   E2E_PHASE=exclusive  only `perlengkapan-admin-bantuan` (and `setup`), one worker
 *
 * tests/e2e/run-phases.sh runs both, always both, so a failure in the first phase never hides the second (a project
 * `dependencies` entry would skip it). Without E2E_PHASE a run keeps the old guard: the exclusive project depends on
 * every other one. infra/scripts/check-e2e-shared-state.py fails the build when a spec that touches shared state is
 * collected anywhere else.
 */
const E2E_WORKERS = Number(process.env.E2E_WORKERS || 0) || undefined;
const RUN_IN_PARALLEL = (E2E_WORKERS ?? 1) > 1;
const WORKER_COUNT = E2E_WORKERS ?? (process.env.CI ? 1 : undefined);
const PHASE = process.env.E2E_PHASE;
const EXCLUSIVE_PROJECT = 'perlengkapan-admin-bantuan';
const PROJECTS_BEFORE_ADMIN = [
  'perlengkapan-smoke',
  'perlengkapan-guards-rbac',
  'perlengkapan-rbac',
  'perlengkapan-ui-rbac',
  'perlengkapan-nav',
  'perlengkapan-kebutuhan',
  'perlengkapan-pakaian',
  'perlengkapan-pengelolaan',
  'perlengkapan-bankaset',
  'perlengkapan-pemakaian-monitoring',
];

/** The projects of this phase (all of them when no phase is named). `setup` belongs to both. */
function projectsOfPhase<T extends { name?: string }>(all: T[]): T[] {
  if (PHASE === 'exclusive') return all.filter((p) => p.name === 'setup' || p.name === EXCLUSIVE_PROJECT);
  if (PHASE === 'parallel') return all.filter((p) => p.name !== EXCLUSIVE_PROJECT);
  return all;
}

/** storageState produced by auth.setup.ts (real authenc login → JWT in localStorage). */
const STORAGE_STATE = 'results/.auth/perlengkapan.json';

/**
 * See https://playwright.dev/docs/test-configuration.
 */
export default defineConfig({
  testDir: '.',
  // Rewrites the saved browser sessions while the suite runs: their tokens live 900 s, the suite no longer does.
  globalSetup: './global-setup.ts',
  testMatch: ['**/*.spec.ts'],
  testIgnore: [
    '**/node_modules/**',
    '**/playwright-report/**',
    '**/test-results/**',
    '**/results/**',
  ],
  /* Files may run in parallel (see E2E_WORKERS); the tests of ONE file always run in order: the workflow specs
     are state machines whose tests build on each other. */
  fullyParallel: false,
  /* Fail the build on CI if you accidentally left test.only in the source code. */
  forbidOnly: !!process.env.CI,
  /* Retry on CI only */
  retries: process.env.CI ? 2 : 0,
  /* One worker on CI until a parallel run is proven (E2E_WORKERS=3 on the runner: ~2 CPU + 6 CPU dind). */
  workers: WORKER_COUNT,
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

    /* Service worker PWA (lihat pwa.spec.ts) menyimpan berkas; di semua spek lain diblokir supaya cache
       tak mengubah hasilnya dan page.route() tetap melihat setiap permintaan. */
    serviceWorkers: 'block',

    /* Collect trace when retrying the failed test. See https://playwright.dev/docs/trace-viewer */
    trace: 'on-first-retry',

    /* Screenshot on failure */
    screenshot: 'only-on-failure',

    /* Video on failure */
    video: 'retain-on-failure',

    /* Maximum time each action can take */
    // API calls made through `request` share this timeout. Three browsers and the backend on one runner stretch the
    // tail of a response, so a parallel run gets twice the time; a single worker keeps 10 s.
    actionTimeout: RUN_IN_PARALLEL ? 20000 : 10000,

    /* Maximum time for navigation */
    navigationTimeout: 30000,
  },

  /* Configure projects by test category */
  projects: projectsOfPhase([
    // Real-auth setup: logs the seeded user in against authenc and writes the
    // JWT into Perlengkapan localStorage, saved as storageState for reuse.
    {
      name: 'setup',
      use: { ...devices['Desktop Chrome'] },
      testMatch: '**/auth.setup.ts',
    },
    // F5-A SMOKE — real-auth merge gate (guards regression #482). Runs against
    // the real e2e stack (docker-compose.e2e.yml). Authenticated specs reuse the
    // storageState from `setup`.
    {
      name: 'perlengkapan-smoke',
      use: { ...devices['Desktop Chrome'], storageState: STORAGE_STATE },
      dependencies: ['setup'],
      testMatch: ['**/guards-smoke.spec.ts', '**/tema.spec.ts', '**/pwa.spec.ts', '**/helpdesk-draf.spec.ts'],
    },
    // F5-C per-role RoleGate regression (#482 guard dedup, beyond the
    // single-route AuthGate smoke). Browser-driven: each test reuses a per-role
    // storageState (real JWT) and asserts the /admin/* gate (client-side
    // is_admin check). Depends on `setup` for the per-role storageState files.
    {
      name: 'perlengkapan-guards-rbac',
      use: { ...devices['Desktop Chrome'] },
      dependencies: ['setup'],
      testMatch: ['**/guards-rbac.spec.ts'],
    },
    // F5-C RBAC data-scoping — server-side enforcement (#66 / #565 / #566).
    // Pure API (no browser, no storageState): each test logs the relevant
    // per-role seed user in against authenc and asserts the backend scopes
    // `bank_aset` correctly. Runs against the real e2e stack with the
    // multi-satker fixture loaded. No `setup` dependency (does its own logins).
    {
      name: 'perlengkapan-rbac',
      use: { ...devices['Desktop Chrome'] },
      testMatch: ['**/rbac-scoping.spec.ts'],
    },
    // F5-C UI-layer data-scoping (Layer-3): the FE bank-aset list must RENDER
    // only the in-scope rows. Browser-driven, per-role storageState; needs the
    // compose FE→BE upstream fix so the WASM's origin-relative API call resolves.
    // The dashboard's drill-down belongs here too: it is the same question (what does each tier
    // see, and what can it narrow to) asked of the home page.
    // So does the feature gate (fitur-memuat.spec.ts): what a role sees while its grants are still on
    // the way, and when they never arrive, is the same question asked of the sidebar and the pages.
    {
      name: 'perlengkapan-ui-rbac',
      use: { ...devices['Desktop Chrome'] },
      dependencies: ['setup'],
      testMatch: [
        '**/rbac-scoping-ui.spec.ts',
        '**/dashboard-berjenjang.spec.ts',
        '**/fitur-memuat.spec.ts',
        '**/ganti-peran.spec.ts',
      ],
    },
    // F5-C route-coverage / navigation reachability (replaces the deleted legacy
    // MOCK ui-*.spec.ts). Real per-role storageState; asserts the authenticated
    // app shell mounts on every feature-module route.
    {
      name: 'perlengkapan-nav',
      use: { ...devices['Desktop Chrome'] },
      dependencies: ['setup'],
      testMatch: ['**/nav-access.spec.ts'],
    },
    // F-E2E E-1 — full Kebutuhan BMN business workflow (operator submit →
    // validator_wilayah forward → validator_pusat approve + cross-satker
    // isolation). Drives the real wired satker-detail UI and asserts status
    // transitions against the backend. Per-role storageState from `setup`;
    // preconditions seeded in tests/fixtures/e2e/seed-multisatker.sql.
    {
      name: 'perlengkapan-kebutuhan',
      use: { ...devices['Desktop Chrome'] },
      dependencies: ['setup'],
      testMatch: ['**/kebutuhan-workflow.spec.ts'],
    },
    // F-E2E E-2 — Pakaian Dinas workflow (validator forwards a satker via the
    // action panel + master/campaign/report pages + role-gating). Per-role
    // storageState from `setup`; preconditions seeded in seed-multisatker.sql.
    {
      name: 'perlengkapan-pakaian',
      use: { ...devices['Desktop Chrome'] },
      dependencies: ['setup'],
      testMatch: ['**/pakaian-workflow.spec.ts', '**/pakaian-cakupan.spec.ts'],
    },
    // F-E2E E-3 — Pengelolaan BMN: Penghapusan full workflow (operator submit
    // → wilayah forward → pusat verify + Generate Konsep SK + PDF download)
    // + Pemakaian list/detail/scoping/revoke-policy. Per-role storageState
    // from `setup`; preconditions seeded in seed-multisatker.sql.
    {
      name: 'perlengkapan-pengelolaan',
      use: { ...devices['Desktop Chrome'] },
      dependencies: ['setup'],
      testMatch: ['**/pengelolaan-workflow.spec.ts'],
    },
    // F-E2E E-4 — Bank Aset (filters/search/sort/detail/sebaran/QR) + Dashboard
    // & global search + Analitik (roadmap create→list) + Notifikasi
    // (per-user inbox read lifecycle + isolation). Per-role storageState from
    // `setup`; preconditions in seed-multisatker.sql (assets) +
    // seed-perlengkapan-workflow.sql (notifikasi).
    {
      name: 'perlengkapan-bankaset',
      use: { ...devices['Desktop Chrome'] },
      dependencies: ['setup'],
      testMatch: ['**/bankaset-analitik-workflow.spec.ts'],
    },
    // Pemakaian BMN monitoring — per-role data scoping on the six monitoring
    // read endpoints (API tiers + the rendered table columns the stakeholder
    // named). Needs the backend + the multi-satker fixture, like the other
    // workflow projects. Per-role storageState from `setup`.
    //
    // This file existed on disk but was matched by NO project, so it never ran:
    // `npx playwright test` only executes specs reachable from a project's
    // `testMatch`. A spec that is never collected is indistinguishable from a
    // spec that passes, which is how 8 scoping assertions sat dark.
    {
      name: 'perlengkapan-pemakaian-monitoring',
      use: { ...devices['Desktop Chrome'] },
      dependencies: ['setup'],
      testMatch: ['**/pemakaian-monitoring.spec.ts'],
    },
    // F-E2E E-5 — Bantuan (panduan/FAQ/helpdesk ticket lifecycle incl. staff
    // status flow), admin workflow config/monitoring, kebutuhan
    // buat (validator_pusat) + laporan exports, pakaian ukuran round-trip,
    // and the negative/RBAC edges. Click-driven navigation (FE-audit lesson:
    // goto()-only specs cannot catch broken links). Clears the final
    // route-coverage debt → the perlengkapan gate is BLOCKING from E-5 on.
    //
    // Also here: the admin Audit Log page's CONTENT (admin-audit-log.spec.ts).
    // guards-rbac only proves who may open it; the page was empty by construction
    // (it read two tables nothing writes) and stayed green until its content was
    // asserted.
    //
    // And the admin "Status Sinkronisasi" page (admin-sync-status.spec.ts): every row agrees with
    // what integrasi's scheduler recorded, and non-admins cannot reach it.
    //
    // And the matrix of Otorisasi & Fitur (otorisasi-audit.spec.ts): the administrator role cannot be emptied,
    // and a change to the matrix is audited.
    {
      name: 'perlengkapan-admin-bantuan',
      use: { ...devices['Desktop Chrome'] },
      dependencies: ['setup', ...(RUN_IN_PARALLEL && !PHASE ? PROJECTS_BEFORE_ADMIN : [])],
      testMatch: [
        '**/admin-bantuan-workflow.spec.ts',
        '**/admin-audit-log.spec.ts',
        '**/admin-sync-status.spec.ts',
        '**/otorisasi-audit.spec.ts',
        // The notification inbox: read flags and the unread count of the seeded users (see the header).
        '**/notifikasi-inbox.spec.ts',
        '**/notifikasi-lonceng.spec.ts',
      ],
    },
  ]),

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
