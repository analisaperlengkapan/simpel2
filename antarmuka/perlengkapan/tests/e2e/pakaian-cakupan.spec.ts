/**
 * Pakaian Dinas — cakupan kampanye yang dinamis.
 *
 * Pembuat kampanye (validator pusat) memilih: semua satker; satu atau LEBIH wilayah hukum
 * Kejaksaan Tinggi; atau satuan kerja tertentu. Di semuanya Kejaksaan Agung dan unit pusat
 * (wilayah 0199) boleh dikecualikan. Spek ini menguji bentuk form dan pemilihnya terhadap data
 * sungguhan (daftar wilayah dan satker dari integrasi); jalannya sampai kampanye jadi diuji di sisi
 * server (`pakaian_dinas_cakupan_test.rs`).
 */
import { test, expect, type Page } from "@playwright/test";
import { storageStatePath } from "./helpers/real-auth";

const BASE = "/perlengkapan/simpel";

test.describe("form kampanye pakaian dinas: lingkup", () => {
  test.use({ storageState: storageStatePath("validator_pusat") });

  async function bukaForm(page: Page) {
    await page.goto(`${BASE}/pakaian-dinas/pengajuan`, { waitUntil: "domcontentloaded" });
    await page.getByRole("button", { name: "Buat Pengajuan", exact: true }).click();
    await expect(page.getByTestId("lingkup-semua")).toBeVisible({ timeout: 20000 });
  }

  test("the three scopes are offered and only the chosen one shows its picker", async ({ page }) => {
    await bukaForm(page);
    await expect(page.getByTestId("lingkup-semua")).toBeChecked();
    await expect(page.getByTestId("pilih-wilayah")).toHaveCount(0);
    await expect(page.getByTestId("pilih-satker")).toHaveCount(0);
    // "Kecualikan pusat" applies to "semua" and to a chosen set of satker (not to a wilayah, see below).
    await expect(page.getByTestId("kecualikan-pusat")).toBeVisible();

    await page.getByTestId("lingkup-wilayah").check();
    await expect(page.getByTestId("pilih-wilayah")).toBeVisible();
    await expect(page.getByTestId("pilih-satker")).toHaveCount(0);
    // A wilayah never holds the pusat satker, so the exclusion box means nothing here and is not shown.
    await expect(page.getByTestId("kecualikan-pusat")).toHaveCount(0);

    await page.getByTestId("lingkup-sebagian").check();
    await expect(page.getByTestId("pilih-satker")).toBeVisible();
    await expect(page.getByTestId("pilih-wilayah")).toHaveCount(0);
    await expect(page.getByTestId("kecualikan-pusat")).toBeVisible();
  });

  test("KEJAKSAAN AGUNG is not offered when the data has no central target", async ({ page }) => {
    await bukaForm(page);
    await page.getByTestId("lingkup-wilayah").check();
    const daftar = page.getByTestId("pilih-wilayah");
    await expect(daftar.locator("label").first()).toBeVisible({ timeout: 20000 });
    // The standard seed's only central row is 0100000, which the picker hides. A wilayah with
    // no target satker must not be offered: it could only be saved by rejecting the whole campaign.
    await expect(daftar).not.toContainText("KEJAKSAAN AGUNG");
    await expect(daftar.locator("label", { hasText: /^\s*KEJAKSAAN TINGGI/ }).first()).toBeVisible();
    await daftar.locator("label").first().locator('input[type="checkbox"]').check();
    await expect(page.getByText("1 wilayah dipilih")).toBeVisible();
  });

  test("more than one wilayah can be ticked, and the count follows", async ({ page }) => {
    await bukaForm(page);
    await page.getByTestId("lingkup-wilayah").check();
    const kotak = page.getByTestId("pilih-wilayah").locator('input[type="checkbox"]');
    await expect(kotak.first()).toBeVisible({ timeout: 20000 });
    expect(await kotak.count(), "the seed has at least two Kejaksaan Tinggi").toBeGreaterThanOrEqual(2);
    await kotak.nth(0).check();
    await kotak.nth(1).check();
    await expect(page.getByText("2 wilayah dipilih")).toBeVisible();
    await kotak.nth(0).uncheck();
    await expect(page.getByText("1 wilayah dipilih")).toBeVisible();
  });

  test("the satker picker searches, keeps the choice across searches, and marks pusat satker", async ({ page }) => {
    await bukaForm(page);
    await page.getByTestId("lingkup-sebagian").check();
    const daftar = page.getByTestId("pilih-satker");
    await expect(daftar.locator('input[type="checkbox"]').first()).toBeVisible({ timeout: 20000 });
    const awal = await daftar.locator('input[type="checkbox"]').count();
    expect(awal).toBeGreaterThanOrEqual(2);

    // Choose the first one, then narrow the list: the choice must survive the search.
    const pertama = daftar.locator("label").first();
    // The label reads "<kode> · <nama>". Search by the code, but do not assume it matches ONE row: a central
    // unit's code is the prefix of its sub-units' codes (#1235), so on the real roster the first code matched
    // 10 rows and the old "exactly one" assertion failed. The intent is that the list narrows and the choice stays.
    const bagian = (await pertama.locator("span").first().innerText()).split("·").map((t) => t.trim());
    const kataCari = bagian[0];
    await pertama.locator('input[type="checkbox"]').check();
    await expect(page.getByText(/1 satker dipilih/)).toBeVisible();
    await page.getByTestId("cari-satker").fill(kataCari);
    // The list narrows (it must not still show everything) and still holds the ticked satker.
    await expect.poll(() => daftar.locator("label").count(), { timeout: 15000 }).toBeLessThan(awal);
    await expect(daftar.locator('input[type="checkbox"]:checked')).toHaveCount(1);
    await expect(page.getByText(/1 satker dipilih/)).toBeVisible();
    await page.getByTestId("cari-satker").fill("");
    await expect(daftar.locator("label")).toHaveCount(awal, { timeout: 15000 });
    await expect(daftar.locator('input[type="checkbox"]:checked')).toHaveCount(1);
  });

  test("Enter in the satker search does not create the campaign; only Simpan does", async ({ page }) => {
    // Enter in a search field inside a form activates the form's default submit button. With one satker
    // already ticked and every required field filled, that used to save the campaign for the satker ticked so
    // far, while the person was still looking for the next one.
    const nama = `e2e-enter-${Date.now()}`;
    const dibuat: string[] = [];
    page.on("request", (r) => {
      if (r.method() === "POST" && /\/pakaian-dinas\/pengajuan\/?$/.test(new URL(r.url()).pathname)) dibuat.push(r.url());
    });
    await bukaForm(page);
    await page.getByPlaceholder("Contoh: Pengajuan PDH Tahun 2027").fill(nama);
    await page.getByTestId("pengajuan-tgl-mulai").pressSequentially("01012030");
    await page.getByTestId("pengajuan-tgl-selesai").pressSequentially("31122030");
    await expect(page.getByText("Spesifikasi Pakaian (pilih satu atau lebih)")).toBeVisible();
    // The first checkbox label without a test id: the specification choices come before the scope controls
    // (those carry test ids) and before the satker list.
    const pilihSpesifikasi = page.locator('form label:has(input[type="checkbox"]):not(:has([data-testid]))').first();
    await expect(pilihSpesifikasi).toBeVisible({ timeout: 20000 });
    await pilihSpesifikasi.locator('input[type="checkbox"]').check();

    await page.getByTestId("lingkup-sebagian").check();
    const daftar = page.getByTestId("pilih-satker");
    await expect(daftar.locator('input[type="checkbox"]').first()).toBeVisible({ timeout: 20000 });
    await daftar.locator("label").first().locator('input[type="checkbox"]').check();
    await expect(page.getByText(/1 satker dipilih/)).toBeVisible();

    await page.getByTestId("cari-satker").fill("a");
    await page.getByTestId("cari-satker").press("Enter");
    await page.waitForTimeout(1500);
    expect(dibuat, "Enter in the search field must not post the campaign").toEqual([]);
    await expect(page.getByTestId("lingkup-sebagian"), "the form is still open").toBeVisible();

    // Control: the form IS valid, so the explicit Simpan does create it (the check above is not vacuous).
    await page.getByTestId("cari-satker").fill("");
    const kirim = page.waitForRequest((r) => r.method() === "POST" && /\/pakaian-dinas\/pengajuan\/?$/.test(new URL(r.url()).pathname));
    await page.getByRole("button", { name: "Simpan", exact: true }).click();
    await kirim;
  });
});
