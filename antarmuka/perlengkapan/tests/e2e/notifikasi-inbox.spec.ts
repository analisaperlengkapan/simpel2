/**
 * Notifikasi — the per-user inbox, its read lifecycle and cross-user isolation.
 *
 * Moved out of bankaset-analitik-workflow.spec.ts: these tests read and change STATE SHARED ACROSS SPECS (the
 * unread/read flags and the unread count of operator_a's inbox, "Tandai semua dibaca" marks every row read) and
 * count on the seeded rows being unread when they start. notifikasi-lonceng.spec.ts (the bell) marks the same rows read and
 * every workflow spec produces notifications for these users, so with E2E_WORKERS above 1 this file must run
 * while nothing else does. It is collected by `perlengkapan-admin-bantuan`, the project that runs alone in its own
 * phase (see playwright.config.ts and infra/scripts/check-e2e-shared-state.py).
 *
 * ORDER MATTERS inside that project: it runs on ONE worker and Playwright runs the files of a project in
 * alphabetical order, so this file must sort BEFORE notifikasi-lonceng.spec.ts. The bell file used to be called
 * notifikasi-bell ("bell" sorts before "inbox"), so it ran first, marked N1/N2 read, and the first test below failed in the exclusive phase.
 * infra/scripts/check-e2e-shared-state.py holds the order.
 */
import { test, expect, type Page } from "@playwright/test";
import { storageStatePath, tokenFor, PERLENGKAPAN_API_URL } from "./helpers/real-auth";

const BASE = "/perlengkapan/simpel";
const API = `${PERLENGKAPAN_API_URL}/api/v1/perlengkapan`;

/** Seeded notifikasi UUIDs (seed-perlengkapan-workflow.sql section 9). */
const N1 = "f1000000-0000-4f00-8f00-0000000c0001"; // operator_a, unread
const N2 = "f1000000-0000-4f00-8f00-0000000c0002"; // operator_a, unread
const N3 = "f1000000-0000-4f00-8f00-0000000c0003"; // operator_a, already read
const N4 = "f1000000-0000-4f00-8f00-0000000c0004"; // operator_b, unread

/** The authenticated app shell has mounted (not bounced to the portal login). */
const shell = (page: Page) => page.locator("header").getByTestId("logo-simpel");

// ---------------------------------------------------------------------------
// Notifikasi — per-user inbox, read lifecycle, cross-user isolation
// ---------------------------------------------------------------------------
test.describe("Notifikasi — inbox read lifecycle", () => {
  test.use({ storageState: storageStatePath("operator_a") });

  test("inbox lists this user rows only, and the unread filter hides the read one", async ({ page }) => {
    await page.goto(`${BASE}/notifikasi`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await expect(page.getByRole("heading", { name: "Notifikasi" }).first()).toBeVisible();

    await expect(page.getByText("E2E Notifikasi Satu").first()).toBeVisible({ timeout: 20000 });
    await expect(page.getByText("E2E Notifikasi Dua").first()).toBeVisible();
    await expect(page.getByText("E2E Notifikasi Terbaca").first()).toBeVisible();
    // Per-user isolation: operator_b's row must never appear here.
    await expect(page.getByText("E2E Notifikasi Operator B")).toHaveCount(0);

    // "Hanya yang belum dibaca" re-queries with unread_only=true.
    await page.getByRole("checkbox").check();
    await expect(page.getByText("E2E Notifikasi Terbaca")).toHaveCount(0, { timeout: 20000 });
    await expect(page.getByText("E2E Notifikasi Satu").first()).toBeVisible();
  });

  test("Tandai semua dibaca drives every row read in the backend", async ({ page, request }) => {
    const token = await tokenFor(request, "operator_a");

    // GET /notifikasi/unread-count -> ApiResponse<UnreadCountResponse> = { data: { count } }
    const unreadCount = async () => {
      const res = await request.get(`${API}/notifikasi/unread-count`, {
        headers: { Authorization: `Bearer ${token}` },
      });
      expect(res.ok(), `unread-count -> ${res.status()}`).toBeTruthy();
      return (await res.json()).data.count as number;
    };

    await page.goto(`${BASE}/notifikasi`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await expect(page.getByText("E2E Notifikasi Satu").first()).toBeVisible({ timeout: 20000 });

    await page.getByRole("button", { name: "Tandai semua dibaca" }).click();

    // Backend truth: this user's inbox drains to zero unread.
    await expect.poll(unreadCount, { timeout: 20000 }).toBe(0);

    // …and operator_b's own unread row is untouched (mark_all_read is per-user).
    const tokenB = await tokenFor(request, "operator_b");
    const resB = await request.get(`${API}/notifikasi/unread-count`, {
      headers: { Authorization: `Bearer ${tokenB}` },
    });
    expect(resB.ok(), `operator_b unread-count -> ${resB.status()}`).toBeTruthy();
    const unreadB = (await resB.json()).data.count as number;
    expect(unreadB, "operator_b's unread survives operator_a's mark-all").toBeGreaterThan(0);
  });

  test("a user cannot mark another user notification read (ownership enforced)", async ({ request }) => {
    // mark_as_read is keyed on (id, claims.user_id) — `notifikasi/api.rs:124`
    // passes the token's user_id and the UPDATE is `WHERE id=$1 AND user_id=$2`
    // (`in_app.rs:172`), so operator_b patching operator_a's N1 must be a no-op.
    //
    // Asserted as "B's PATCH did not CHANGE N1", never as "N1 is unread": the
    // sibling test above clicks "Tandai semua dibaca" and legitimately drains
    // operator_a's whole inbox, so an absolute `read === false` here is only
    // true when this file runs out of order. Compare before/after instead.
    const tokenA = await tokenFor(request, "operator_a");
    const readStateOfN1 = async (): Promise<boolean | undefined> => {
      const listed = await request.get(`${API}/notifikasi?limit=100&offset=0&unread_only=false`, {
        headers: { Authorization: `Bearer ${tokenA}` },
      });
      const rows: Array<{ id: string; read: boolean }> = (await listed.json()).data ?? [];
      return rows.find((r) => r.id === N1)?.read;
    };

    const before = await readStateOfN1();
    expect(before, "N1 must be visible in operator_a's inbox for this test to mean anything").toBeDefined();

    const tokenB = await tokenFor(request, "operator_b");
    const res = await request.patch(`${API}/notifikasi/${N1}/read`, {
      headers: { Authorization: `Bearer ${tokenB}` },
    });

    // Either an explicit rejection or a silent no-op — never a cross-user write.
    if (res.ok()) {
      expect(await readStateOfN1(), "cross-user PATCH must not mutate N1").toBe(before);
    } else {
      expect(res.status()).toBeGreaterThanOrEqual(400);
    }
  });
});

// The inbox showed ONE page of 50 and stopped: a user with more notifications than
// that could never reach the older ones (the fixture row of "operator_b" sank below the
// first page on staging for exactly this reason). approver_satker has 55, newest
// first, so the 55th is reachable only through "Muat lebih banyak".
test.describe("Notifikasi — the inbox pages past the first page", () => {
  test.use({ storageState: storageStatePath("approver_satker") });

  test("older notifications are reachable with 'Muat lebih banyak'", async ({ page }) => {
    await page.goto(`${BASE}/notifikasi`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });

    // A full first page, and the oldest fixture row is NOT on it.
    await expect(page.getByTestId("notifikasi-jumlah")).toHaveText("Menampilkan 50 notifikasi", {
      timeout: 20000,
    });
    await expect(page.getByText("E2E Paginasi 55", { exact: true })).toHaveCount(0);

    const more = page.getByTestId("notifikasi-muat-lebih");
    await expect(more, "a full page must offer the next one").toBeVisible();
    await more.click();

    // The next page is APPENDED: the oldest row appears and the count grows past 50.
    await expect(page.getByText("E2E Paginasi 55", { exact: true })).toBeVisible({ timeout: 20000 });
    await expect(page.getByTestId("notifikasi-jumlah")).not.toHaveText("Menampilkan 50 notifikasi");
    // ...and what was already there is still there, once.
    await expect(page.getByText("E2E Paginasi 01", { exact: true })).toHaveCount(1);
  });
});

test.describe("Notifikasi — operator_b sees only its own row", () => {
  test.use({ storageState: storageStatePath("operator_b") });

  test("inbox is scoped to operator_b", async ({ page }) => {
    await page.goto(`${BASE}/notifikasi`);
    await expect(shell(page)).toBeVisible({ timeout: 20000 });
    await expect(page.getByText("E2E Notifikasi Operator B").first()).toBeVisible({ timeout: 20000 });
    await expect(page.getByText("E2E Notifikasi Satu")).toHaveCount(0);
    await expect(page.getByText("E2E Notifikasi Dua")).toHaveCount(0);
  });
});

// Reference the seeded ids that are asserted indirectly, so the constants stay
// honest if the fixture changes.
test("seeded notifikasi ids are the ones the fixture defines", async ({ request }) => {
  const token = await tokenFor(request, "operator_a");
  const res = await request.get(`${API}/notifikasi?limit=100&offset=0&unread_only=false`, {
    headers: { Authorization: `Bearer ${token}` },
  });
  expect(res.ok()).toBeTruthy();
  const ids: string[] = ((await res.json()).data ?? []).map((r: { id: string }) => r.id);
  expect(ids).toEqual(expect.arrayContaining([N1, N2, N3]));
  expect(ids, "operator_a's inbox must not contain operator_b's row").not.toContain(N4);
});
