/**
 * Pakaian Dinas — e2e (F-E2E E-2). Reuses the E-1 template (drive the wired UI +
 * assert real state), scoped to the pakaian surface that is FUNCTIONAL.
 *
 * The per-satker WORKFLOW was descoped when this spec was written because it was
 * broken against the real integrasi schema: `pengajuan_pakaian_dinas_satker.satker_id`
 * was `uuid` while `integrasi.mysimkari_satker.id` is `bigint` (BIGSERIAL), and the
 * BE joined them directly (`ON ps.satker_id = s.id`), which Postgres rejects. V006/#94
 * reconciles the key to MySIMKARI `kode_satker`, so the workflow drive is RESTORED
 * below — it is the regression test for that fix.
 *
 * Exercised here:
 *   - jenis master + pengajuan (campaign) + laporan pages are reachable,
 *   - the per-satker list renders satker names resolved THROUGH the mysimkari join
 *     (the join that used to be invalid SQL),
 *   - validator_wilayah forwards a satker 1001 → 1004, validator_pusat approves
 *     1004 → 1008, each asserted against backend state,
 *   - the validator-action endpoint is role-gated.
 */
import { readFileSync } from "node:fs";
import { test, expect, type APIRequestContext, type Locator, type Page } from "@playwright/test";
import * as zlib from "zlib";
import { tokenFor, storageStatePath, PERLENGKAPAN_API_URL } from "./helpers/real-auth";
import { reachable } from "./helpers/page-load";
import { buatXlsx } from "./helpers/xlsx-mini";

const BASE = "/perlengkapan/simpel";
const PD_API = `${PERLENGKAPAN_API_URL}/api/v1/perlengkapan/pakaian-dinas`;

// Tokens come from the shared `tokenFor` helper rather than a spec-local
// lookup. Two things follow from that, and this spec got both wrong when it
// carried its own copy:
//   - `admin` is deliberately NOT in `TEST_USERS` (it is the all-role seed
//     user, not a satker-scoped one), so a local `TEST_USERS.find` throws on
//     it — the same break the helper's docstring already records happening
//     twice before,
//   - `apiLogin` resolves to `{ accessToken, refreshToken }`, so interpolating
//     its result into `Bearer ${...}` sends the literal `Bearer [object
//     Object]` and the backend answers 401. `tokenFor` returns the string.

/**
 * Rows out of a `PaginatedResponse`, with the status asserted first.
 *
 * Reading `.data` off an unchecked response is why this spec's first CI run
 * reported `Cannot read properties of undefined (reading 'find')` three times
 * and never once printed the 401 that caused it.
 */
/**
 * The `data` object out of an `ApiResponse`, with the status asserted first.
 * The list-shaped sibling is [`fetchRows`]; both exist so that no call site
 * reaches for `.data` before knowing the request succeeded.
 */
async function fetchObject<T>(
  request: APIRequestContext,
  url: string,
  token: string,
  what: string,
): Promise<T> {
  const res = await request.get(url, { headers: { Authorization: `Bearer ${token}` } });
  expect(res.ok(), `${what} (${res.status()}): ${await res.text()}`).toBeTruthy();
  const body = await res.json();
  expect(body.data, `${what} must carry a data object`).toBeTruthy();
  return body.data as T;
}

async function fetchRows<T>(
  request: APIRequestContext,
  url: string,
  token: string,
  what: string,
): Promise<T[]> {
  const res = await request.get(url, { headers: { Authorization: `Bearer ${token}` } });
  expect(res.ok(), `${what} (${res.status()}): ${await res.text()}`).toBeTruthy();
  const body = await res.json();
  expect(Array.isArray(body.data), `${what} must return a paginated envelope`).toBeTruthy();
  return body.data as T[];
}

/** The subset of `RosterPengisian` these tests assert on. */
interface Roster {
  satker_kode: string;
  dapat_diubah: boolean;
  pegawai: Array<{ nip: string }>;
}

// ── Master + campaign + report pages render real data ───────────────────────
test.describe("Pakaian Dinas — master, campaign & report pages", () => {
  test.use({ storageState: storageStatePath("admin") });

  // These three assert the page WORKS: the shell mounts, there is no auth
  // bounce, and every API call it makes on load succeeds. The last clause is
  // the one that matters — see helpers/page-load.ts for what it caught. The
  // seeded-row assertions for #94 live in the satker describe below, which is
  // where the mysimkari join actually runs.
  // (Full literal paths so the route-coverage gate detects these as visited.)

  test("jenis master page is reachable", async ({ page }) => {
    await reachable(page, `${BASE}/pakaian-dinas/jenis`);
  });
  test("pengajuan (campaign) page is reachable", async ({ page }) => {
    await reachable(page, `${BASE}/pakaian-dinas/pengajuan`);
  });
  test("laporan page is reachable", async ({ page }) => {
    await reachable(page, `${BASE}/pakaian-dinas/laporan`);
  });
});

// ── Master spesifikasi: the step that made the whole feature unusable ───────
// A campaign cannot be created without at least one spesifikasi, and until this
// change nothing in either frontend could create one — the backend's
// POST/PUT/DELETE for spesifikasi and subspesifikasi had zero callers, and
// staging showed the result: 8 jenis, 0 spesifikasi, 0 subspesifikasi. These
// tests drive the round trip so a regression takes the feature's entry point
// away again and is caught here rather than by an operator.
test.describe("Pakaian Dinas — master spesifikasi & subspesifikasi", () => {
  test.use({ storageState: storageStatePath("admin") });

  /** The seeded jenis carrying the reference rows migrated from simpelv1. */
  async function jenisPdh(request: APIRequestContext): Promise<string> {
    const token = await tokenFor(request, "admin");
    const list = await fetchRows<{ id: string; nama: string }>(
      request,
      `${PD_API}/jenis?page=1&per_page=100`,
      token,
      "jenis list",
    );
    const pdh = list.find((j) => j.nama.trim().toUpperCase() === "PDH");
    expect(pdh, "V011 seeds PDH; without it no campaign can be created").toBeTruthy();
    return pdh!.id;
  }

  test("the simpelv1 reference rows survived the migration", async ({ request }) => {
    const token = await tokenFor(request, "admin");
    const id = await jenisPdh(request);
    // `jenis_pakaian_dinas_id` is the name the backend reads; it used to read
    // `jenis_id`, which nothing sent, so this list came back unfiltered.
    const names = await fetchRows<{ nama: string; ukuran_group: string }>(
      request,
      `${PD_API}/spesifikasi?page=1&per_page=100&jenis_pakaian_dinas_id=${id}`,
      token,
      "spesifikasi list for PDH",
    );
    // The three PDH rows simpelv1 has carried since 2023. Asserted by name AND
    // size family: a seed that lands the right label under the wrong family
    // would offer shoe sizes for a shirt.
    for (const [nama, grup] of [
      ["Pakaian Dinas", "BAJU"],
      ["Celana", "CELANA"],
      ["Sepatu Dinas", "SEPATU"],
    ]) {
      const hit = names.find((s) => s.nama.trim().toUpperCase() === nama.toUpperCase());
      expect(hit, `spesifikasi "${nama}" missing from PDH`).toBeTruthy();
      expect(hit!.ukuran_group).toBe(grup);
    }
  });

  test("admin creates then deletes a spesifikasi through the page", async ({ page, request }) => {
    const id = await jenisPdh(request);
    await page.goto(`${BASE}/pakaian-dinas/jenis/${id}/spesifikasi`, {
      waitUntil: "domcontentloaded",
    });

    const nama = `E2E Spesifikasi ${Date.now()}`;
    await page.getByTestId("tambah-spesifikasi").click();
    await page.getByLabel("Nama spesifikasi").fill(nama);
    // getByLabel resolves only because FormField now emits `for` — before this
    // change no label in perlengkapan was associated with its control.
    await page.getByLabel("Grup ukuran").selectOption("CELANA");
    await page.getByRole("button", { name: "Simpan" }).click();

    const row = page.getByTestId("spesifikasi-tabel").locator("tr", { hasText: nama });
    await expect(row, "the new spesifikasi must appear without a reload").toHaveCount(1, {
      timeout: 20000,
    });

    // And it must be gone again — a create with no delete leaves master data
    // that only a DBA can correct.
    await row.getByRole("button", { name: "Hapus spesifikasi" }).click();
    await expect(row).toHaveCount(0, { timeout: 20000 });
  });

  // Daftar spesifikasi satu jenis: kotak cari dan ekspor di atasnya. Barisnya punya laci (subspesifikasi):
  // baris yang disembunyikan pencarian membawa lacinya, dan berkasnya memuat yang tampil.
  test("spesifikasi are searched and exported, and a hidden row takes its open drawer with it", async ({
    page,
    request,
  }) => {
    const galatHalaman: string[] = [];
    page.on("pageerror", (e) => galatHalaman.push(String(e)));
    const id = await jenisPdh(request);
    await page.goto(`${BASE}/pakaian-dinas/jenis/${id}/spesifikasi`, { waitUntil: "domcontentloaded" });

    const tabel = page.getByTestId("spesifikasi-tabel");
    const tampak = tabel.locator("tbody tr:visible");
    const cari = page.getByTestId("spesifikasi-cari");
    await expect(tabel).toBeVisible({ timeout: 20000 });
    const awal = await tampak.count();
    expect(awal, "the three simpelv1 rows at least").toBeGreaterThanOrEqual(3);
    const unduh = async (idTombol: string) => {
      const [berkas] = await Promise.all([page.waitForEvent("download"), page.getByTestId(idTombol).click()]);
      return { nama: berkas.suggestedFilename(), isi: readFileSync((await berkas.path())!) };
    };
    const lembar = (b: Buffer) => b.toString("utf8").slice(1).split("\r\n").filter(Boolean).map((l) => l.split(";"));

    // Open the drawer of the Celana row, then search for something else: row AND drawer go.
    await tabel.locator("tbody tr", { has: page.getByRole("button", { name: "Celana", exact: true }) }).getByRole("button", { name: "Celana", exact: true }).click();
    const laci = tabel.getByText("Subspesifikasi", { exact: true });
    await expect(laci).toBeVisible({ timeout: 20000 });
    await cari.fill("sepatu");
    const hasil = page.getByTestId("spesifikasi-cari-hasil");
    await expect(hasil).toHaveText(/^\d+ cocok$/);
    const cocok = Number((await hasil.textContent())!.replace(/\D/g, ""));
    expect(cocok).toBeGreaterThanOrEqual(1);
    await expect(tampak, "the Celana drawer left with its row").toHaveCount(cocok);
    for (const teks of await tampak.allTextContents()) {
      expect(teks.toLowerCase(), "every row left shows the word").toContain("sepatu");
    }
    await expect(laci).toBeHidden();

    // The file is what is left, in the columns of the screen, named after the jenis.
    const csv = await unduh("spesifikasi-ekspor-csv");
    expect(csv.nama).toMatch(/^Spesifikasi-PDH_\d{4}-\d{2}-\d{2}\.csv$/);
    const baris = lembar(csv.isi);
    expect(baris[0]).toEqual(["Nama", "Grup ukuran", "Gender", "Keterangan"]);
    expect(baris.length - 1, "as many rows as the box counts").toBe(cocok);

    // Nothing found: said so, the buttons are off, and one click on the message brings everything back.
    await cari.fill("zzzz");
    await expect(page.getByTestId("spesifikasi-cari-kosong")).toBeVisible();
    await expect(page.getByTestId("spesifikasi-ekspor-csv")).toBeDisabled();
    await page.getByTestId("spesifikasi-cari-kosong").getByRole("button", { name: "Hapus pencarian" }).click();
    await expect(tampak, "every row is back, and the drawer that was left open returns with its row").toHaveCount(awal + 1);
    await expect(laci).toBeVisible();
    expect(lembar((await unduh("spesifikasi-ekspor-csv")).isi).length - 1, "the whole list again").toBe(awal);
    expect(galatHalaman, "no error thrown inside the page").toEqual([]);
  });

  // Satu jenis bisa punya lebih dari satu halaman spesifikasi (layanannya tak membatasi jumlahnya). Daftar
  // ini dicari dan diekspor di browser, jadi halaman harus memuat SEMUA halaman: kalau tidak, pencarian
  // melaporkan "tidak ada" untuk baris di halaman dua dan berkas ekspor kehilangan baris itu tanpa kabar.
  // Jawaban server disimulasikan (101 baris, urut nama, "Topi Upacara" terakhir = halaman dua).
  test("a jenis with more than one page of spesifikasi is searched and exported whole, the match on page two included", async ({
    page,
    request,
  }) => {
    const galatHalaman: string[] = [];
    page.on("pageerror", (e) => galatHalaman.push(String(e)));
    const id = await jenisPdh(request);
    const nama = [...Array.from({ length: 100 }, (_, i) => `Pakaian ${String(i + 1).padStart(3, "0")}`), "Topi Upacara"];
    const baris = (n: string, i: number) => ({
      id: `00000000-0000-4000-8000-${String(i + 1).padStart(12, "0")}`,
      jenis_pakaian_dinas_id: id,
      nama: n,
      gender: "SEMUA",
      ukuran_group: "BAJU",
      deskripsi: null,
      is_active: true,
      jenis_pakaian_nama: "PDH",
      created_at: "2026-01-01T00:00:00Z",
      updated_at: "2026-01-01T00:00:00Z",
      gambar_versi: null,
    });
    const diminta: number[] = [];
    await page.route(/\/pakaian-dinas\/spesifikasi\?/, (route) => {
      const halaman = Number(new URL(route.request().url()).searchParams.get("page"));
      diminta.push(halaman);
      const potong = nama.slice((halaman - 1) * 100, halaman * 100);
      return route.fulfill({
        json: {
          success: true,
          data: potong.map((n, i) => baris(n, (halaman - 1) * 100 + i)),
          total: nama.length,
          page: halaman,
          per_page: 100,
          total_pages: 2,
          message: "",
        },
      });
    });
    await page.goto(`${BASE}/pakaian-dinas/jenis/${id}/spesifikasi`, { waitUntil: "domcontentloaded" });

    const tampak = page.getByTestId("spesifikasi-tabel").locator("tbody tr:visible");
    await expect(tampak, "both pages are in the table").toHaveCount(101, { timeout: 20000 });
    expect(diminta.sort(), "page one, then page two").toEqual([1, 2]);
    const unduh = async () => {
      const [berkas] = await Promise.all([page.waitForEvent("download"), page.getByTestId("spesifikasi-ekspor-csv").click()]);
      return readFileSync((await berkas.path())!).toString("utf8").slice(1).split("\r\n").filter(Boolean).map((l) => l.split(";"));
    };

    await page.getByTestId("spesifikasi-cari").fill("topi upacara");
    await expect(page.getByTestId("spesifikasi-cari-hasil")).toHaveText("1 cocok");
    await expect(tampak).toHaveCount(1);
    const satu = await unduh();
    expect(satu.length, "header + the match that is on page two").toBe(2);
    expect(satu[1][0]).toBe("Topi Upacara");

    await page.getByTestId("spesifikasi-cari").fill("");
    expect((await unduh()).length - 1, "the file holds all 101, not the first 100").toBe(101);
    expect(galatHalaman, "no error thrown inside the page").toEqual([]);
  });

});

// ── Pengisian: the head the workflow never had ─────────────────────────────
// Nothing in the backend wrote `pengajuan_pakaian_dinas_satker_pegawai` or its
// sizes table before this — both were only ever read (report, dashboard) and
// cascade-deleted. The rows staging holds came from the e2e seed, not from the
// application, so the approval chain had nothing an operator could have filled.
test.describe("Pakaian Dinas — pengisian ukuran per satker", () => {
  test.use({ storageState: storageStatePath("operator_a") });

  const PENGAJUAN = "d1000000-0000-4d00-8d00-0000000000c1";
  const SATKER = "0200010";
  const ISI = `${BASE}/pakaian-dinas/pengajuan/${PENGAJUAN}/satker/${SATKER}/isi`;

  test("the roster comes from kepegawaian, not from a table anyone types into", async ({
    page,
    request,
  }) => {
    const token = await tokenFor(request, "operator_a");
    const data = await fetchObject<Roster>(
      request,
      `${PD_API}/pengajuan/${PENGAJUAN}/satker/${SATKER}/pegawai`,
      token,
      "roster for the caller's own satker",
    );
    // Every person in the satker appears, whether or not they have been filled
    // in yet — a roster that only lists people already saved cannot be used to
    // add the ones who are missing.
    expect(Array.isArray(data.pegawai)).toBeTruthy();
    expect(data.satker_kode).toBe(SATKER);
    expect(typeof data.dapat_diubah).toBe("boolean");

    await page.goto(ISI, { waitUntil: "domcontentloaded" });

    // Name the state before asserting the table. A missing `pengisian-tabel`
    // has three different causes that all report as "element(s) not found":
    // the route does not resolve (404), the campaign carries no clothing types
    // so the page refuses to draw a size table, or the table is genuinely
    // broken. Only the last is this test's subject, and the first run of this
    // test hit the second — the fixture gave …c1 no items, so the page was
    // right and the failure message pointed at the wrong thing.
    const kosong = page.getByTestId("pengisian-tanpa-jenis-pakaian");
    const tabel = page.getByTestId("pengisian-tabel");
    await expect
      .poll(
        async () => {
          if (await tabel.count()) return "tabel";
          if (await kosong.count()) return "kampanye-tanpa-jenis-pakaian";
          if (await page.getByTestId("halaman-404").count()) return "404";
          return "belum-termuat";
        },
        {
          timeout: 20000,
          message:
            "halaman pengisian tidak menampilkan tabel ukuran — nilai di bawah menamai sebabnya",
        },
      )
      .toBe("tabel");
    await expect(tabel).toBeVisible();
  });

  test("another satker's roster is not reachable", async ({ request }) => {
    // 0200020 belongs to operator_b. Out of scope answers NotFound rather than
    // Forbidden: a 403 would confirm the row exists under another satker.
    const token = await tokenFor(request, "operator_a");
    const res = await request.get(
      `${PD_API}/pengajuan/${PENGAJUAN}/satker/0200020/pegawai`,
      { headers: { Authorization: `Bearer ${token}` } },
    );
    expect(res.status(), "cross-satker roster must not be readable").toBe(404);
  });

  test("a satker past its own stage cannot have sizes written", async ({ request }) => {
    // Jakpus on this campaign sits at 1004 (Diajukan ke Pusat). Writing must be
    // refused by the SERVER, not merely by a disabled button.
    const token = await tokenFor(request, "operator_a");
    const data = await fetchObject<Roster>(
      request,
      `${PD_API}/pengajuan/${PENGAJUAN}/satker/${SATKER}/pegawai`,
      token,
      "roster before asserting it is locked",
    );
    test.skip(data.dapat_diubah, "this campaign is still editable; nothing to assert here");

    const nip = data.pegawai[0]?.nip;
    expect(nip, "the satker must have at least one person").toBeTruthy();
    const res = await request.put(
      `${PD_API}/pengajuan/${PENGAJUAN}/satker/${SATKER}/pegawai/${nip}`,
      {
        headers: { Authorization: `Bearer ${token}` },
        data: { with_hijab: false, ukuran: [] },
      },
    );
    expect(res.status(), "a submitted satker must refuse edits").toBe(400);
  });

  test("the page says why it is read-only instead of silently doing nothing", async ({
    page,
    request,
  }) => {
    const token = await tokenFor(request, "operator_a");
    const data = await fetchObject<Roster>(
      request,
      `${PD_API}/pengajuan/${PENGAJUAN}/satker/${SATKER}/pegawai`,
      token,
      "roster before asserting the locked notice",
    );
    test.skip(data.dapat_diubah, "campaign still editable; the locked notice is not shown");

    await page.goto(ISI, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("pengisian-terkunci")).toBeVisible({ timeout: 20000 });
    await expect(page.getByTestId("ajukan-pengisian")).toHaveCount(0);
  });
});

// Same page, a role that may not write it. Split into its own describe because
// `test.use` binds a storage state per describe, not per test.
test.describe("Pakaian Dinas — master spesifikasi is read-only for non-admins", () => {
  test.use({ storageState: storageStatePath("operator_a") });

  test("an operator sees the list but is not offered the write controls", async ({
    page,
    request,
  }) => {
    // The server gates these with require_admin. Offering the button anyway
    // lets an operator fill the whole form and collect a 403.
    const token = await tokenFor(request, "operator_a");
    const list = await fetchRows<{ id: string; nama: string }>(
      request,
      `${PD_API}/jenis?page=1&per_page=100`,
      token,
      "jenis list as operator",
    );
    const pdh = list.find((j) => j.nama.trim().toUpperCase() === "PDH");
    expect(pdh, "V011 seeds PDH").toBeTruthy();

    await page.goto(`${BASE}/pakaian-dinas/jenis/${pdh!.id}/spesifikasi`, {
      waitUntil: "domcontentloaded",
    });
    await expect(page.getByTestId("spesifikasi-tabel")).toBeVisible({ timeout: 20000 });
    await expect(page.getByTestId("tambah-spesifikasi")).toHaveCount(0);
  });
});

// ── Laporan: both tabs and both exports, driven with a real pengajuan ───────
// Everything here 400'd before this spec existed, and `laporan page is
// reachable` stayed green through all of it because the shell mounts fine
// while every resource lands in its Err arm:
//   1. both tab endpoints take `pengajuan_id` as a REQUIRED Uuid, and the page
//      opens on the rekap tab with none selected — so the FIRST request the
//      page ever made was a 400,
//   2. the exports send the same required param the same optional way,
//   3. the exports sent the TAB id as `jenis_laporan`, so every export from the
//      pegawai tab sent `pegawai` where `cetak_laporan` matches `daftar`.
// The campaign is the one seeded in seed-perlengkapan-workflow.sql section 6.
test.describe("Pakaian Dinas — laporan tabs & exports", () => {
  test.use({ storageState: storageStatePath("admin") });

  const LAPORAN = `${BASE}/pakaian-dinas/laporan`;

  // Seed section 6b — a campaign built for reporting, deliberately NOT the one
  // the workflow tests drive. The reports only count satker rows at aktivitas
  // 1008, and the workflow tests move a satker to 1008 mid-run; reading the
  // same campaign would make these assertions depend on test order.
  //   2 satker × 2 jenis pakaian × 1 pegawai each
  //   0200010 → one L employee, 0200020 → one P employee
  const LAPORAN_CAMPAIGN = "d1000000-0000-4d00-8d00-0000000000c2";
  const JENIS_PDH = "d1000000-0000-4d00-8d00-000000000001";
  const SATKER_JAKPUS = "0200010";

  test("no pengajuan selected: prompts instead of requesting", async ({ page }) => {
    const calls: string[] = [];
    page.on("request", (r) => {
      if (r.url().includes("/pakaian-dinas/laporan/")) calls.push(r.url());
    });

    await reachable(page, LAPORAN);

    await expect(page.getByText("Pilih pengajuan", { exact: true })).toBeVisible();
    expect(calls, "report endpoints must not be called without a pengajuan").toEqual([]);
    await expect(page.getByTestId("laporan-cetak-excel")).toBeDisabled();
    await expect(page.getByTestId("laporan-cetak-pdf")).toBeDisabled();

    // The dropdown must carry real campaigns, not just its placeholder. The
    // list endpoint answered 200 while the frontend DTO named five fields the
    // backend never sends, so serde rejected the body and this select rendered
    // its error arm — a failure `reachable` cannot see, because it watches HTTP
    // status and the status was fine. Assert on what the user can act on.
    const options = page.getByTestId("laporan-pengajuan").locator("option");
    await expect
      .poll(() => options.count(), {
        message: "period dropdown has no campaigns — check the FE↔BE contract for /pakaian-dinas/pengajuan",
      })
      .toBeGreaterThan(1);
  });

  test("selecting a pengajuan loads both tabs without a rejected request", async ({ page }) => {
    await reachable(page, LAPORAN);

    const rekap = page.waitForResponse((r) => r.url().includes("/laporan/rekap-ukuran"));
    await page.getByTestId("laporan-pengajuan").selectOption(LAPORAN_CAMPAIGN);
    const rekapResp = await rekap;
    expect(rekapResp.ok(), `GET rekap-ukuran -> ${rekapResp.status()} ${new URL(rekapResp.url()).search}`).toBeTruthy();

    const daftar = page.waitForResponse((r) => r.url().includes("/laporan/daftar-pegawai"));
    await page.getByTestId("laporan-tab-pegawai").click();
    const daftarResp = await daftar;
    expect(
      daftarResp.ok(),
      `GET daftar-pegawai -> ${daftarResp.status()} ${new URL(daftarResp.url()).search}`,
    ).toBeTruthy();
  });

  // Both filters were declared by no query type, so axum's `Query` dropped them
  // and the report came back unchanged — with a 200, so nothing looked wrong.
  // `satker_id` was worse: three of the four query builders applied it and the
  // one behind this tab did not, so the table and the spreadsheet exported from
  // the button beside it disagreed. Asserting "the request succeeded" would
  // still pass on the broken build; these assert the row count DROPS.
  test("satker and jenis pakaian filters narrow the rekap", async ({ page }) => {
    await reachable(page, LAPORAN);

    const groups = page.getByTestId("laporan-rekap-group");

    const unfiltered = page.waitForResponse((r) => r.url().includes("/laporan/rekap-ukuran"));
    await page.getByTestId("laporan-pengajuan").selectOption(LAPORAN_CAMPAIGN);
    expect((await unfiltered).ok()).toBeTruthy();
    await expect(groups, "seed 6b configures two clothing types").toHaveCount(2);

    // Clothing type: drops one of the two groups entirely.
    const byJenis = page.waitForResponse((r) => r.url().includes("/laporan/rekap-ukuran"));
    await page.getByTestId("laporan-jenis").selectOption(JENIS_PDH);
    const jenisResp = await byJenis;
    expect(
      new URL(jenisResp.url()).search,
      "jenis_pakaian_id must reach the server, not be dropped as an unknown key",
    ).toContain(`jenis_pakaian_id=${JENIS_PDH}`);
    expect(jenisResp.ok(), `rekap-ukuran -> ${jenisResp.status()}`).toBeTruthy();
    await expect(groups, "PDL group must disappear").toHaveCount(1);
    await expect(page.getByRole("heading", { name: "Kemeja PDH E2E (BAJU)" })).toBeVisible();

    // Satker: keeps the group but leaves only the Jakarta Pusat employee, who
    // is male — so the Perempuan total goes to 0. Counting rows alone would not
    // catch a filter applied to the wrong column; the gender split does.
    //
    // `selectOption`, not `fill`: this control is the campaign's own satker
    // list now. That change is why this test failed the moment the box became
    // a dropdown — the element type IS part of the contract, and a test that
    // types into it is asserting the old one.
    const bySatker = page.waitForResponse((r) => r.url().includes("/laporan/rekap-ukuran"));
    await page.getByTestId("laporan-satker").selectOption(SATKER_JAKPUS);
    const satkerResp = await bySatker;
    expect(new URL(satkerResp.url()).search).toContain(`satker_id=${SATKER_JAKPUS}`);
    expect(satkerResp.ok(), `rekap-ukuran -> ${satkerResp.status()}`).toBeTruthy();

    const group = groups.first();
    await expect(group.getByRole("row").filter({ hasText: "Laki-laki (L)" })).toContainText("1");
    await expect(
      group.getByRole("row").filter({ hasText: "Perempuan (P)" }),
      "the only remaining employee is male",
    ).toContainText("0");
  });

  // The dropdown and the coverage line are the two halves of one answer: which
  // satker this report can be narrowed to, and how much of the campaign the
  // numbers already cover. The filter used to be a free-text `kode_satker` box
  // with no coverage line beside it, so a recap over 3 of 238 satker rendered
  // identically to a complete one.
  test("the satker filter offers the campaign's own satker and states the coverage", async ({
    page,
  }) => {
    await reachable(page, LAPORAN);

    const satker = page.getByTestId("laporan-satker");
    const cakupan = page.getByTestId("laporan-cakupan");

    // Disabled rather than empty before a campaign is picked: an empty dropdown
    // reads as "this campaign has no satker", which is a different fact.
    await expect(satker).toBeDisabled();
    await expect(cakupan, "nothing to state the coverage of yet").toHaveCount(0);

    // 6b: both satker at 1008, so this report covers the campaign whole.
    const loaded = page.waitForResponse((r) => r.url().includes("/laporan/rekap-ukuran"));
    await page.getByTestId("laporan-pengajuan").selectOption(LAPORAN_CAMPAIGN);
    await loaded;

    await expect(satker).toBeEnabled();
    // Count, not order — the list is whatever the campaign returns. Three
    // options = the "Semua Satker" placeholder plus 6b's two satker, so a list
    // leaking another campaign's satker fails here.
    await expect(satker.locator("option")).toHaveCount(3);
    await expect(satker.locator("option[value='0200010']")).toHaveText(
      "KEJAKSAAN NEGERI JAKARTA PUSAT",
    );
    await expect(satker.locator("option[value='0200020']")).toHaveText(
      "KEJAKSAAN NEGERI JAKARTA SELATAN",
    );

    await expect(cakupan).toHaveAttribute("data-lengkap", "true");
    await expect(cakupan).toContainText("Seluruh 2 satker sudah Selesai");

    // 6a is the other direction, and it is stable in both orders: its two
    // satker never BOTH reach 1008 (the workflow tests move at most one), so
    // whenever this runs the line must say the numbers are partial. Without
    // this half, a banner hard-coded to "complete" passes the assertion above.
    const reload = page.waitForResponse((r) => r.url().includes("/laporan/rekap-ukuran"));
    await page.getByTestId("laporan-pengajuan").selectOption(CAMPAIGN);
    await reload;

    await expect(cakupan).toHaveAttribute("data-lengkap", "false");
    await expect(cakupan).toContainText("dari 2 satker");
  });

  // The export must carry the same filters as the table above it, or the
  // spreadsheet silently covers rows the screen excluded.
  test("exports carry the active filters", async ({ page }) => {
    await reachable(page, LAPORAN);

    const loaded = page.waitForResponse((r) => r.url().includes("/laporan/rekap-ukuran"));
    await page.getByTestId("laporan-pengajuan").selectOption(LAPORAN_CAMPAIGN);
    await loaded;

    const filtered = page.waitForResponse((r) => r.url().includes("/laporan/rekap-ukuran"));
    await page.getByTestId("laporan-jenis").selectOption(JENIS_PDH);
    await filtered;

    const cetak = page.waitForResponse((r) => r.url().includes("/laporan/cetak"));
    const downloadPromise = page.waitForEvent("download");
    await page.getByTestId("laporan-cetak-excel").click();

    const search = new URL((await cetak).url()).search;
    expect(search, "export URL must repeat the on-screen filter").toContain(
      `jenis_pakaian_id=${JENIS_PDH}`,
    );
    await downloadPromise;
  });

  // Driven per (tab, format) because the tab is what decides `jenis_laporan`,
  // and it was exactly the pegawai half that was broken. Same download
  // assertion as the kebutuhan-bmn export in admin-bantuan-workflow.spec.ts —
  // both now go through the same fetch-with-JWT → blob → anchor path.
  for (const [tab, jenisLaporan] of [
    ["rekap", "rekap"],
    ["pegawai", "daftar"],
  ] as const) {
    for (const [format, ext] of [
      ["excel", "xlsx"],
      ["pdf", "pdf"],
    ] as const) {
      test(`export ${format} from the ${tab} tab downloads real bytes`, async ({ page }) => {
        await reachable(page, LAPORAN);
        await page.getByTestId("laporan-pengajuan").selectOption(LAPORAN_CAMPAIGN);
        await page.getByTestId(`laporan-tab-${tab}`).click();

        const cetak = page.waitForResponse((r) => r.url().includes("/laporan/cetak"));
        const downloadPromise = page.waitForEvent("download");
        await page.getByTestId(`laporan-cetak-${format}`).click();

        // The request is asserted separately from the download because the two
        // defects were separable: a 401 (no Authorization header on a
        // window.open navigation) and a wrong `jenis_laporan` both end as "no
        // file appears", and only the query string tells them apart.
        const resp = await cetak;
        const search = new URL(resp.url()).search;
        expect(resp.ok(), `GET cetak -> ${resp.status()} ${search}`).toBeTruthy();
        expect(search).toContain(`jenis_laporan=${jenisLaporan}`);
        expect(search).toContain(`pengajuan_id=${LAPORAN_CAMPAIGN}`);

        const download = await downloadPromise;
        expect(download.suggestedFilename()).toMatch(new RegExp(`\\.${ext}$`));
        const stream = await download.createReadStream();
        let bytes = 0;
        for await (const chunk of stream) bytes += (chunk as Buffer).length;
        expect(bytes, `${tab}/${format} export must not be empty`).toBeGreaterThan(0);
      });
    }
  }
});

// ── Per-satker list + workflow (restored by V006/#94) ───────────────────────
// Seeded by tests/fixtures/e2e/seed-perlengkapan-workflow.sql section 6:
//   P1 satker 0200010 @1001 SUBMIT_TO_VALIDATOR → validator_wilayah approves → 1004
//   P2 satker 0200020 @1004 SUBMIT_TO_PUSAT     → validator_pusat  approves → 1008
const CAMPAIGN = "d1000000-0000-4d00-8d00-0000000000c1";
const P1_WILAYAH = "d1000000-0000-4d00-8d00-0000000a0001";
const P2_PUSAT = "d1000000-0000-4d00-8d00-0000000a0002";

/**
 * Backend source-of-truth for a satker row's aktivitas_id. Reads the per-campaign
 * satker list as validator_pusat (cross-satker, sees every row) — the SAME endpoint
 * whose `LEFT JOIN integrasi.mysimkari_satker` was invalid SQL before #94, so a
 * successful read here is itself part of the regression assertion.
 */
async function beAktivitas(
  request: import("@playwright/test").APIRequestContext,
  satkerRowId: string,
): Promise<number> {
  const accessToken = await tokenFor(request, "validator_pusat");
  const resp = await request.get(`${PD_API}/pengajuan/${CAMPAIGN}/satker?page=1&per_page=100`, {
    headers: { Authorization: `Bearer ${accessToken}` },
  });
  expect(resp.ok(), `GET pengajuan/${CAMPAIGN}/satker (${resp.status()})`).toBeTruthy();
  const body = await resp.json();
  const rows: Array<{ id: string; aktivitas_id: number }> = body.data ?? [];
  const row = rows.find((r) => r.id === satkerRowId);
  expect(row, `satker row ${satkerRowId} present in campaign`).toBeTruthy();
  return row!.aktivitas_id;
}

test.describe("Pakaian Dinas — per-satker list resolves the mysimkari join", () => {
  test("satker list carries names resolved from integrasi.mysimkari_satker", async ({ request }) => {
    const accessToken = await tokenFor(request, "validator_pusat");
    const resp = await request.get(`${PD_API}/pengajuan/${CAMPAIGN}/satker?page=1&per_page=100`, {
      headers: { Authorization: `Bearer ${accessToken}` },
    });
    expect(resp.status(), "satker list no longer errors on uuid=bigint").toBe(200);

    const body = await resp.json();
    const rows: Array<{ satker_id: string; satker_nama: string | null }> = body.data ?? [];
    const codes = rows.map((r) => r.satker_id);
    expect(codes, "both seeded satkers present, keyed by kode_satker").toEqual(
      expect.arrayContaining(["0200010", "0200020"]),
    );

    // satker_nama comes ONLY from the join, so a non-null value proves it resolved.
    const jakpus = rows.find((r) => r.satker_id === "0200010");
    expect(jakpus?.satker_nama, "name resolved through mysimkari_satker").toContain("JAKARTA PUSAT");
  });
});

test.describe("Pakaian Dinas — validator wilayah forwards a satker", () => {
  test("validator_wilayah advances P1 (1001 → 1004)", async ({ request }) => {
    expect(await beAktivitas(request, P1_WILAYAH)).toBe(1001);

    const wil = await tokenFor(request, "validator_wilayah");
    const resp = await request.post(`${PD_API}/validator-action`, {
      headers: { Authorization: `Bearer ${wil}` },
      data: { pengajuan_satker_id: P1_WILAYAH, aksi: "approve", komentar: "e2e teruskan" },
    });
    expect(resp.status(), "validator_wilayah may approve at 1001").toBe(200);

    await expect.poll(() => beAktivitas(request, P1_WILAYAH), { timeout: 15000 }).toBe(1004);
  });
});

test.describe("Pakaian Dinas — validator pusat decides", () => {
  test("validator_pusat approves P2 (1004 → 1008 Selesai)", async ({ request }) => {
    expect(await beAktivitas(request, P2_PUSAT)).toBe(1004);

    const pusat = await tokenFor(request, "validator_pusat");
    const resp = await request.post(`${PD_API}/validator-action`, {
      headers: { Authorization: `Bearer ${pusat}` },
      data: { pengajuan_satker_id: P2_PUSAT, aksi: "approve", komentar: "e2e setujui" },
    });
    expect(resp.status(), "validator_pusat may approve at 1004").toBe(200);

    await expect.poll(() => beAktivitas(request, P2_PUSAT), { timeout: 15000 }).toBe(1008);
  });
});

// ── Returns must have a way home, and say why ───────────────────────────────
// "Kembalikan ke Wilayah" (pusat, 1004 → 1007) used to park the satker for good:
// no transition left 1007, the sizes stay locked, and the satker screen offered
// nobody a button ("mode pantau"), so the campaign could never reach 100% Selesai.
// And an operator whose satker was sent back (1003) was not told why: the
// validator's note lived only in the history panel one page away.
// Both describes build their own campaign, so neither depends on which of the
// fixture rows above earlier tests already moved.
type Role = "operator_a" | "operator_b" | "validator_wilayah" | "validator_pusat";
const SATKER_REVISI = "0200010";
/** The operator account is also the first employee on that satker's roster. */
const NIP_OPERATOR_A = "200000000000000001";

/** Satu baris tabel pengisian, dari NIP-nya. */
const barisPegawai = (page: Page, nip: string) =>
  page.locator(`[data-testid="pengisian-baris"][data-nip="${nip}"]`);

/**
 * Menunggu SATU penyimpanan otomatis baris `nip` (PUT) selesai. Dipasang SEBELUM aksi yang
 * memicunya: status baris tetap "Tersimpan" dari penyimpanan sebelumnya sampai yang berikutnya
 * dimulai, jadi menunggu teks itu saja bisa lulus sebelum permintaannya terkirim.
 */
const tungguSimpan = (page: Page, nip: string) =>
  page.waitForResponse(
    (r) => r.request().method() === "PUT" && r.url().endsWith(`/pegawai/${nip}`),
  );

async function aksiPakaian(
  request: APIRequestContext,
  role: Role,
  rowId: string,
  action: "submit" | "approve" | "reject",
  komentar = `e2e ${role} ${action}`,
): Promise<{ status: number; aktivitas?: number }> {
  const token = await tokenFor(request, role);
  const res = await request.post(`${PD_API}/validator-action`, {
    headers: { Authorization: `Bearer ${token}` },
    data: { pengajuan_satker_id: rowId, aksi: action, komentar },
  });
  const body = res.ok() ? await res.json() : null;
  return { status: res.status(), aktivitas: body?.data?.aktivitas_id };
}

/** A campaign of our own aimed at one satker; returns its id and that satker's row (at 1000). */
/**
 * A calendar day, `selisih` days from today, as `YYYY-MM-DD`. Today is Jakarta's
 * (UTC+7): that is the calendar the server judges a campaign's dates by, so UTC
 * would be a day behind from 17:00 to midnight.
 */
const hari = (selisih: number) =>
  new Date(Date.now() + 7 * 3_600_000 + selisih * 86_400_000).toISOString().slice(0, 10);
/** The screen shows and takes dates as DD/MM/YYYY; the API speaks ISO (`hari`). */
const dmy = (iso: string): string => iso.split("-").reverse().join("/");

async function kampanyeBaru(
  request: APIRequestContext,
  periode: { mulai: string; selesai: string } = { mulai: hari(-60), selesai: hari(300) },
): Promise<{ pengajuanId: string; rowId: string; pusat: string }> {
  const pusat = await tokenFor(request, "validator_pusat");
  const jenis = await fetchRows<{ id: string; nama: string }>(
    request,
    `${PD_API}/jenis?page=1&per_page=100`,
    pusat,
    "jenis list",
  );
  const pdh = jenis.find((j) => j.nama.trim().toUpperCase() === "PDH");
  expect(pdh, "V011 seeds PDH").toBeTruthy();
  const spesifikasi = await fetchRows<{ id: string }>(
    request,
    `${PD_API}/spesifikasi?page=1&per_page=100&jenis_pakaian_dinas_id=${pdh!.id}`,
    pusat,
    "spesifikasi list",
  );
  expect(spesifikasi.length, "PDH carries reference rows").toBeGreaterThan(0);

  const created = await request.post(`${PD_API}/pengajuan`, {
    headers: { Authorization: `Bearer ${pusat}` },
    data: {
      nama: `E2E revisi ${Date.now()}`,
      tahun: 2026,
      // Relative to today: the dates are enforced, so a fixed year would turn this red in January.
      tgl_mulai: periode.mulai,
      tgl_selesai: periode.selesai,
      is_reguler: true,
      pilihan_satker: "sebagian",
      jenis_pakaian_dinas_id: pdh!.id,
      spesifikasi_ids: [spesifikasi[0].id],
      satker_ids: [SATKER_REVISI],
    },
  });
  expect(created.status(), await created.text()).toBe(201);
  const pengajuanId = (await created.json()).data.id as string;

  const rows = await fetchRows<{ id: string; satker_id: string; aktivitas_id: number }>(
    request,
    `${PD_API}/pengajuan/${pengajuanId}/satker?page=1&per_page=100`,
    pusat,
    "satker rows of the new campaign",
  );
  const row = rows.find((r) => r.satker_id === SATKER_REVISI);
  expect(row, `the campaign materialises a row for ${SATKER_REVISI}`).toBeTruthy();
  expect(row!.aktivitas_id).toBe(1000);
  return { pengajuanId, rowId: row!.id, pusat };
}

/**
 * The jenis table shows 20 rows a page, ordered by name, and staging keeps every row an earlier run
 * created (`admin-audit-log` adds an `E2E <token>` jenis on each run), so a seeded row such as PDH
 * drifts onto a later page: on 2026-12-16 v0.1.7-rc5 found it gone from page 1 and rolled staging
 * back, while rc4 — one run earlier — still saw it. Walk the pages instead of assuming the first.
 */
async function barisJenis(page: Page, nama: string): Promise<Locator> {
  const baris = page
    .locator("tbody tr")
    .filter({ has: page.getByRole("cell", { name: nama, exact: true }) });
  const selanjutnya = page.getByRole("button", { name: "Selanjutnya", exact: true });
  for (let halaman = 1; halaman <= 50; halaman++) {
    // The page counter is rendered with the rows, so waiting for it waits for that page's data.
    await expect(page.getByText(`Halaman ${halaman} dari`)).toBeVisible({ timeout: 20000 });
    if (await baris.count()) return baris.first();
    if (await selanjutnya.isDisabled()) break;
    await selanjutnya.click();
  }
  return baris.first();
}

test.describe("Pakaian Dinas — pusat returns a satker to wilayah, wilayah answers", () => {
  test.use({ storageState: storageStatePath("validator_wilayah") });

  test("1007 shows wilayah its two moves, and the loop reaches Selesai", async ({
    page,
    request,
  }) => {
    const { pengajuanId, rowId, pusat } = await kampanyeBaru(request);

    // 1000 → 1001 → 1004 → pusat sends it back → 1007.
    expect((await aksiPakaian(request, "operator_a", rowId, "submit")).aktivitas).toBe(1001);
    expect((await aksiPakaian(request, "validator_wilayah", rowId, "approve")).aktivitas).toBe(1004);
    expect((await aksiPakaian(request, "validator_pusat", rowId, "reject")).aktivitas).toBe(1007);

    // The screen: wilayah is offered both moves, not "mode pantau".
    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker`, {
      waitUntil: "domcontentloaded",
    });
    await page.getByRole("button", { name: "Lihat riwayat dan aksi" }).first().click({ timeout: 20000 });
    await expect(
      page.getByRole("button", { name: "Teruskan ke pusat", exact: true }),
    ).toBeVisible({ timeout: 20000 });
    await expect(page.getByRole("button", { name: "Kembalikan untuk revisi" })).toBeVisible();
    await expect(page.getByText("mode pantau")).toHaveCount(0);

    // Only wilayah may answer: not the operator (would skip wilayah), not pusat.
    for (const [role, action] of [
      ["operator_a", "submit"],
      ["validator_pusat", "approve"],
      ["validator_pusat", "reject"],
    ] as const) {
      expect(
        (await aksiPakaian(request, role, rowId, action)).status,
        `${role} ${action} at 1007`,
      ).toBe(400);
    }

    // Answer it THROUGH THE SCREEN: forward it again. The panel must then stop
    // offering the moves the row has just left — it used to keep its copy of the
    // row from when it was opened, so "Teruskan ke Pusat" stayed on a satker that
    // was already at Pusat.
    await page.getByRole("button", { name: "Teruskan ke pusat", exact: true }).click();
    await page.getByRole("button", { name: "Kirim", exact: true }).click();
    await expect(
      page.getByRole("button", { name: "Teruskan ke pusat", exact: true }),
    ).toHaveCount(0, { timeout: 20000 });
    await expect(page.getByRole("button", { name: "Kembalikan untuk revisi" })).toHaveCount(0);
    await expect(page.getByText("mode pantau")).toBeVisible();
    await expect
      .poll(async () => {
        const r = await fetchRows<{ id: string; aktivitas_id: number }>(
          request,
          `${PD_API}/pengajuan/${pengajuanId}/satker?page=1&per_page=100`,
          pusat,
          "satker rows after wilayah forwards",
        );
        return r.find((x) => x.id === rowId)?.aktivitas_id;
      })
      .toBe(1004);

    // And Pusat can now close it.
    expect((await aksiPakaian(request, "validator_pusat", rowId, "approve")).aktivitas).toBe(1008);
  });
});

test.describe("Pakaian Dinas — a returned satker tells its operator why", () => {
  test.use({ storageState: storageStatePath("operator_a") });

  test("the pengisian page quotes the validator's note, and only while it is returned", async ({
    page,
    request,
  }) => {
    const { pengajuanId, rowId } = await kampanyeBaru(request);
    const isi = `${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/isi`;
    const note = `Ukuran celana tidak sesuai ${Date.now()}`;

    // A fresh satker was never returned: no banner.
    await page.goto(isi, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    await expect(page.getByTestId("pengisian-catatan-revisi")).toHaveCount(0);

    expect((await aksiPakaian(request, "operator_a", rowId, "submit")).aktivitas).toBe(1001);
    expect(
      (await aksiPakaian(request, "validator_wilayah", rowId, "reject", note)).aktivitas,
    ).toBe(1003);

    await page.goto(isi, { waitUntil: "domcontentloaded" });
    const banner = page.getByTestId("pengisian-catatan-revisi");
    await expect(banner).toBeVisible({ timeout: 20000 });
    await expect(banner, "the reviewer's own words").toContainText(note);
    await expect(banner, "and who said it").toContainText("validator_wilayah");

    // Fixed and resubmitted: the banner goes away with the state that earned it.
    expect((await aksiPakaian(request, "operator_a", rowId, "submit")).aktivitas).toBe(1001);
    await page.goto(isi, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("pengisian-terkunci")).toBeVisible({ timeout: 20000 });
    await expect(page.getByTestId("pengisian-catatan-revisi")).toHaveCount(0);
  });
});

// ── Bulk approval ───────────────────────────────────────────────────────────
// Nationally a campaign has a few hundred satker, and the wilayah and pusat
// validators approved them one dialog at a time. The list now lets a validator
// tick the satker waiting on them and approve the lot in one request; each row
// still goes through the single approval's own checks.
async function kampanyeDuaSatker(
  request: APIRequestContext,
): Promise<{ pengajuanId: string; rows: string[] }> {
  // A window around today (Jakarta's calendar, see `hari`): whatever it says when this runs.
  const pusat = await tokenFor(request, "validator_pusat");
  const jenis = await fetchRows<{ id: string; nama: string }>(
    request, `${PD_API}/jenis?page=1&per_page=100`, pusat, "jenis list");
  const pdh = jenis.find((j) => j.nama.trim().toUpperCase() === "PDH");
  expect(pdh, "V011 seeds PDH").toBeTruthy();
  const spesifikasi = await fetchRows<{ id: string }>(
    request, `${PD_API}/spesifikasi?page=1&per_page=100&jenis_pakaian_dinas_id=${pdh!.id}`, pusat, "spesifikasi list");
  const created = await request.post(`${PD_API}/pengajuan`, {
    headers: { Authorization: `Bearer ${pusat}` },
    data: {
      nama: `E2E massal ${Date.now()}`, tahun: 2026,
      tgl_mulai: hari(-60), tgl_selesai: hari(300),
      is_reguler: true, pilihan_satker: "sebagian",
      jenis_pakaian_dinas_id: pdh!.id, spesifikasi_ids: [spesifikasi[0].id],
      satker_ids: ["0200010", "0200020"],
    },
  });
  expect(created.status(), await created.text()).toBe(201);
  const pengajuanId = (await created.json()).data.id as string;
  const rows = await fetchRows<{ id: string; satker_id: string }>(
    request, `${PD_API}/pengajuan/${pengajuanId}/satker?page=1&per_page=100`, pusat, "rows");
  expect(rows.length).toBe(2);
  return { pengajuanId, rows: rows.map((r) => r.id) };
}

test.describe("Pakaian Dinas — bulk approval", () => {
  test("wilayah forwards two satker with one click, then pusat approves both", async ({
    browser,
    request,
  }) => {
    const { pengajuanId, rows } = await kampanyeDuaSatker(request);
    expect((await aksiPakaian(request, "operator_a", rows[0], "submit")).aktivitas).toBe(1001);
    expect((await aksiPakaian(request, "operator_b", rows[1], "submit")).aktivitas).toBe(1001);
    const list = `${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker`;
    const statuses = async () => {
      const pusat = await tokenFor(request, "validator_pusat");
      const r = await fetchRows<{ id: string; aktivitas_id: number }>(
        request, `${PD_API}/pengajuan/${pengajuanId}/satker?page=1&per_page=100`, pusat, "rows");
      return rows.map((id) => r.find((x) => x.id === id)!.aktivitas_id);
    };

    // The satker's operator is offered no bulk controls.
    const operator = await browser.newContext({ storageState: storageStatePath("operator_a") });
    const po = await operator.newPage();
    await po.goto(list, { waitUntil: "domcontentloaded" });
    await expect(po.getByRole("link", { name: "Isi ukuran pegawai" })).toBeVisible({ timeout: 20000 });
    await expect(po.getByTestId("bilah-massal")).toHaveCount(0);
    await expect(po.getByTestId("pilih-satker")).toHaveCount(0);
    await operator.close();

    // Wilayah ticks everything waiting on it and forwards the lot.
    const wilayah = await browser.newContext({ storageState: storageStatePath("validator_wilayah") });
    const pw = await wilayah.newPage();
    await pw.goto(list, { waitUntil: "domcontentloaded" });
    await expect(pw.getByTestId("bilah-massal")).toBeVisible({ timeout: 20000 });
    await expect(pw.getByTestId("setujui-massal")).toBeDisabled();
    await pw.getByTestId("pilih-semua").check();
    await expect(pw.getByText("2 dipilih")).toBeVisible();
    await pw.getByTestId("setujui-massal").click();
    await expect(pw.getByTestId("dialog-konfirmasi")).toBeVisible();
    await pw.getByTestId("konfirmasi-lanjut").click();
    await expect(pw.getByTestId("hasil-massal")).toContainText("2 satker diproses", { timeout: 15000 });
    expect(await statuses()).toEqual([1004, 1004]);
    await wilayah.close();

    // Pusat approves both the same way.
    const pusatCtx = await browser.newContext({ storageState: storageStatePath("validator_pusat") });
    const pp = await pusatCtx.newPage();
    await pp.goto(list, { waitUntil: "domcontentloaded" });
    await expect(pp.getByTestId("bilah-massal")).toBeVisible({ timeout: 20000 });
    await pp.getByTestId("pilih-semua").check();
    await pp.getByTestId("setujui-massal").click();
    await expect(pp.getByTestId("dialog-konfirmasi")).toBeVisible();
    await pp.getByTestId("konfirmasi-lanjut").click();
    await expect(pp.getByTestId("hasil-massal")).toContainText("2 satker diproses", { timeout: 15000 });
    expect(await statuses()).toEqual([1008, 1008]);
    await pusatCtx.close();
  });
});

// ── Finding one satker among hundreds ───────────────────────────────────────
// A nationwide campaign carries every MySIMKARI satker (545 on staging). The list asked for the
// first 100 by name and stopped: a validator pusat or an admin could not reach the rest, and had
// no way to ask "which of these are waiting on me". It now searches, filters by status and pages.
test.describe("Pakaian Dinas — the satker list can be searched and narrowed by status", () => {
  test("a validator finds one satker by name and sees only what waits on them", async ({
    browser,
    request,
  }) => {
    const { pengajuanId, rows } = await kampanyeDuaSatker(request);
    // Jakpus (0200010) sorts first and belongs to operator_a: it goes to wilayah; Jaksel stays at Input.
    expect((await aksiPakaian(request, "operator_a", rows[0], "submit")).aktivitas).toBe(1001);

    const ctx = await browser.newContext({ storageState: storageStatePath("validator_wilayah") });
    const page = await ctx.newPage();
    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker`, { waitUntil: "domcontentloaded" });
    const kartu = page.getByRole("button", { name: "Lihat riwayat dan aksi" });
    await expect(kartu).toHaveCount(2, { timeout: 20000 });
    // The count says what it counts and out of what: employees who have filled in, of the roster.
    await expect(page.getByText(/· \d+ dari \d+ pegawai sudah mengisi/).first()).toBeVisible();
    // Two satker fit one page, so there is nothing to page through.
    await expect(page.getByRole("button", { name: "Selanjutnya" })).toBeDisabled();

    // Search by name, typed in lower case: the request carries it, and the list narrows to the one satker.
    const dicari = page.waitForResponse((r) => r.url().includes("/satker?") && r.url().includes("q=selatan"));
    await page.getByTestId("cari-satker").fill("selatan");
    await page.getByTestId("cari-satker-kirim").click();
    expect((await dicari).ok()).toBeTruthy();
    await expect(kartu).toHaveCount(1);
    await expect(page.getByRole("heading", { name: "KEJAKSAAN NEGERI JAKARTA SELATAN" })).toBeVisible();

    // A search with no match says so instead of showing a blank page.
    await page.getByTestId("cari-satker").fill("tidak ada satker bernama ini");
    await page.getByTestId("cari-satker-kirim").click();
    await expect(page.getByText("Tidak ada satker yang cocok dengan pencarian atau status ini.")).toBeVisible();

    // Reset brings both back; "waiting on me" leaves only the one wilayah can move.
    await page.getByTestId("cari-satker-reset").click();
    await expect(kartu).toHaveCount(2);
    const menunggu = page.waitForResponse((r) => r.url().includes("/satker?") && r.url().includes("status=1001"));
    await page.getByTestId("status-satker").selectOption("menunggu");
    expect((await menunggu).ok()).toBeTruthy();
    await expect(kartu).toHaveCount(1);
    await expect(page.getByRole("heading", { name: "KEJAKSAAN NEGERI JAKARTA PUSAT" })).toBeVisible();

    // Reset after a status was chosen empties the dropdown as well as the list. `selected` on the
    // options only sets a default, so once the user had picked one the dropdown kept showing it.
    await page.getByTestId("cari-satker-reset").click();
    await expect(page.getByTestId("status-satker")).toHaveValue("");
    await expect(kartu).toHaveCount(2);
    await ctx.close();
  });

  test("the server refuses a status that is not a workflow code", async ({ request }) => {
    const { pengajuanId } = await kampanyeDuaSatker(request);
    const pusat = await tokenFor(request, "validator_pusat");
    const res = await request.get(`${PD_API}/pengajuan/${pengajuanId}/satker?status=abc`, {
      headers: { Authorization: `Bearer ${pusat}` },
    });
    expect(res.status()).toBe(400);
  });
});

// ── An account that holds BOTH validator roles ──────────────────────────────
// One bulk bar served every row it was shown, labelled by the first. For an account with both
// roles (the seeded administrator has them all) "Pilih semua" ticked rows at wilayah AND pusat and
// "Teruskan ke Pusat" ran each row's own move: the satker waiting at wilayah went on to pusat, and
// the one already at pusat was given its FINAL approval by a button that said "forward".
test.describe("Pakaian Dinas — bulk actions for an account holding both validator roles", () => {
  test("forwarding the wilayah-stage rows leaves the pusat-stage row where it is", async ({
    browser,
    request,
  }) => {
    const { pengajuanId, rows } = await kampanyeDuaSatker(request);
    // rows[0] stays waiting at wilayah (1001); rows[1] is sent on and waits at pusat (1004).
    expect((await aksiPakaian(request, "operator_a", rows[0], "submit")).aktivitas).toBe(1001);
    expect((await aksiPakaian(request, "operator_b", rows[1], "submit")).aktivitas).toBe(1001);
    expect((await aksiPakaian(request, "validator_wilayah", rows[1], "approve")).aktivitas).toBe(1004);

    const ctx = await browser.newContext({ storageState: storageStatePath("admin") });
    const page = await ctx.newPage();
    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker`, { waitUntil: "domcontentloaded" });

    // One bar per move, not one for everything.
    const forward = page.locator('[data-testid="bilah-massal"][data-aksi="Teruskan ke pusat"]');
    const approve = page.locator('[data-testid="bilah-massal"][data-aksi="Setujui (selesai)"]');
    await expect(forward).toBeVisible({ timeout: 20000 });
    await expect(approve).toBeVisible();
    await expect(forward.getByTestId("setujui-massal")).toBeDisabled();

    // Pusat's bulk confirmation names the satker wilayah has not forwarded yet,
    // and cancelling it moves nothing.
    await approve.getByTestId("pilih-semua").check();
    await expect(approve).toContainText("1 dipilih");
    await approve.getByTestId("setujui-massal").click();
    await expect(page.getByTestId("dialog-peringatan")).toContainText("belum diteruskan");
    await page.getByTestId("konfirmasi-batal").click();
    await approve.getByTestId("pilih-semua").uncheck();
    await expect(approve).toContainText("0 dipilih");

    // Ticking the forward bar's "select all" selects its own row only.
    await forward.getByTestId("pilih-semua").check();
    await expect(forward).toContainText("1 dipilih");
    await expect(approve).toContainText("0 dipilih");
    await forward.getByTestId("setujui-massal").click();
    await expect(page.getByTestId("dialog-konfirmasi")).toBeVisible();
    await page.getByTestId("konfirmasi-lanjut").click();
    await expect(page.getByTestId("hasil-massal")).toContainText("1 satker diproses", { timeout: 15000 });

    const pusat = await tokenFor(request, "validator_pusat");
    const now = await fetchRows<{ id: string; aktivitas_id: number }>(
      request, `${PD_API}/pengajuan/${pengajuanId}/satker?page=1&per_page=100`, pusat, "rows");
    const status = (id: string) => now.find((x) => x.id === id)!.aktivitas_id;
    expect(status(rows[0]), "the wilayah-stage row was forwarded").toBe(1004);
    expect(status(rows[1]), "the pusat-stage row must NOT be finally approved by 'Teruskan'").toBe(1004);
    await ctx.close();
  });

  // Monitoring: the progress panel on top of the satker list says where the campaign stands, from the
  // whole campaign down to the satker, and the cards say "x dari y".
  test("the satker list opens with the progress of the campaign", async ({ browser, request }) => {
    const { pengajuanId } = await kampanyeDuaSatker(request);
    const ctx = await browser.newContext({ storageState: storageStatePath("admin") });
    const page = await ctx.newPage();
    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker`, { waitUntil: "domcontentloaded" });

    const panel = page.getByTestId("progres-kegiatan");
    await expect(panel).toBeVisible({ timeout: 20000 });
    // A fresh campaign: both satker are still at Input and nobody has submitted anything.
    await expect(page.getByTestId("progres-belum-mengajukan")).toContainText("2");
    await expect(page.getByTestId("progres-di-wilayah")).toContainText("0");
    await expect(page.getByTestId("progres-selesai")).toContainText("0");
    await expect(page.getByTestId("progres-pegawai")).toContainText("/");
    // The short list of who is furthest behind carries a way to the employees' page.
    await expect(page.getByTestId("progres-tertinggal")).toBeVisible();
    await expect(page.getByTestId("progres-lihat-pegawai").first()).toHaveAttribute("href", /\/isi$/);
    // Each satker card says how many of its roster have filled in.
    await expect(page.getByText(/\d+ dari \d+ pegawai sudah mengisi/).first()).toBeVisible();

    // The stage counts of a wilayah sit in their own column on a desktop. Below `sm` that column is
    // hidden, and the counts must not go with it: a phone gets them as one line under the name.
    const tahapRingkas = page.getByTestId("progres-wilayah-tahap-ringkas").first();
    await expect(tahapRingkas).toBeHidden();
    await page.setViewportSize({ width: 390, height: 800 });
    await expect(tahapRingkas).toBeVisible();
    await expect(tahapRingkas).toContainText(/Belum \d+ · Wilayah \d+ · Pusat \d+ · Selesai \d+/);
    await page.setViewportSize({ width: 1280, height: 720 });

    // The campaign list shows how far each campaign has got, and so does the dashboard.
    await page.goto(`${BASE}/pakaian-dinas/pengajuan`, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("progres-ringkas").first()).toBeVisible({ timeout: 20000 });
    await expect(page.getByTestId("progres-ringkas").first()).toContainText("satker selesai");
    await page.goto(`${BASE}/dashboard`, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("progres-pakaian-dashboard")).toBeVisible({ timeout: 20000 });
    await expect(page.getByTestId("progres-pakaian-kegiatan").first()).toHaveAttribute("href", /\/satker$/);
    await ctx.close();
  });

  // Tabel wilayah di panel progres: kotak cari dan ekspor di atasnya. Jawaban `/progres` disimulasikan
  // dengan 12 wilayah: lipatan awal 8 baris ("Tampilkan semua") baru terlihat bila wilayahnya lebih dari
  // 8, dan staging hanya punya segelintir.
  test("the wilayah progress table is searched and exported: the fold of eight rows hides nothing from the search or the file", async ({
    browser,
    request,
  }) => {
    const { pengajuanId } = await kampanyeDuaSatker(request);
    const ctx = await browser.newContext({ storageState: storageStatePath("admin") });
    const page = await ctx.newPage();
    const galatHalaman: string[] = [];
    page.on("pageerror", (e) => galatHalaman.push(String(e)));
    const wilayah = Array.from({ length: 12 }, (_, i) => ({
      wilayah_code: `W${i + 1}`,
      wilayah_nama: `Kejati Uji ${String(i + 1).padStart(2, "0")}`,
      satker_total: 3,
      tanpa_pegawai: 0,
      belum_mengajukan: 2,
      di_wilayah: 1,
      di_pusat: 0,
      selesai: 0,
      // Wilayah ke-3 tanpa pegawai: persennya kosong, bukan "-" (yang dibaca lembar kerja sebagai rumus).
      pegawai_total: i === 2 ? 0 : 20,
      pegawai_terisi: i === 2 ? 0 : i,
    }));
    await page.route(`**/pakaian-dinas/pengajuan/${pengajuanId}/progres`, (route) =>
      route.fulfill({
        json: {
          success: true,
          data: {
            ringkasan: {
              satker_total: 36,
              tanpa_pegawai: 0,
              belum_mengajukan: 24,
              di_wilayah: 12,
              di_pusat: 0,
              selesai: 0,
              pegawai_total: 220,
              pegawai_terisi: 66,
            },
            per_wilayah: wilayah,
            tertinggal: [],
          },
        },
      }),
    );
    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker`, { waitUntil: "domcontentloaded" });

    const tabel = page.getByTestId("progres-wilayah");
    const tampak = tabel.locator("tbody tr:visible");
    const cari = page.getByTestId("progres-wilayah-cari");
    await expect(tabel).toBeVisible({ timeout: 20000 });
    await expect(tampak, "folded to the first eight").toHaveCount(8);
    const unduh = async (id: string) => {
      const [berkas] = await Promise.all([page.waitForEvent("download"), page.getByTestId(id).click()]);
      return { nama: berkas.suggestedFilename(), isi: readFileSync((await berkas.path())!) };
    };
    const lembar = (b: Buffer) => b.toString("utf8").slice(1).split("\r\n").filter(Boolean).map((l) => l.split(";"));

    // The file is the whole list, not the eight rows on show.
    const semua = await unduh("progres-wilayah-ekspor-csv");
    expect(semua.nama).toMatch(/^Progres-pakaian-dinas-per-wilayah_\d{4}-\d{2}-\d{2}\.csv$/);
    const dasar = lembar(semua.isi);
    expect(dasar[0], "the screen's two figure columns come apart so they can be summed").toEqual([
      "Wilayah", "Satker", "Belum mengajukan", "Di wilayah", "Di pusat", "Selesai",
      "Pegawai sudah mengisi", "Pegawai di roster", "Terisi (%)",
    ]);
    expect(dasar.length, "header + 12 wilayah").toBe(13);
    expect(dasar[12], "the twelfth, below the fold").toEqual(["Kejati Uji 12", "3", "2", "1", "0", "0", "11", "20", "55"]);
    expect(dasar[3][8], "no employees: empty, not a dash a spreadsheet would run").toBe("");

    // A wilayah below the fold is found: while searching, the fold does not apply.
    await cari.fill("uji 12");
    await expect(tampak).toHaveCount(1);
    await expect(tampak.first()).toContainText("Kejati Uji 12");
    await expect(page.getByTestId("progres-wilayah-cari-hasil")).toHaveText("1 cocok");
    await expect(page.getByTestId("progres-wilayah-semua"), "the show-all button is moot while searching").toBeHidden();
    const sempit = lembar((await unduh("progres-wilayah-ekspor-csv")).isi);
    expect(sempit.length, "header + the one match").toBe(2);
    expect(sempit[1][0]).toBe("Kejati Uji 12");
    // The figures are not searched: 55% and 11 are in the row, not in its search text.
    await cari.fill("55");
    await expect(page.getByTestId("progres-wilayah-cari-kosong")).toBeVisible();
    for (const id of ["excel", "csv", "pdf"]) {
      await expect(page.getByTestId(`progres-wilayah-ekspor-${id}`)).toBeDisabled();
    }

    // Excel: a real .xlsx came down from the page; a panic inside it would have given nothing.
    await cari.fill("");
    await expect(tampak).toHaveCount(8);
    const excel = await unduh("progres-wilayah-ekspor-excel");
    expect(excel.isi.subarray(0, 2).toString("latin1"), "an xlsx is a zip").toBe("PK");
    // The counts are numbers in the sheet: text is ignored by SUM, so a column written as text adds up to
    // zero. (The zip is stored without compression, so the sheet's XML is readable in the bytes.)
    const xml = excel.isi.toString("latin1");
    expect(xml, "the satker count of the first wilayah is a number").toContain('<c r="B2" s="0"><v>3</v></c>');
    expect((xml.match(/<c r="B\d+" s="0"><v>/g) ?? []).length, "every wilayah's count, none left as text").toBe(12);
    expect(xml, "the wilayah name stays text").toContain('<c r="A2" s="0" t="inlineStr">');
    expect(xml, "no employees: an empty text cell, not a made-up zero").toContain('<c r="I4" s="0" t="inlineStr">');

    // PDF: the print copy holds the searched rows, all twelve with an empty search.
    await page.evaluate(() => {
      (window as unknown as { __cetak: number[] }).__cetak = [];
      window.print = () => {
        const a = document.getElementById("area-cetak");
        (window as unknown as { __cetak: number[] }).__cetak.push(a ? a.querySelectorAll("tbody tr").length : -1);
      };
    });
    await page.getByTestId("progres-wilayah-ekspor-pdf").click();
    expect((await page.evaluate(() => (window as unknown as { __cetak: number[] }).__cetak))[0]).toBe(12);

    // Folding still works with an empty search.
    await page.getByTestId("progres-wilayah-semua").click();
    await expect(tampak).toHaveCount(12);
    expect(galatHalaman, "no error thrown inside the page").toEqual([]);
    await ctx.close();
  });

  // The warning follows the scope of the action. Moving ONE satker on is only about THAT satker:
  // another satker that has not been forwarded, or has not submitted, must not show up in it.
  test("a single satker's confirmation does not warn about other satker", async ({ browser, request }) => {
    const { pengajuanId, rows } = await kampanyeDuaSatker(request);
    // rows[0] waits at wilayah (1001), rows[1] has been sent on and waits at pusat (1004).
    expect((await aksiPakaian(request, "operator_a", rows[0], "submit")).aktivitas).toBe(1001);
    expect((await aksiPakaian(request, "operator_b", rows[1], "submit")).aktivitas).toBe(1001);
    expect((await aksiPakaian(request, "validator_wilayah", rows[1], "approve")).aktivitas).toBe(1004);

    const ctx = await browser.newContext({ storageState: storageStatePath("validator_pusat") });
    const page = await ctx.newPage();
    const kesiapan: string[] = [];
    page.on("request", (r) => { if (r.url().includes("/kesiapan")) kesiapan.push(r.url()); });
    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker`, { waitUntil: "domcontentloaded" });

    // Open the pusat-stage row and press its OWN approve button (not the bulk bar's).
    await page.getByRole("button", { name: "Lihat riwayat dan aksi" }).nth(1).click();
    await page.locator("button:not([disabled])", { hasText: "Setujui (selesai)" }).last().click();
    await expect(page.getByTestId("dialog-konfirmasi").or(page.getByRole("dialog")).or(page.locator("textarea")).first())
      .toBeVisible({ timeout: 15000 });

    // The question went out for THIS satker only, never as a campaign-wide count.
    await expect.poll(() => kesiapan.length, { timeout: 15000 }).toBeGreaterThan(0);
    expect(kesiapan.every((u) => u.includes("tahap=satker") && u.includes("satker_code=")), kesiapan.join(" | ")).toBe(true);

    // And whatever it says is about that satker: the other row (still at wilayah) is not named.
    const peringatan = page.getByTestId("dialog-peringatan");
    if (await peringatan.count()) {
      await expect(peringatan).not.toContainText("belum diteruskan");
      await expect(peringatan).not.toContainText("belum mengajukan");
      await expect(peringatan).toContainText("satker ini");
    }
    await ctx.close();
  });

  // A tick is the satker AND the move it was ticked for. Ticked as a bare id, a satker forwarded
  // from its own panel kept its tick and turned up selected on the final-approval bar, whose button
  // then finished it too.
  test("a tick does not follow a satker to the next stage when it is forwarded from its panel", async ({
    browser,
    request,
  }) => {
    const { pengajuanId, rows } = await kampanyeDuaSatker(request);
    expect((await aksiPakaian(request, "operator_a", rows[0], "submit")).aktivitas).toBe(1001);
    expect((await aksiPakaian(request, "operator_b", rows[1], "submit")).aktivitas).toBe(1001);
    expect((await aksiPakaian(request, "validator_wilayah", rows[1], "approve")).aktivitas).toBe(1004);

    const ctx = await browser.newContext({ storageState: storageStatePath("admin") });
    const page = await ctx.newPage();
    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker`, { waitUntil: "domcontentloaded" });
    const approve = page.locator('[data-testid="bilah-massal"][data-aksi="Setujui (selesai)"]');
    await expect(approve).toBeVisible({ timeout: 20000 });

    // A (waiting at wilayah) is ticked for "forward", B (waiting at pusat) for "approve".
    await page.getByRole("checkbox", { name: "Pilih KEJAKSAAN NEGERI JAKARTA PUSAT" }).check();
    await page.getByRole("checkbox", { name: "Pilih KEJAKSAAN NEGERI JAKARTA SELATAN" }).check();
    await expect(approve).toContainText("1 dipilih");

    // Forward A on its own, from its panel.
    // `exact`: the confirm dialog's own heading is "Teruskan ke Pusat — KEJAKSAAN NEGERI JAKARTA
    // PUSAT", and a substring match made the dialog a second match for as long as it was
    // still closing (a strict-mode violation, thrown at once, not retried).
    const kartuA = page.getByTestId("kartu-satker").filter({
      has: page.getByRole("heading", { name: "KEJAKSAAN NEGERI JAKARTA PUSAT", exact: true }),
    });
    await kartuA.getByRole("button", { name: "Lihat riwayat dan aksi" }).click();
    await page.getByRole("button", { name: "Teruskan ke pusat", exact: true }).click();
    await page.getByRole("button", { name: "Kirim", exact: true }).click();
    await expect(kartuA).toContainText("Diajukan ke Pusat", { timeout: 20000 });

    // A is now at pusat too, but nobody ticked it for approval: only B is selected there.
    await expect(approve).toContainText("1 dipilih");
    await expect(approve.getByTestId("setujui-massal")).toContainText("(1)");
    await ctx.close();
  });
});

// ── Handovers tell the next role ────────────────────────────────────────────
// A satker moving to the next role used to tell nobody: the work sat in a list
// until the next role happened to open it, and the dashboard's "Perlu Tindakan"
// did not count it. The next role is now notified, and the dashboard counts what
// waits on the caller.
test.describe("Pakaian Dinas — a handover tells the next role", () => {
  const NOTIF = `${PD_API.replace("/pakaian-dinas", "")}/notifikasi?page=1&per_page=50`;
  const inbox = async (request: APIRequestContext, role: Role) => {
    const token = await tokenFor(request, role);
    const res = await request.get(NOTIF, { headers: { Authorization: `Bearer ${token}` } });
    expect(res.ok(), await res.text()).toBeTruthy();
    return ((await res.json()).data ?? []) as { title: string; message: string }[];
  };
  const dikenal = async (request: APIRequestContext, role: Role) => {
    // Opening the campaign list is how a user becomes reachable.
    const token = await tokenFor(request, role);
    const res = await request.get(`${PD_API}/pengajuan?page=1&per_page=1`, {
      headers: { Authorization: `Bearer ${token}` },
    });
    expect(res.ok(), await res.text()).toBeTruthy();
  };

  test("wilayah is told when an operator submits, and the operator when it is returned", async ({
    request,
  }) => {
    await dikenal(request, "validator_wilayah");
    await dikenal(request, "operator_a");
    const { rowId } = await kampanyeBaru(request);
    const note = `Ukuran celana tidak sesuai ${Date.now()}`;

    expect((await aksiPakaian(request, "operator_a", rowId, "submit")).aktivitas).toBe(1001);
    const wilayah = await inbox(request, "validator_wilayah");
    expect(
      wilayah.some((n) => n.title === "Pakaian dinas menunggu pemeriksaan Anda"),
      "wilayah is told something is waiting",
    ).toBe(true);

    expect(
      (await aksiPakaian(request, "validator_wilayah", rowId, "reject", note)).aktivitas,
    ).toBe(1003);
    const operator = await inbox(request, "operator_a");
    expect(
      operator.some((n) => n.title.includes("dikembalikan") && n.message.includes(note)),
      "the operator is told, with the validator's own words",
    ).toBe(true);
  });

  test("the wilayah dashboard counts the satker waiting on it", async ({ browser, request }) => {
    await dikenal(request, "validator_wilayah");
    const { rowId } = await kampanyeBaru(request);
    expect((await aksiPakaian(request, "operator_a", rowId, "submit")).aktivitas).toBe(1001);

    const ctx = await browser.newContext({ storageState: storageStatePath("validator_wilayah") });
    const page = await ctx.newPage();
    await page.goto(`${BASE}/dashboard`, { waitUntil: "domcontentloaded" });
    const tile = page.getByTestId("menunggu-pakaian-dinas");
    await expect(tile).toBeVisible({ timeout: 30000 });
    await expect(tile).toContainText("Pakaian dinas menunggu");
    await expect(tile).toContainText("menunggu pemeriksaan Anda");
    await ctx.close();

    // A role with no turn in the flow gets no tile. approver_satker holds that one
    // role alone; the e2e "admin" is the base seed user in CI and holds every role
    // (validator_wilayah among them), so it rightly has a turn and a tile.
    const luar = await browser.newContext({ storageState: storageStatePath("approver_satker") });
    const pl = await luar.newPage();
    await pl.goto(`${BASE}/dashboard`, { waitUntil: "domcontentloaded" });
    await expect(pl.getByText("Perlu Tindakan")).toBeVisible({ timeout: 30000 });
    await expect(pl.getByTestId("menunggu-pakaian-dinas")).toHaveCount(0);
    await luar.close();
  });
});

// ── What the system already knows is not retyped ────────────────────────────
// A pegawai's sizes are on their own profile (the Ukuran page). The operator
// filling the satker's campaign typed them again. The table now offers them with ONE click per
// row, and takes nothing the operator did not click: what is saved is what was chosen.
test.describe("Pakaian Dinas — the table offers the sizes already on record", () => {
  test.use({ storageState: storageStatePath("operator_a") });

  test("a pegawai with a profile is offered its sizes in one click, saved at once, and still there after a reload", async ({
    page,
    request,
  }) => {
    // operator_a is also the employee on the roster of 0200010: set their own profile.
    const token = await tokenFor(request, "operator_a");
    const auth = { Authorization: `Bearer ${token}` };
    // Since V019 the profile is per specification: seed every choice field by its size family.
    const kolomProfil = await fetchRows<{ spesifikasi_id: string; ukuran_group: string; tipe: string }>(
      request,
      `${PD_API}/ukuran-profil`,
      token,
      "profile columns",
    );
    const perGrup: Record<string, string> = { BAJU: "L", CELANA: "32", SEPATU: "41" };
    const profil = await request.put(`${PD_API}/ukuran-profil`, {
      headers: auth,
      data: {
        ukuran: kolomProfil
          .filter((k) => k.tipe === "PILIHAN" && perGrup[k.ukuran_group])
          .map((k) => ({ spesifikasi_id: k.spesifikasi_id, ukuran: perGrup[k.ukuran_group] })),
        with_hijab: false,
      },
    });
    expect(profil.ok(), await profil.text()).toBeTruthy();

    const { pengajuanId } = await kampanyeBaru(request);
    const isi = `${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/isi`;
    await page.goto(isi, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });

    const baris = barisPegawai(page, NIP_OPERATOR_A);
    const selects = baris.getByTestId("ukuran-pilihan");
    expect(await selects.count()).toBeGreaterThan(0);
    // Offered, not filled in behind the operator's back.
    for (let i = 0; i < (await selects.count()); i++) {
      await expect(selects.nth(i)).toHaveValue("");
    }
    await expect(page.getByTestId("pengisian-hitungan")).toContainText("0 dari");

    const simpan = tungguSimpan(page, NIP_OPERATOR_A);
    await baris.getByTestId("pakai-usulan").click();
    expect((await simpan).ok()).toBeTruthy();
    for (let i = 0; i < (await selects.count()); i++) {
      await expect(selects.nth(i), "no column is left for the operator to retype").not.toHaveValue("");
    }
    await expect(baris.getByTestId("status-baris")).toHaveText("Tersimpan");
    await expect(page.getByTestId("pengisian-hitungan"), "the count follows the save").toContainText("1 dari");

    const pusat = await tokenFor(request, "validator_pusat");
    const roster = await request.get(
      `${PD_API}/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/pegawai`,
      { headers: { Authorization: `Bearer ${pusat}` } },
    );
    const saved = (await roster.json()).data.pegawai.find(
      (p: { nip: string }) => p.nip === NIP_OPERATOR_A,
    );
    expect(saved.sudah_diisi).toBe(true);
    expect(["L", "32", "41"]).toContain(saved.ukuran[0].ukuran);

    // "Tidak terhapus ketika di refresh": the page is read again from the server.
    await page.reload({ waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    for (let i = 0; i < (await selects.count()); i++) {
      await expect(selects.nth(i)).not.toHaveValue("");
    }
    await expect(page.getByTestId("pengisian-hitungan")).toContainText("1 dari");
  });
});

// ── Isian langsung: tiap perubahan tersimpan sendiri ────────────────────────
// Tabel dulu menuntut satu klik "Isi Ukuran" dan satu jendela per pegawai: 200 pegawai = 200 jendela.
// Kini ukuran dipilih di selnya dan tersimpan sendiri. Yang diuji di bawah bukan sekadar "tersimpan"
// tetapi hal-hal yang membuat penyimpanan otomatis bisa salah diam-diam: dua perubahan beruntun yang
// berlomba, kegagalan di baris yang tak terlihat, dan operasi lain yang memuat ulang daftar.
test.describe("Pakaian Dinas — pengisian: isian langsung tersimpan sendiri", () => {
  test.use({ storageState: storageStatePath("operator_a") });

  async function buka(page: Page, request: APIRequestContext) {
    const { pengajuanId } = await kampanyeBaru(request);
    const pusat = await tokenFor(request, "validator_pusat");
    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/isi`, {
      waitUntil: "domcontentloaded",
    });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    const baris = barisPegawai(page, NIP_OPERATOR_A);
    const pilihan = baris.getByTestId("ukuran-pilihan").first();
    await expect(pilihan).toBeVisible();
    const opsi = await pilihan.locator("option").evaluateAll((os) =>
      (os as HTMLOptionElement[]).map((o) => o.value).filter((v) => v !== ""),
    );
    expect(opsi.length, "the column offers at least two sizes").toBeGreaterThan(1);
    const tersimpan = async () =>
      (
        (
          await (
            await request.get(`${PD_API}/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/pegawai`, {
              headers: { Authorization: `Bearer ${pusat}` },
            })
          ).json()
        ).data.pegawai as Array<{
          nip: string;
          sudah_diisi: boolean;
          dikeluarkan: boolean;
          ukuran: Array<{ ukuran: string }>;
        }>
      ).find((p) => p.nip === NIP_OPERATOR_A)!;
    return { pengajuanId, baris, pilihan, opsi, tersimpan };
  }

  test("a size picked in the table is saved with no button, and shows after a reload", async ({
    page,
    request,
  }) => {
    const { baris, pilihan, opsi, tersimpan } = await buka(page, request);
    await expect(baris.getByRole("button", { name: /^(Isi|Ubah) ukuran/i }), "the action column is gone").toHaveCount(0);
    await expect(page.getByTestId("pengisian-hitungan")).toContainText("0 dari");

    const simpan = tungguSimpan(page, NIP_OPERATOR_A);
    await pilihan.selectOption(opsi[0]);
    expect((await simpan).ok()).toBeTruthy();
    await expect(baris.getByTestId("status-baris")).toHaveText("Tersimpan");
    await expect(page.getByTestId("pengisian-hitungan")).toContainText("1 dari");
    expect((await tersimpan()).ukuran.map((u) => u.ukuran)).toEqual([opsi[0]]);

    await page.reload({ waitUntil: "domcontentloaded" });
    await expect(barisPegawai(page, NIP_OPERATOR_A).getByTestId("ukuran-pilihan").first()).toHaveValue(opsi[0]);

    // Emptying the cell is a save too: the size is removed, and the satker no longer counts it as filled.
    const kosongkan = tungguSimpan(page, NIP_OPERATOR_A);
    await barisPegawai(page, NIP_OPERATOR_A).getByTestId("ukuran-pilihan").first().selectOption("");
    expect((await kosongkan).ok()).toBeTruthy();
    expect((await tersimpan()).sudah_diisi).toBe(false);
    await expect(page.getByTestId("pengisian-hitungan")).toContainText("0 dari");
  });

  test("two quick changes to one row are sent one after the other, and the newest one wins", async ({
    page,
    request,
  }) => {
    const { baris, pilihan, opsi, tersimpan } = await buka(page, request);
    // The first request is held back. If the second were sent at once, it would reach the server FIRST
    // and the older one would land last and overwrite it: the row would end with the OLDER size.
    const terkirim: Array<{ at: number; ukuran: string[] }> = [];
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, async (route) => {
      if (route.request().method() !== "PUT") return route.continue();
      const badan = route.request().postDataJSON() as { ukuran: Array<{ ukuran: string }> };
      terkirim.push({ at: Date.now(), ukuran: badan.ukuran.map((u) => u.ukuran) });
      if (terkirim.length === 1) await new Promise((r) => setTimeout(r, 1500));
      await route.continue();
    });

    // Both answers are awaited before the server is read: with the old request still in flight, a read
    // taken at "Tersimpan" sees the newest size and misses the older one landing on top of it afterwards.
    let dijawab = 0;
    page.on("response", (r) => {
      if (r.request().method() === "PUT" && r.url().endsWith(`/pegawai/${NIP_OPERATOR_A}`)) dijawab++;
    });
    await pilihan.selectOption(opsi[0]);
    await pilihan.selectOption(opsi[1]);
    await expect(baris.getByTestId("status-baris")).toHaveText("Tersimpan", { timeout: 20000 });
    await expect.poll(() => terkirim.length, { timeout: 20000 }).toBe(2);
    await expect.poll(() => dijawab, { timeout: 20000 }).toBe(2);

    expect(terkirim[0].ukuran).toEqual([opsi[0]]);
    expect(terkirim[1].ukuran, "the second request carries the NEWEST state").toEqual([opsi[1]]);
    expect(
      terkirim[1].at - terkirim[0].at,
      "the second request waited for the first to finish instead of racing it",
    ).toBeGreaterThanOrEqual(1400);
    expect((await tersimpan()).ukuran.map((u) => u.ukuran)).toEqual([opsi[1]]);
  });

  test("a save that fails says so on its row, keeps the choice, holds Ajukan, and Coba lagi sends it", async ({
    page,
    request,
  }) => {
    const { baris, pilihan, opsi, tersimpan } = await buka(page, request);
    let gagal = true;
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, (route) =>
      route.request().method() === "PUT" && gagal ? route.abort("failed") : route.continue(),
    );

    await pilihan.selectOption(opsi[0]);
    await expect(baris.locator("[data-status=gagal]")).toBeVisible({ timeout: 15000 });
    await expect(pilihan, "the choice stays on screen").toHaveValue(opsi[0]);
    // Not buried in a row somewhere down a long list: the page says so, and nothing is submitted over it.
    await expect(page.getByTestId("pengisian-tertunda")).toContainText("1 baris belum tersimpan");
    await expect(page.getByTestId("ajukan-pengisian")).toBeDisabled();
    await expect(page.getByTestId("unggah-excel")).toBeDisabled();
    expect((await tersimpan()).sudah_diisi, "nothing reached the server").toBe(false);

    gagal = false;
    const ulang = tungguSimpan(page, NIP_OPERATOR_A);
    await baris.getByTestId("coba-lagi").click();
    expect((await ulang).ok()).toBeTruthy();
    await expect(baris.getByTestId("status-baris")).toHaveText("Tersimpan");
    await expect(page.getByTestId("pengisian-tertunda")).toHaveCount(0);
    await expect(page.getByTestId("ajukan-pengisian")).toBeEnabled();
    expect((await tersimpan()).ukuran.map((u) => u.ukuran)).toEqual([opsi[0]]);
  });

  test("an upload waits while a row is still saving, and goes through afterwards", async ({
    page,
    request,
  }) => {
    const { pilihan, opsi } = await buka(page, request);
    const unggahan: string[] = [];
    page.on("request", (r) => {
      if (r.method() === "POST" && r.url().includes("/ukuran-excel")) unggahan.push(r.url());
    });
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, async (route) => {
      if (route.request().method() === "PUT") await new Promise((r) => setTimeout(r, 1500));
      await route.continue();
    });

    await pilihan.selectOption(opsi[0]);
    // The save is in flight: the upload button is held, and a file handed in anyway is refused with the reason.
    await expect(page.getByTestId("unggah-excel")).toBeDisabled();
    await page.getByTestId("berkas-excel").setInputFiles({
      name: "isi.xlsx",
      mimeType: "application/octet-stream",
      buffer: buatXlsx([["NIP"]]),
    });
    await expect(page.getByTestId("excel-galat-umum")).toContainText("tersimpan");
    expect(unggahan, "a held upload costs no request").toEqual([]);

    await expect(page.getByTestId("unggah-excel")).toBeEnabled({ timeout: 20000 });
  });

  test("a pegawai who needs no clothing is taken out in two clicks, and put back", async ({
    page,
    request,
  }) => {
    const { baris } = await buka(page, request);
    const total = async () => Number(((await page.getByTestId("pengisian-hitungan").innerText()).match(/dari\s+(\d+)/) ?? [])[1]);
    // The CI satker has ONE employee, so excluding them takes the count to 0: assert the change, not a size.
    const sebelum = await total();
    expect(sebelum, "there is someone to exclude").toBeGreaterThan(0);

    await baris.getByTestId("keluarkan-pegawai").click();
    // The first click only asks: nothing has changed yet.
    await expect(baris.getByTestId("keluarkan-yakin")).toBeVisible();
    expect(await total()).toBe(sebelum);
    await baris.getByTestId("keluarkan-yakin").click();

    await expect(barisPegawai(page, NIP_OPERATOR_A)).toHaveCount(0, { timeout: 15000 });
    await expect(page.getByTestId("pengisian-dikeluarkan")).toContainText(NIP_OPERATOR_A);
    expect(await total(), "the excluded person is out of the denominator").toBe(sebelum - 1);

    await page.getByTestId("pengisian-dikeluarkan").getByTestId("masukkan-kembali").first().click();
    await expect(barisPegawai(page, NIP_OPERATOR_A)).toHaveCount(1, { timeout: 15000 });
    expect(await total()).toBe(sebelum);
  });

  // ── Meninggalkan halaman, dan aksi yang memuat ulang daftar ──────────────────
  // Penyimpanan otomatis berjalan di belakang layar. Tiga cara ia bisa kehilangan pekerjaan tanpa kabar:
  // halaman ditinggalkan selagi suntingan kedua mengantre, daftar dimuat ulang (konfirmasi yang sudah
  // terbuka) selagi sebuah baris gagal, dan tab ditutup.
  test("leaving while a second edit is queued still saves the newest one, and reopening shows it", async ({
    page,
    request,
  }) => {
    const { pilihan, opsi, tersimpan } = await buka(page, request);
    const terkirim: string[][] = [];
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, async (route) => {
      if (route.request().method() !== "PUT") return route.continue();
      const badan = route.request().postDataJSON() as { ukuran: Array<{ ukuran: string }> };
      terkirim.push(badan.ukuran.map((u) => u.ukuran));
      // The first request is held, so the second edit is still QUEUED when the page is left.
      if (terkirim.length === 1) await new Promise((r) => setTimeout(r, 1500));
      await route.continue();
    });
    await pilihan.selectOption(opsi[0]);
    await pilihan.selectOption(opsi[1]);
    await page.getByRole("link", { name: "Kembali ke daftar satker" }).click();

    await expect
      .poll(async () => (await tersimpan()).ukuran.map((u) => u.ukuran), {
        timeout: 20000,
        message: "the queued edit was dropped with the page: the server holds the first size, not the newest",
      })
      .toEqual([opsi[1]]);
    expect(terkirim, "both requests were sent even though the page was gone").toEqual([[opsi[0]], [opsi[1]]]);

    // Back inside the app: the roster is read again, after the saves have landed, not served from the
    // copy loaded before them (that showed the old size, which the operator then typed over).
    await page.goBack();
    await expect(barisPegawai(page, NIP_OPERATOR_A).getByTestId("ukuran-pilihan").first()).toHaveValue(opsi[1], {
      timeout: 20000,
    });
  });

  test("closing the tab while a row is unsaved asks first, and asks nothing once it is saved", async ({
    page,
    request,
  }) => {
    const { baris, pilihan, opsi } = await buka(page, request);
    const dialog: string[] = [];
    page.on("dialog", (d) => {
      dialog.push(d.type());
      void d.dismiss();
    });
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, async (route) => {
      if (route.request().method() === "PUT") await new Promise((r) => setTimeout(r, 1500));
      await route.continue();
    });
    // A real click first: the browser asks only a page the person has interacted with.
    await page.getByTestId("pengisian-tabel").click({ position: { x: 4, y: 4 } });
    await pilihan.selectOption(opsi[0]);
    await page.close({ runBeforeUnload: true });
    await expect.poll(() => dialog, { timeout: 5000 }).toContain("beforeunload");

    await expect(baris.getByTestId("status-baris")).toHaveText("Tersimpan", { timeout: 20000 });
    dialog.length = 0;
    await page.close({ runBeforeUnload: true });
    await new Promise((r) => setTimeout(r, 700));
    expect(dialog, "nothing is unsaved any more: no prompt").toEqual([]);
  });

  test("an open exclusion prompt cannot be confirmed while a save has failed", async ({ page, request }) => {
    const { baris, pilihan, opsi, tersimpan } = await buka(page, request);
    await baris.getByTestId("keluarkan-pegawai").click();
    await expect(baris.getByTestId("keluarkan-yakin")).toBeEnabled();

    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, (route) =>
      route.request().method() === "PUT" ? route.abort("failed") : route.continue(),
    );
    await pilihan.selectOption(opsi[0]);
    await expect(baris.locator("[data-status=gagal]")).toBeVisible({ timeout: 15000 });

    // The prompt was opened BEFORE the failure; confirming it would reload the list and drop the edit.
    await expect(baris.getByTestId("keluarkan-yakin")).toBeDisabled();
    await baris.getByTestId("keluarkan-yakin").click({ force: true });
    await page.waitForTimeout(800);
    await expect(barisPegawai(page, NIP_OPERATOR_A), "the row, its failure and its retry are all still there").toHaveCount(1);
    await expect(baris.getByTestId("coba-lagi")).toBeVisible();
    await expect(pilihan, "the unsaved choice is still on screen").toHaveValue(opsi[0]);
    expect((await tersimpan()).dikeluarkan, "nobody was excluded").toBe(false);
  });

  test("an open Ajukan confirmation cannot submit over a row that failed to save", async ({ page, request }) => {
    const { baris, pilihan, opsi } = await buka(page, request);
    await pilihan.selectOption(opsi[0]);
    await expect(baris.getByTestId("status-baris")).toHaveText("Tersimpan");
    const diajukan: string[] = [];
    page.on("request", (r) => {
      if (r.method() === "POST" && r.url().endsWith("/validator-action")) diajukan.push(r.url());
    });

    await page.getByTestId("ajukan-pengisian").click();
    await expect(page.getByTestId("dialog-konfirmasi")).toBeVisible();
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, (route) =>
      route.request().method() === "PUT" ? route.abort("failed") : route.continue(),
    );
    // Behind the modal, by keyboard: a row can still change and fail while the confirmation is open.
    await pilihan.selectOption(opsi[1]);
    await expect(baris.locator("[data-status=gagal]")).toBeVisible({ timeout: 15000 });

    await page.getByTestId("konfirmasi-lanjut").click();
    await expect(page.getByTestId("dialog-konfirmasi")).toHaveCount(0);
    await expect(page.getByText("Masih ada perubahan yang belum tersimpan")).toBeVisible();
    expect(diajukan, "the submission was not sent").toEqual([]);
  });

  // ── Pencarian ──────────────────────────────────────────────────────────────
  // Satker besar berisi ratusan orang. Kotak pencarian (komponen bersama lib_ui `TableSearch`) menyaring
  // di browser, karena seluruh roster sudah dimuat; barisnya DISEMBUNYIKAN, tidak dibuat ulang.
  test("the search box finds an employee by name, NIP or job title, and by several words", async ({
    page,
    request,
  }) => {
    const { baris } = await buka(page, request);
    const kotak = page.getByTestId("pengisian-cari");
    await expect(kotak).toBeVisible();
    await expect(page.getByTestId("pengisian-cari-hasil"), "no count while nothing is searched").toHaveCount(0);
    // name (any case), part of the NIP, the whole NIP, job title, and words from different columns
    for (const kueri of ["jakpus", "JAKPUS", "00000001", "200000000000000001", "operator satker", "jakpus penata muda"]) {
      await kotak.fill(kueri);
      await expect(baris, `"${kueri}" finds the employee`).toBeVisible();
      await expect(page.getByTestId("pengisian-cari-hasil")).toHaveText("1 cocok");
    }

    // Every word has to be there: one that is missing drops the row.
    await kotak.fill("jakpus zzzz");
    await expect(baris).toBeHidden();
    await expect(page.getByTestId("pengisian-cari-hasil")).toHaveText("0 cocok");
    await expect(page.getByTestId("pengisian-cari-kosong")).toContainText("jakpus zzzz");
    await expect(page.getByTestId("pengisian-tabel"), "the empty table is hidden with its rows").toBeHidden();

    await page.getByRole("button", { name: "Hapus pencarian" }).click();
    await expect(kotak).toHaveValue("");
    await expect(baris).toBeVisible();
    await kotak.fill("jakpus");
    await kotak.press("Escape");
    await expect(kotak, "Esc clears the box").toHaveValue("");
  });

  test("searching hides a row without rebuilding it: a save in flight and its status survive", async ({
    page,
    request,
  }) => {
    const { baris, pilihan, opsi, tersimpan } = await buka(page, request);
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, async (route) => {
      if (route.request().method() === "PUT") await new Promise((r) => setTimeout(r, 1200));
      await route.continue();
    });
    const kotak = page.getByTestId("pengisian-cari");
    await pilihan.selectOption(opsi[0]);
    await kotak.fill("zzzz");
    await expect(baris).toBeHidden();
    await expect
      .poll(async () => (await tersimpan()).ukuran.map((u) => u.ukuran), {
        timeout: 15000,
        message: "the save finished although its row was hidden by the search",
      })
      .toEqual([opsi[0]]);

    await kotak.fill("");
    await expect(pilihan, "the same row, still holding the choice").toHaveValue(opsi[0]);
    // A rebuilt row would start from "no status": this one still says what happened to its save.
    await expect(baris.getByTestId("status-baris")).toHaveText("Tersimpan");
  });

  test("an excluded employee is found by the search too, so they can be put back", async ({ page, request }) => {
    const { baris } = await buka(page, request);
    await baris.getByTestId("keluarkan-pegawai").click();
    await baris.getByTestId("keluarkan-yakin").click();
    await expect(barisPegawai(page, NIP_OPERATOR_A)).toHaveCount(0, { timeout: 15000 });
    const dikeluarkan = page.getByTestId("pengisian-dikeluarkan");
    await expect(dikeluarkan).toBeVisible();

    const kotak = page.getByTestId("pengisian-cari");
    await kotak.fill("jakpus");
    await expect(dikeluarkan.getByTestId("masukkan-kembali")).toBeVisible();
    await expect(page.getByTestId("pengisian-cari-hasil")).toHaveText("1 cocok");
    await kotak.fill("zzzz");
    await expect(dikeluarkan, "nothing matches: the excluded list steps aside too").toBeHidden();
    await expect(page.getByTestId("pengisian-cari-kosong")).toBeVisible();

    await kotak.fill("jakpus");
    await dikeluarkan.getByTestId("masukkan-kembali").click();
    await expect(barisPegawai(page, NIP_OPERATOR_A)).toHaveCount(1, { timeout: 15000 });
    await expect(kotak, "the query survives the list being reloaded").toHaveValue("jakpus");
  });

  // ── Ekspor ─────────────────────────────────────────────────────────────────
  // Tombol Excel, CSV, PDF (komponen bersama lib_ui `ExportBar`) mengekspor yang TAMPIL: baris yang lolos
  // pencarian, dengan pilihan yang sedang terpampang walau belum tersimpan.
  // Excel dibuat di browser (WASM) oleh penulis xlsx kecil di lib_ui. Pustaka pertama yang dicoba,
  // rust_xlsxwriter, PANIK di WASM ("time not implemented on this platform") dan menambah 530 KB; tes
  // host tak menjalankan jalur WASM, jadi hanya unduhan sungguhan di browser yang membuktikan Excel jalan.
  test("the export buttons give Excel, CSV and a print copy of exactly what the table shows", async ({
    page,
    request,
  }) => {
    const galatHalaman: string[] = [];
    page.on("pageerror", (e) => galatHalaman.push(String(e)));
    const { pilihan, opsi } = await buka(page, request);
    const unduh = async (id: string) => {
      const [berkas] = await Promise.all([page.waitForEvent("download"), page.getByTestId(id).click()]);
      return { nama: berkas.suggestedFilename(), isi: readFileSync((await berkas.path())!) };
    };

    // A pick that has not been saved yet is already in the export: it is on the screen.
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, async (route) => {
      if (route.request().method() === "PUT") await new Promise((r) => setTimeout(r, 4000));
      await route.continue();
    });
    await pilihan.selectOption(opsi[0]);
    // The file is built in the browser, so the server only knows about it because the page reports
    // the export after the download starts.
    const dilaporkan = page.waitForRequest(
      (r) => r.method() === "POST" && r.url().endsWith("/ekspor"),
    );
    const csv = await unduh("pengisian-ekspor-csv");
    const laporan = await dilaporkan;
    expect(laporan.postDataJSON()).toMatchObject({ format: "csv", search: null });
    expect(csv.nama).toMatch(/^Ukuran-pakaian-dinas-.+_\d{4}-\d{2}-\d{2}\.csv$/);
    const teks = csv.isi.toString("utf8");
    expect(teks.charCodeAt(0), "UTF-8 BOM so Excel reads the names right").toBe(0xfeff);
    const baris = teks.slice(1).split("\r\n").filter(Boolean).map((l) => l.split(";"));
    expect(baris[0].slice(0, 4), "the columns of the screen, name and NIP split apart").toEqual([
      "Nama",
      "NIP",
      "Jabatan",
      "Pangkat",
    ]);
    const miliknya = baris.find((b) => b[1] === NIP_OPERATOR_A);
    expect(miliknya, "the employee is in the export").toBeTruthy();
    expect(miliknya!.slice(4), "the unsaved pick is exported").toContain(opsi[0]);

    // Excel: a real .xlsx (a zip) came down. A panic inside the page would have given nothing at all.
    const excel = await unduh("pengisian-ekspor-excel");
    expect(excel.nama).toMatch(/\.xlsx$/);
    expect(excel.isi.subarray(0, 2).toString("latin1"), "an xlsx is a zip").toBe("PK");
    expect(excel.isi.length).toBeGreaterThan(1500);

    // The search narrows the export the way it narrows the screen.
    await page.getByTestId("pengisian-cari").fill("jakpus");
    const sempit = (await unduh("pengisian-ekspor-csv")).isi.toString("utf8").slice(1).split("\r\n").filter(Boolean);
    expect(sempit.length, "header + the one match").toBe(2);
    expect(sempit[1]).toContain(NIP_OPERATOR_A);

    // PDF = the print dialog on a print copy of the same table; window.print is replaced (headless has no dialog).
    await page.evaluate(() => {
      const asli = window.fetch.bind(window);
      (window as unknown as { __eksporDiminta: boolean }).__eksporDiminta = false;
      window.fetch = ((input: RequestInfo | URL, init?: RequestInit) => {
        const url = input instanceof Request ? input.url : String(input);
        if (url.endsWith("/ekspor")) {
          (window as unknown as { __eksporDiminta: boolean }).__eksporDiminta = true;
        }
        return asli(input, init);
      }) as typeof window.fetch;
      (window as unknown as { __cetak: unknown[] }).__cetak = [];
      window.print = () => {
        const a = document.getElementById("area-cetak");
        (window as unknown as { __cetak: unknown[] }).__cetak.push({
          baris: a ? a.querySelectorAll("tbody tr").length : -1,
          kepala: a ? Array.from(a.querySelectorAll("th")).map((t) => t.textContent) : [],
          eksporDiminta: (window as unknown as { __eksporDiminta: boolean }).__eksporDiminta,
        });
      };
    });
    const dicetak = page.waitForRequest((r) => {
      if (r.method() !== "POST" || !r.url().endsWith("/ekspor")) return false;
      try {
        return (r.postDataJSON() as { format?: string }).format === "print";
      } catch {
        return false;
      }
    });
    await page.getByTestId("pengisian-ekspor-pdf").click();
    const laporanCetak = await dicetak;
    expect(laporanCetak.postDataJSON()).toMatchObject({ format: "print", search: "jakpus" });
    const cetak = (
      await page.evaluate(
        () =>
          (
            window as unknown as {
              __cetak: Array<{ baris: number; kepala: string[]; eksporDiminta: boolean }>;
            }
          ).__cetak,
      )
    )[0];
    expect(cetak.baris, "the print copy has the one searched row").toBe(1);
    expect(cetak.kepala.slice(0, 4)).toEqual(["Nama", "NIP", "Jabatan", "Pangkat"]);
    expect(
      cetak.eksporDiminta,
      "the print-request report is in flight before the blocking dialog opens",
    ).toBe(true);
    await page.emulateMedia({ media: "print" });
    await expect(page.locator("#area-cetak"), "on paper only the print copy shows").toBeVisible();
    await expect(page.getByTestId("pengisian-tabel"), "and the screen table does not").toBeHidden();
    await page.emulateMedia({ media: "screen" });
    await expect(page.locator("#area-cetak"), "on screen the print copy stays out of sight").toBeHidden();

    // Nothing to export: the buttons say so by being off.
    await page.getByTestId("pengisian-cari").fill("zzzz");
    for (const id of ["excel", "csv", "pdf"]) {
      await expect(page.getByTestId(`pengisian-ekspor-${id}`)).toBeDisabled();
    }
    expect(galatHalaman, "no error thrown inside the page").toEqual([]);
  });

  test("a search that finds only an excluded employee exports that employee, marked as excluded", async ({
    page,
    request,
  }) => {
    const { baris } = await buka(page, request);
    await baris.getByTestId("keluarkan-pegawai").click();
    await baris.getByTestId("keluarkan-yakin").click();
    await expect(barisPegawai(page, NIP_OPERATOR_A)).toHaveCount(0, { timeout: 15000 });

    await page.getByTestId("pengisian-cari").fill("jakpus");
    await expect(page.getByTestId("pengisian-cari-hasil")).toHaveText("1 cocok");
    for (const id of ["excel", "csv", "pdf"]) {
      await expect(
        page.getByTestId(`pengisian-ekspor-${id}`),
        "the screen counts one match, so there is one row to export",
      ).toBeEnabled();
    }
    const [berkas] = await Promise.all([
      page.waitForEvent("download"),
      page.getByTestId("pengisian-ekspor-csv").click(),
    ]);
    const lembar = readFileSync((await berkas.path())!)
      .toString("utf8")
      .slice(1)
      .split("\r\n")
      .filter(Boolean)
      .map((l) => l.split(";"));
    expect(lembar.length, "header + the excluded employee").toBe(2);
    expect(lembar[0][lembar[0].length - 1]).toBe("Status");
    expect(lembar[1][1]).toBe(NIP_OPERATOR_A);
    expect(lembar[1][lembar[1].length - 1]).toBe("Dikeluarkan");

    // The word in the Status column finds the same row: type what the file says.
    await page.getByTestId("pengisian-cari").fill("dikeluarkan");
    await expect(page.getByTestId("pengisian-cari-hasil")).toHaveText("1 cocok");
    await expect(page.getByTestId("pengisian-ekspor-csv")).toBeEnabled();
    await expect(page.getByTestId("pengisian-dikeluarkan").getByTestId("masukkan-kembali")).toBeVisible();

    // Put them back: the roster is shared with the tests that follow.
    await page.getByTestId("pengisian-dikeluarkan").getByTestId("masukkan-kembali").click();
    await expect(barisPegawai(page, NIP_OPERATOR_A)).toHaveCount(1, { timeout: 15000 });
  });

  test("with no table print copy, printing leaves the page alone: QR labels and backup codes print the page itself", async ({
    page,
    request,
  }) => {
    await buka(page, request);
    await page.emulateMedia({ media: "print" });
    await expect(page.locator("#area-cetak")).toHaveCount(0);
    await expect(
      page.getByTestId("pengisian-tabel"),
      "the print rules that hide the page apply only while a print copy exists",
    ).toBeVisible();
  });

  // ── Penyimpanan lama yang masih terbang, dan ketikan yang belum di-commit ───────
  test("reopening the roster waits for an old save still in flight, so it cannot overwrite what is done next", async ({
    page,
    request,
  }) => {
    test.setTimeout(90_000);
    const { pilihan, opsi, tersimpan } = await buka(page, request);
    expect(opsi.length, "three sizes to tell the saves apart").toBeGreaterThan(2);
    // The server applies the FIRST save at once; only its answer reaches the page 12 s late. The saves
    // that follow are not held. 12 s is past the ten the loader used to wait before giving up.
    let tahan = true;
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, async (route) => {
      if (route.request().method() !== "PUT") return route.continue();
      const asli = await route.fetch();
      if (tahan) {
        tahan = false;
        await new Promise((r) => setTimeout(r, 12_000));
      }
      await route.fulfill({ response: asli });
    });

    await pilihan.selectOption(opsi[0]);
    await pilihan.selectOption(opsi[1]);
    await page.getByRole("link", { name: "Kembali ke daftar satker" }).click();
    await page.goBack();

    await expect(page.getByTestId("pengisian-menunggu")).toBeVisible({ timeout: 10_000 });
    await expect(
      page.getByTestId("pengisian-tabel"),
      "no table is offered while the old queue can still write",
    ).toHaveCount(0);
    await page.waitForTimeout(11_000);
    await expect(
      page.getByTestId("pengisian-tabel"),
      "still waiting past the old ten-second limit",
    ).toHaveCount(0);

    const ulang = barisPegawai(page, NIP_OPERATOR_A).getByTestId("ukuran-pilihan").first();
    await expect(ulang, "opens once both saves have landed, showing the newest").toHaveValue(opsi[1], {
      timeout: 40_000,
    });
    // What is done in the reopened table is not undone by the old queue.
    await ulang.selectOption(opsi[2]);
    await expect(barisPegawai(page, NIP_OPERATOR_A).getByTestId("status-baris")).toHaveText("Tersimpan");
    await page.waitForTimeout(1500);
    expect((await tersimpan()).ukuran.map((u) => u.ukuran)).toEqual([opsi[2]]);
  });

  test("closing the tab over text that has not been committed asks first, without saving per keystroke", async ({
    page,
    request,
  }) => {
    const operator = await tokenFor(request, "operator_a");
    const pusat = await tokenFor(request, "validator_pusat");
    const kolomProfil = await fetchRows<{ spesifikasi_id: string; jenis_pakaian_nama: string; spesifikasi_nama: string }>(
      request,
      `${PD_API}/ukuran-profil`,
      operator,
      "profile columns",
    );
    const kaos = kolomProfil.find((k) => k.jenis_pakaian_nama === "PDL" && k.spesifikasi_nama === "Kaos");
    const namaDada = kolomProfil.find((k) => k.jenis_pakaian_nama === "PDL" && k.spesifikasi_nama === "Nama Dada");
    expect(kaos && namaDada, "V019 seeds PDL / Kaos and PDL / Nama Dada").toBeTruthy();
    const jenis = await fetchRows<{ id: string; nama: string }>(request, `${PD_API}/jenis?page=1&per_page=100`, pusat, "jenis list");
    const pdl = jenis.find((j) => j.nama.trim().toUpperCase() === "PDL");
    const dibuat = await request.post(`${PD_API}/pengajuan`, {
      headers: { Authorization: `Bearer ${pusat}` },
      data: {
        nama: `E2E draf teks ${Date.now()}`,
        tahun: 2026,
        tgl_mulai: hari(-60),
        tgl_selesai: hari(300),
        is_reguler: true,
        pilihan_satker: "sebagian",
        jenis_pakaian_dinas_id: pdl!.id,
        spesifikasi_ids: [kaos!.spesifikasi_id, namaDada!.spesifikasi_id],
        satker_ids: [SATKER_REVISI],
      },
    });
    expect(dibuat.status(), await dibuat.text()).toBe(201);
    const pengajuanId = (await dibuat.json()).data.id as string;

    const simpan: string[] = [];
    page.on("request", (r) => {
      if (r.method() === "PUT" && r.url().includes("/pegawai/")) simpan.push(r.url());
    });
    const dialog: string[] = [];
    page.on("dialog", (d) => {
      dialog.push(d.type());
      void d.dismiss();
    });
    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/isi`, {
      waitUntil: "domcontentloaded",
    });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    const teks = barisPegawai(page, NIP_OPERATOR_A).getByTestId("ukuran-teks");

    // Closing for real only happens when nothing stops it, so it can only be the LAST step. Before that,
    // a synthetic `beforeunload` says whether the page asked to be stopped.
    const diminta = () =>
      page.evaluate(() => {
        const e = new Event("beforeunload", { cancelable: true });
        window.dispatchEvent(e);
        return e.defaultPrevented;
      });
    expect(await diminta(), "nothing typed: no prompt").toBe(false);

    // Typed, never committed: the box is still focused, so no `change` has fired and no save has started.
    await teks.click();
    await page.keyboard.type("RINA");
    expect(simpan, "typing does not save per keystroke").toEqual([]);
    expect(await diminta(), "uncommitted text: the page asks to be stopped").toBe(true);
    await page.close({ runBeforeUnload: true });
    await expect.poll(() => dialog, { timeout: 5000 }).toContain("beforeunload");

    // Typing it back to what it was leaves nothing to lose.
    for (let i = 0; i < 4; i++) await page.keyboard.press("Backspace");
    expect(await diminta(), "back to the stored text: no prompt").toBe(false);
    await page.keyboard.type("RINA");
    expect(await diminta(), "typed again: prompt again").toBe(true);

    // Committed (focus leaves the cell) and saved: nothing to lose either.
    await page.keyboard.press("Tab");
    await expect(barisPegawai(page, NIP_OPERATOR_A).getByTestId("status-baris")).toHaveText("Tersimpan", {
      timeout: 15000,
    });
    expect(await diminta(), "saved: no prompt").toBe(false);
    dialog.length = 0;
    await page.close({ runBeforeUnload: true });
    await new Promise((r) => setTimeout(r, 700));
    expect(dialog, "closing for real after the save: no dialog").toEqual([]);
    expect(simpan.length, "one save, from the commit").toBe(1);
  });

  test("a save that outlives its deadline after the page was left hands the queued edit back as a retryable draft", async ({
    page,
    request,
  }) => {
    test.setTimeout(120_000);
    const { pilihan, opsi, tersimpan } = await buka(page, request);
    expect(opsi.length).toBeGreaterThan(1);
    // The server commits the FIRST save at once (like the handler, which commits and only then reads the
    // roster for its answer); the answer reaches the page after the 30 s deadline.
    let tahan = true;
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, async (route) => {
      if (route.request().method() !== "PUT") return route.continue();
      const asli = await route.fetch();
      if (tahan) {
        tahan = false;
        await new Promise((r) => setTimeout(r, 33_000));
      }
      await route.fulfill({ response: asli }).catch(() => {});
    });

    await pilihan.selectOption(opsi[0]);
    await pilihan.selectOption(opsi[1]);
    await page.getByRole("link", { name: "Kembali ke daftar satker" }).click();
    await page.waitForTimeout(32_000);
    expect(
      (await tersimpan()).ukuran.map((u) => u.ukuran),
      "the first save committed; the queued edit was never sent",
    ).toEqual([opsi[0]]);

    await page.goBack();
    const kembali = barisPegawai(page, NIP_OPERATOR_A);
    await expect(kembali.getByTestId("ukuran-pilihan").first(), "the lost edit is handed back").toHaveValue(opsi[1], {
      timeout: 40_000,
    });
    await expect(kembali.locator("[data-status=gagal]")).toContainText("belum tersimpan");
    await expect(
      kembali.locator("[data-status=bentrok]"),
      "this tab's own committed write is not a change made elsewhere",
    ).toHaveCount(0);
    await expect(page.getByTestId("ajukan-pengisian"), "nothing is submitted over an unsaved draft").toBeDisabled();

    await kembali.getByTestId("coba-lagi").click();
    await expect(kembali.getByTestId("status-baris")).toHaveText("Tersimpan", { timeout: 20_000 });
    expect((await tersimpan()).ukuran.map((u) => u.ukuran)).toEqual([opsi[1]]);
  });

  test("a queued revert after a save that outlives its deadline is handed back, not hidden behind the committed value", async ({
    page,
    request,
  }) => {
    test.setTimeout(120_000);
    const { pilihan, opsi, tersimpan } = await buka(page, request);
    expect(opsi.length).toBeGreaterThan(0);
    // Same shape as above: the server commits the first save at once, the answer arrives after the deadline.
    let tahan = true;
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, async (route) => {
      if (route.request().method() !== "PUT") return route.continue();
      const asli = await route.fetch();
      if (tahan) {
        tahan = false;
        await new Promise((r) => setTimeout(r, 33_000));
      }
      await route.fulfill({ response: asli }).catch(() => {});
    });

    // Pick a size, then clear the cell again before the first save has answered.
    await pilihan.selectOption(opsi[0]);
    await pilihan.selectOption("");
    await page.getByRole("link", { name: "Kembali ke daftar satker" }).click();
    await page.waitForTimeout(32_000);
    expect(
      (await tersimpan()).ukuran.map((u) => u.ukuran),
      "the first save committed; the queued clear was never sent",
    ).toEqual([opsi[0]]);

    await page.goBack();
    const kembali = barisPegawai(page, NIP_OPERATOR_A);
    await expect(
      kembali.locator("[data-status=gagal]"),
      "the clear is offered again as a retryable draft",
    ).toBeVisible({ timeout: 40_000 });
    await expect(kembali.getByTestId("ukuran-pilihan").first(), "the cell shows what the operator last chose").toHaveValue("");
    await expect(kembali.locator("[data-status=bentrok]")).toHaveCount(0);
    await expect(page.getByTestId("ajukan-pengisian"), "nothing is submitted over an unsaved draft").toBeDisabled();

    await kembali.getByTestId("coba-lagi").click();
    await expect(kembali.getByTestId("status-baris")).toHaveText("Tersimpan", { timeout: 20_000 });
    expect((await tersimpan()).ukuran, "the retry cleared the committed size").toEqual([]);
  });

  test("a size another tab saved is a clash, not this tab's own write, when every save of this tab was rejected", async ({
    page,
    request,
  }) => {
    test.setTimeout(120_000);
    const { pengajuanId, pilihan, opsi, tersimpan } = await buka(page, request);
    expect(opsi.length).toBeGreaterThan(1);
    const operator = await tokenFor(request, "operator_a");
    const pusat = await tokenFor(request, "validator_pusat");
    const baris = barisPegawai(page, NIP_OPERATOR_A);

    // The server rejects both saves BEFORE committing (4xx): nothing was written.
    let tolak = true;
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, (route) =>
      route.request().method() === "PUT" && tolak
        ? route.fulfill({
            status: 400,
            contentType: "application/json",
            body: JSON.stringify({ success: false, error_code: "BAD_REQUEST", message: "Ukuran tidak ada dalam daftar" }),
          })
        : route.continue(),
    );
    await pilihan.selectOption(opsi[0]);
    await expect(baris.locator("[data-status=gagal]")).toBeVisible({ timeout: 15000 });
    await pilihan.selectOption(opsi[1]);
    await page.waitForTimeout(1000);
    tolak = false;
    await page.getByRole("link", { name: "Kembali ke daftar satker" }).click();

    // Another tab saves a size that happens to equal this tab's FIRST rejected attempt.
    const roster = (
      await (
        await request.get(`${PD_API}/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/pegawai`, {
          headers: { Authorization: `Bearer ${pusat}` },
        })
      ).json()
    ).data as { pakaian: Array<{ id: string }> };
    const dariTabLain = await request.put(
      `${PD_API}/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/pegawai/${NIP_OPERATOR_A}`,
      {
        headers: { Authorization: `Bearer ${operator}` },
        data: { with_hijab: false, ukuran: [{ pakaian_id: roster.pakaian[0].id, ukuran: opsi[0] }] },
      },
    );
    expect(dariTabLain.ok(), await dariTabLain.text()).toBeTruthy();

    const put: string[] = [];
    page.on("request", (r) => {
      if (r.method() === "PUT" && r.url().includes("/pegawai/")) put.push(r.url());
    });
    await page.goBack();
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    const kembali = barisPegawai(page, NIP_OPERATOR_A);
    await expect(kembali.getByTestId("ukuran-pilihan").first(), "the other tab's value is kept").toHaveValue(opsi[0]);
    await expect(kembali.locator("[data-status=bentrok]"), "and reported as a clash").toContainText("dari tempat lain");
    await expect(kembali.locator("[data-status=gagal]")).toHaveCount(0);
    await expect(kembali.getByTestId("coba-lagi"), "nothing offered that could overwrite it").toHaveCount(0);
    await page.waitForTimeout(1500);
    expect(put, "nothing was sent").toEqual([]);
    expect((await tersimpan()).ukuran.map((u) => u.ukuran)).toEqual([opsi[0]]);
  });

  test("a revert whose save timed out while the page was still open is not hidden behind the committed value after leaving and coming back", async ({
    page,
    request,
  }) => {
    test.setTimeout(150_000);
    const { pilihan, opsi, tersimpan } = await buka(page, request);
    expect(opsi.length).toBeGreaterThan(0);
    // The server commits the first save at once; its answer reaches the page after the 30 s deadline.
    let tahan = true;
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, async (route) => {
      if (route.request().method() !== "PUT") return route.continue();
      const asli = await route.fetch();
      if (tahan) {
        tahan = false;
        await new Promise((r) => setTimeout(r, 33_000));
      }
      await route.fulfill({ response: asli }).catch(() => {});
    });

    // Pick a size, clear it again, and STAY on the page until the row reports the timeout: the page is
    // rebuilt once more while it is being left, from data read BEFORE that save, and that rebuild must not
    // use up the parked edit or conclude that nothing is left (the stale data equals the final blank cell).
    await pilihan.selectOption(opsi[0]);
    await pilihan.selectOption("");
    await expect(barisPegawai(page, NIP_OPERATOR_A).locator("[data-status=gagal]")).toBeVisible({ timeout: 45_000 });
    expect((await tersimpan()).ukuran.map((u) => u.ukuran), "the first save committed; the queued clear was never sent").toEqual([
      opsi[0],
    ]);

    await page.getByRole("link", { name: "Kembali ke daftar satker" }).click();
    await page.goBack();
    const kembali = barisPegawai(page, NIP_OPERATOR_A);
    await expect(kembali.locator("[data-status=gagal]"), "the clear is offered again as a retryable draft").toBeVisible({
      timeout: 40_000,
    });
    await expect(kembali.getByTestId("ukuran-pilihan").first(), "the cell shows what the operator last chose").toHaveValue("");
    await expect(kembali.locator("[data-status=bentrok]")).toHaveCount(0);

    await kembali.getByTestId("coba-lagi").click();
    await expect(kembali.getByTestId("status-baris")).toHaveText("Tersimpan", { timeout: 20_000 });
    expect((await tersimpan()).ukuran, "the retry cleared the committed size").toEqual([]);
  });

  test("a row that already failed is not lost when the page is left: it comes back as a retryable draft", async ({
    page,
    request,
  }) => {
    const { pilihan, opsi, tersimpan } = await buka(page, request);
    let gagal = true;
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, (route) =>
      route.request().method() === "PUT" && gagal ? route.abort("failed") : route.continue(),
    );
    await pilihan.selectOption(opsi[0]);
    await expect(barisPegawai(page, NIP_OPERATOR_A).locator("[data-status=gagal]")).toBeVisible({ timeout: 15000 });
    gagal = false;

    const keluarMasuk = async () => {
      await page.getByRole("link", { name: "Kembali ke daftar satker" }).click();
      await page.goBack();
      await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    };
    await keluarMasuk();
    const kembali = barisPegawai(page, NIP_OPERATOR_A);
    await expect(kembali.getByTestId("ukuran-pilihan").first(), "the unsaved choice is handed back").toHaveValue(opsi[0]);
    await expect(kembali.locator("[data-status=gagal]")).toBeVisible();
    await expect(page.getByTestId("ajukan-pengisian")).toBeDisabled();

    // Left again without finishing it: still not lost.
    await keluarMasuk();
    await expect(kembali.getByTestId("ukuran-pilihan").first()).toHaveValue(opsi[0]);
    await expect(kembali.locator("[data-status=gagal]")).toBeVisible();

    await kembali.getByTestId("coba-lagi").click();
    await expect(kembali.getByTestId("status-baris")).toHaveText("Tersimpan", { timeout: 15000 });
    expect((await tersimpan()).ukuran.map((u) => u.ukuran)).toEqual([opsi[0]]);
    await keluarMasuk();
    await expect(kembali.locator("[data-status=gagal]"), "saved: nothing left to hand back").toHaveCount(0);
  });

  /** Kampanye PDL dengan dua kolom: Kaos (pilihan) dan Nama Dada (teks), untuk satker revisi. */
  async function kampanyeKaosDanNamaDada(request: APIRequestContext) {
    const operator = await tokenFor(request, "operator_a");
    const pusat = await tokenFor(request, "validator_pusat");
    const kolomProfil = await fetchRows<{ spesifikasi_id: string; jenis_pakaian_nama: string; spesifikasi_nama: string }>(
      request,
      `${PD_API}/ukuran-profil`,
      operator,
      "profile columns",
    );
    const kaos = kolomProfil.find((k) => k.jenis_pakaian_nama === "PDL" && k.spesifikasi_nama === "Kaos");
    const namaDada = kolomProfil.find((k) => k.jenis_pakaian_nama === "PDL" && k.spesifikasi_nama === "Nama Dada");
    expect(kaos && namaDada, "V019 seeds PDL / Kaos and PDL / Nama Dada").toBeTruthy();
    const jenis = await fetchRows<{ id: string; nama: string }>(request, `${PD_API}/jenis?page=1&per_page=100`, pusat, "jenis list");
    const pdl = jenis.find((j) => j.nama.trim().toUpperCase() === "PDL");
    const dibuat = await request.post(`${PD_API}/pengajuan`, {
      headers: { Authorization: `Bearer ${pusat}` },
      data: {
        nama: `E2E draf tab lain ${Date.now()}`,
        tahun: 2026,
        tgl_mulai: hari(-60),
        tgl_selesai: hari(300),
        is_reguler: true,
        pilihan_satker: "sebagian",
        jenis_pakaian_dinas_id: pdl!.id,
        spesifikasi_ids: [kaos!.spesifikasi_id, namaDada!.spesifikasi_id],
        satker_ids: [SATKER_REVISI],
      },
    });
    expect(dibuat.status(), await dibuat.text()).toBe(201);
    const pengajuanId = (await dibuat.json()).data.id as string;
    const bacaRoster = async () =>
      (
        await (
          await request.get(`${PD_API}/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/pegawai`, {
            headers: { Authorization: `Bearer ${pusat}` },
          })
        ).json()
      ).data as {
        pakaian: Array<{ id: string; spesifikasi_nama: string }>;
        pegawai: Array<{ nip: string; ukuran: Array<{ pakaian_id: string; ukuran: string }> }>;
      };
    /** "Tab lain": menyimpan satu kolom langsung lewat API, tanpa melewati halaman ini. */
    const simpanDiTabLain = async (namaKolom: string, ukuran: string) => {
      const kolom = (await bacaRoster()).pakaian.find((p) => p.spesifikasi_nama === namaKolom);
      expect(kolom, `column ${namaKolom} is on the campaign`).toBeTruthy();
      const res = await request.put(
        `${PD_API}/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/pegawai/${NIP_OPERATOR_A}`,
        {
          headers: { Authorization: `Bearer ${operator}` },
          data: { with_hijab: false, ukuran: [{ pakaian_id: kolom!.id, ukuran }] },
        },
      );
      expect(res.ok(), await res.text()).toBeTruthy();
    };
    const tersimpanSekarang = async () =>
      (await bacaRoster()).pegawai.find((p) => p.nip === NIP_OPERATOR_A)!.ukuran.map((u) => u.ukuran).sort();
    return { pengajuanId, simpanDiTabLain, tersimpanSekarang };
  }

  test("a draft handed back is applied on top of what another tab saved, so the retry keeps both", async ({
    page,
    request,
  }) => {
    test.setTimeout(120_000);
    const { pengajuanId, simpanDiTabLain, tersimpanSekarang } = await kampanyeKaosDanNamaDada(request);
    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/isi`, {
      waitUntil: "domcontentloaded",
    });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    const baris = barisPegawai(page, NIP_OPERATOR_A);
    const kaos = baris.getByTestId("ukuran-pilihan").first();
    const opsi = await kaos.locator("option").evaluateAll((os) =>
      (os as HTMLOptionElement[]).map((o) => o.value).filter((v) => v !== ""),
    );
    expect(opsi.length).toBeGreaterThan(1);

    let gagal = true;
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, (route) =>
      route.request().method() === "PUT" && gagal ? route.abort("failed") : route.continue(),
    );
    await kaos.selectOption(opsi[0]);
    await expect(baris.locator("[data-status=gagal]")).toBeVisible({ timeout: 15000 });
    gagal = false;
    await page.getByRole("link", { name: "Kembali ke daftar satker" }).click();

    // Another tab saves a DIFFERENT column while this tab is on the satker list.
    await simpanDiTabLain("Nama Dada", "RINA");

    await page.goBack();
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    const kembali = barisPegawai(page, NIP_OPERATOR_A);
    await expect(kembali.getByTestId("ukuran-pilihan").first(), "the unsaved choice is handed back").toHaveValue(opsi[0]);
    await expect(kembali.getByTestId("ukuran-teks"), "what the other tab saved is not blanked out").toHaveValue("RINA");
    await expect(kembali.locator("[data-status=gagal]")).toBeVisible();

    await kembali.getByTestId("coba-lagi").click();
    await expect(kembali.getByTestId("status-baris")).toHaveText("Tersimpan", { timeout: 15000 });
    expect(await tersimpanSekarang(), "the retry saved the draft AND kept the other tab's column").toEqual(
      [opsi[0], "RINA"].sort(),
    );
  });

  test("a column changed in both tabs keeps the saved value and says so, instead of choosing silently", async ({
    page,
    request,
  }) => {
    test.setTimeout(120_000);
    const { pengajuanId, simpanDiTabLain, tersimpanSekarang } = await kampanyeKaosDanNamaDada(request);
    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/isi`, {
      waitUntil: "domcontentloaded",
    });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    const baris = barisPegawai(page, NIP_OPERATOR_A);
    const kaos = baris.getByTestId("ukuran-pilihan").first();
    const opsi = await kaos.locator("option").evaluateAll((os) =>
      (os as HTMLOptionElement[]).map((o) => o.value).filter((v) => v !== ""),
    );
    expect(opsi.length).toBeGreaterThan(1);

    let gagal = true;
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, (route) =>
      route.request().method() === "PUT" && gagal ? route.abort("failed") : route.continue(),
    );
    await kaos.selectOption(opsi[0]);
    await expect(baris.locator("[data-status=gagal]")).toBeVisible({ timeout: 15000 });
    gagal = false;
    await page.getByRole("link", { name: "Kembali ke daftar satker" }).click();
    await simpanDiTabLain("Kaos", opsi[1]);

    const put: string[] = [];
    page.on("request", (r) => {
      if (r.method() === "PUT" && r.url().includes("/pegawai/")) put.push(r.url());
    });
    await page.goBack();
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    const kembali = barisPegawai(page, NIP_OPERATOR_A);
    await expect(kembali.getByTestId("ukuran-pilihan").first(), "the saved value wins").toHaveValue(opsi[1]);
    await expect(kembali.locator("[data-status=bentrok]"), "and the operator is told").toContainText("dari tempat lain");
    await expect(kembali.locator("[data-status=gagal]"), "nothing is left to retry").toHaveCount(0);
    await page.waitForTimeout(1500);
    expect(put, "nothing was sent over the other tab's value").toEqual([]);
    expect(await tersimpanSekarang()).toEqual([opsi[1]]);
  });

  test("the tab-close guard outlives the roster page: parked drafts and still-running saves are protected on the satker list", async ({
    page,
    request,
  }) => {
    test.setTimeout(150_000);
    const { pilihan, opsi } = await buka(page, request);
    const dialog: string[] = [];
    page.on("dialog", (d) => {
      dialog.push(d.type());
      void d.dismiss();
    });
    // Closing for real only happens when nothing stops it, so it can only be the LAST step; before that a
    // synthetic `beforeunload` says whether the page asked to be stopped.
    const diminta = () =>
      page.evaluate(() => {
        const e = new Event("beforeunload", { cancelable: true });
        window.dispatchEvent(e);
        return e.defaultPrevented;
      });
    const keDaftar = () => page.getByRole("link", { name: "Kembali ke daftar satker" }).click();
    const kembaliKeRoster = async () => {
      await page.goBack();
      await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 30000 });
    };
    let gagal = false;
    let tahanMs = 0;
    await page.route(`**/pegawai/${NIP_OPERATOR_A}`, async (route) => {
      if (route.request().method() !== "PUT") return route.continue();
      if (gagal) return route.abort("failed");
      if (tahanMs) await new Promise((r) => setTimeout(r, tahanMs));
      return route.continue();
    });
    expect(await diminta(), "nothing parked or running: no prompt").toBe(false);

    // (1) A failed row, then the roster page is left: the draft is parked, and the satker list must guard it.
    gagal = true;
    await pilihan.selectOption(opsi[0]);
    await expect(barisPegawai(page, NIP_OPERATOR_A).locator("[data-status=gagal]")).toBeVisible({ timeout: 15000 });
    await keDaftar();
    expect(await diminta(), "a parked draft asks to be protected on the satker list").toBe(true);
    gagal = false;
    await kembaliKeRoster();
    const baris = barisPegawai(page, NIP_OPERATOR_A);
    await baris.getByTestId("coba-lagi").click();
    await expect(baris.getByTestId("status-baris")).toHaveText("Tersimpan", { timeout: 15000 });
    await keDaftar();
    expect(await diminta(), "the draft was saved: nothing left to protect").toBe(false);

    // (2) A save still running for the roster that was just left.
    await kembaliKeRoster();
    tahanMs = 6000;
    await barisPegawai(page, NIP_OPERATOR_A).getByTestId("ukuran-pilihan").first().selectOption(opsi[1]);
    await keDaftar();
    expect(await diminta(), "a save still running asks to be protected too").toBe(true);
    await expect.poll(diminta, { timeout: 30000 }).toBe(false);
    tahanMs = 0;

    // (3) Closing for real from the satker list over a parked draft raises the browser's own prompt.
    await kembaliKeRoster();
    gagal = true;
    await barisPegawai(page, NIP_OPERATOR_A).getByTestId("ukuran-pilihan").first().selectOption(opsi[0]);
    await expect(barisPegawai(page, NIP_OPERATOR_A).locator("[data-status=gagal]")).toBeVisible({ timeout: 15000 });
    await keDaftar();
    await page.close({ runBeforeUnload: true });
    await expect.poll(() => dialog, { timeout: 5000 }).toContain("beforeunload");
  });

  test("a read-only roster counts only the employees it can show", async ({ browser, request }) => {
    const { pengajuanId } = await kampanyeBaru(request);
    const operator = await tokenFor(request, "operator_a");
    // The only employee is excluded: the read-only page does not list excluded people at all.
    const dikeluarkan = await request.delete(
      `${PD_API}/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/pegawai/${NIP_OPERATOR_A}`,
      { headers: { Authorization: `Bearer ${operator}` } },
    );
    expect(dikeluarkan.ok(), await dikeluarkan.text()).toBeTruthy();

    const ctx = await browser.newContext({ storageState: storageStatePath("validator_wilayah") });
    try {
      const pw = await ctx.newPage();
      await pw.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/isi`, {
        waitUntil: "domcontentloaded",
      });
      await expect(pw.getByTestId("pengisian-pemantau")).toBeVisible({ timeout: 20000 });
      await expect(pw.getByTestId("pengisian-dikeluarkan")).toHaveCount(0);
      await pw.getByTestId("pengisian-cari").fill("jakpus");
      await expect(pw.getByTestId("pengisian-cari-hasil"), "nothing it can show matches").toHaveText("0 cocok");
      await expect(pw.getByTestId("pengisian-cari-kosong"), "and it says so").toBeVisible();
    } finally {
      await ctx.close();
    }
  });
});

// ── Failures that used to be silent ─────────────────────────────────────────
// The two delete handlers and the export download ended their error arm in a
// console log. The server had answered with the reason (a campaign with work in
// it is not deleted; a jenis a campaign uses is not deleted) and the screen said
// nothing, so the operator pressed the button, confirmed, and watched nothing
// happen. An export that failed in the background did the same.
test.describe("Pakaian Dinas — a refused campaign delete says why", () => {
  test.use({ storageState: storageStatePath("validator_pusat") });

  test("a campaign with work in it is kept, and the screen gives the reason", async ({
    page,
    request,
  }) => {
    const { pengajuanId, rowId, pusat } = await kampanyeBaru(request);
    expect((await aksiPakaian(request, "operator_a", rowId, "submit")).aktivitas).toBe(1001);
    const detail = await request.get(`${PD_API}/pengajuan/${pengajuanId}`, {
      headers: { Authorization: `Bearer ${pusat}` },
    });
    const nama = (await detail.json()).data.nama as string;

    page.on("dialog", (d) => d.accept());
    // A short window, so the card's button is a scroll away from the banner above
    // the list — the case on any long list. The reason must be where the operator is
    // looking, not only somewhere on the page.
    await page.setViewportSize({ width: 1280, height: 300 });
    await page.goto(`${BASE}/pakaian-dinas/pengajuan`, { waitUntil: "domcontentloaded" });
    const card = page.getByTestId("kartu-kegiatan").filter({ has: page.locator("h3", { hasText: nama }) });
    await expect(card).toBeVisible({ timeout: 20000 });
    await card.first().locator("button").last().click();

    const banner = page.getByTestId("action-error");
    await expect(banner).toBeVisible({ timeout: 15000 });
    await expect(banner, "on screen, not above it").toBeInViewport({ ratio: 1 });
    await expect(banner).toContainText("tidak dapat dihapus");
    await expect(banner, "names the cause").toContainText("sudah mengajukan");

    // Nothing was thrown away: the card is still listed and the campaign still exists.
    await expect(card).toBeVisible();
    const kept = await request.get(`${PD_API}/pengajuan/${pengajuanId}`, {
      headers: { Authorization: `Bearer ${pusat}` },
    });
    expect(kept.status()).toBe(200);
  });
});

test.describe("Pakaian Dinas — a refused jenis delete says why", () => {
  test.use({ storageState: storageStatePath("admin") });

  test("a jenis that a campaign uses is kept, and the screen gives the reason", async ({
    page,
    request,
  }) => {
    // A campaign on PDH, so PDH is in use whatever ran before this test.
    await kampanyeBaru(request);

    page.on("dialog", (d) => d.accept());
    await page.setViewportSize({ width: 1280, height: 300 });
    await page.goto(`${BASE}/pakaian-dinas/jenis`, { waitUntil: "domcontentloaded" });
    const row = await barisJenis(page, "PDH");
    await expect(row, "the seeded PDH jenis, on whichever page it sits").toBeVisible({
      timeout: 20000,
    });
    await row.getByTitle("Hapus").click();

    const banner = page.getByTestId("action-error");
    await expect(banner).toBeVisible({ timeout: 15000 });
    await expect(banner, "on screen, not above it").toBeInViewport({ ratio: 1 });
    await expect(banner, "the reason, not the database's wording").toContainText(
      "masih dipakai oleh pengajuan",
    );
    await expect(banner).not.toContainText("db error");
    await expect(row, "and the row is still there").toBeVisible();
  });
});

test.describe("Pakaian Dinas — a failed export is reported", () => {
  test.use({ storageState: storageStatePath("admin") });

  test("the print button says so when the server cannot produce the file", async ({ page }) => {
    // Hold the file back with a server error; the page must not just go quiet.
    await page.route("**/pakaian-dinas/laporan/cetak**", (route) =>
      route.fulfill({
        status: 500,
        contentType: "application/json",
        body: JSON.stringify({ success: false, message: "boom" }),
      }),
    );
    await page.goto(`${BASE}/pakaian-dinas/laporan`, { waitUntil: "domcontentloaded" });
    const periode = page.getByTestId("laporan-pengajuan");
    await expect
      .poll(() => periode.locator("option").count(), { timeout: 20000 })
      .toBeGreaterThan(1);
    await periode.selectOption({ index: 1 });
    await expect(page.getByTestId("laporan-cetak-pdf")).toBeEnabled();
    await expect(page.getByTestId("action-error")).toHaveCount(0);

    await page.getByTestId("laporan-cetak-pdf").click();
    const banner = page.getByTestId("action-error");
    await expect(banner).toBeVisible({ timeout: 15000 });
    await expect(banner).toContainText("Berkas PDF gagal dibuat");
  });
});

// ── Dates are enforced, and each role sees only its own controls ────────────
// A campaign outside its dates takes no entry and no decision; the pusat
// validator extends it. Until now the dates only drove a badge, so an operator
// could fill and submit a campaign that said "Ditutup". And every role was
// offered every button (an operator saw Tambah Jenis and the trash can of every
// campaign), each answering 403.
test.describe("Pakaian Dinas — pusat extends a closed campaign", () => {
  test.use({ storageState: storageStatePath("validator_pusat") });

  test("the end date is changed from the card and the campaign opens again", async ({
    page,
    request,
  }) => {
    const { pengajuanId, pusat } = await kampanyeBaru(request, {
      mulai: hari(-60),
      selesai: hari(-1),
    });
    const auth = { Authorization: `Bearer ${pusat}` };
    const nama = (await (await request.get(`${PD_API}/pengajuan/${pengajuanId}`, { headers: auth })).json())
      .data.nama as string;

    await page.goto(`${BASE}/pakaian-dinas/pengajuan`, { waitUntil: "domcontentloaded" });
    const card = page.getByTestId("kartu-kegiatan").filter({ has: page.locator("h3", { hasText: nama }) });
    await expect(card).toBeVisible({ timeout: 20000 });
    await expect(card, "a campaign past its end date says so").toContainText("Ditutup");

    await card.getByTestId("ubah-kegiatan").click();
    await card.getByTestId("ubah-selesai").fill(dmy(hari(30)));
    await card.getByTestId("simpan-ubah").click();

    await expect(card).toContainText("Dibuka", { timeout: 15000 });
    await expect(card).toContainText(`tutup ${dmy(hari(30))}`);
    const body = (await (await request.get(`${PD_API}/pengajuan/${pengajuanId}`, { headers: auth })).json())
      .data;
    expect(body.tgl_selesai).toBe(hari(30));
    expect(body.is_open).toBe(true);
  });
});

test.describe("Pakaian Dinas — a closed campaign tells the operator why", () => {
  test.use({ storageState: storageStatePath("operator_a") });

  test("saving sizes after the end date shows the reason on the row and on the page", async ({
    page,
    request,
  }) => {
    const { pengajuanId } = await kampanyeBaru(request, { mulai: hari(-60), selesai: hari(-1) });
    await page.goto(
      `${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/isi`,
      { waitUntil: "domcontentloaded" },
    );
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    const baris = page.getByTestId("pengisian-baris").first();
    await baris.getByTestId("ukuran-pilihan").first().selectOption({ index: 1 });
    await expect(baris.locator("[data-status=gagal]")).toContainText(/sudah ditutup/i, { timeout: 15000 });
    await expect(page.getByTestId("pengisian-tertunda")).toBeVisible();
    await expect(page.getByTestId("ajukan-pengisian")).toBeDisabled();
  });
});

type Kontrol = { jenisTambah: number; kegiatanBuat: number; kegiatanUbah: number };

/**
 * The realm roles the session of `peran` really carries, read from the access
 * token its login stored. The screen offers a control for a ROLE, not for a
 * fixture name, and the "admin" session is not the same person everywhere: in CI
 * it is the base seed user, who holds every role (admin, validator_pusat, …),
 * while the staging fixture `…005` holds `admin` alone. Hard-coding what "admin"
 * sees made the spec right in one place and red in the other.
 */
function rolesOfSession(peran: string): string[] {
  const state = JSON.parse(readFileSync(storageStatePath(peran), "utf8")) as {
    origins: { localStorage: { name: string; value: string }[] }[];
  };
  for (const origin of state.origins) {
    const token = origin.localStorage.find((item) => item.name === "auth_token")?.value;
    if (!token) continue;
    const payload = JSON.parse(Buffer.from(token.split(".")[1], "base64url").toString("utf8")) as {
      realm_access?: { roles?: string[] };
    };
    return payload.realm_access?.roles ?? [];
  }
  throw new Error(`no stored access token for "${peran}" in ${storageStatePath(peran)}`);
}

/** Roles that hold exactly one of the two powers keep a fixed expectation; "admin" is derived from its token. */
function kontrolDari(peran: string): Kontrol {
  const roles = rolesOfSession(peran);
  const pusat = roles.includes("validator_pusat") ? 1 : 0;
  return { jenisTambah: roles.includes("admin") ? 1 : 0, kegiatanBuat: pusat, kegiatanUbah: pusat };
}

const KONTROL_PER_PERAN: [Role | "admin", () => Kontrol][] = [
  ["operator_a", () => ({ jenisTambah: 0, kegiatanBuat: 0, kegiatanUbah: 0 })],
  ["validator_wilayah", () => ({ jenisTambah: 0, kegiatanBuat: 0, kegiatanUbah: 0 })],
  ["validator_pusat", () => ({ jenisTambah: 0, kegiatanBuat: 1, kegiatanUbah: 1 })],
  ["admin", () => kontrolDari("admin")],
];
for (const [peran, kontrol] of KONTROL_PER_PERAN) {
  test.describe(`Pakaian Dinas — ${peran} sees only its own controls`, () => {
    test.use({ storageState: storageStatePath(peran) });

    test("the master and campaign pages offer what the role may do", async ({ page }) => {
      const harap = kontrol();
      await page.goto(`${BASE}/pakaian-dinas/jenis`, { waitUntil: "domcontentloaded" });
      await expect(page.getByRole("table")).toBeVisible({ timeout: 20000 });
      await expect(page.getByRole("button", { name: "Tambah jenis", exact: true })).toHaveCount(
        harap.jenisTambah,
      );
      const hapusJenis = page.getByTitle("Hapus");
      if (harap.jenisTambah) expect(await hapusJenis.count()).toBeGreaterThan(0);
      else await expect(hapusJenis).toHaveCount(0);

      await page.goto(`${BASE}/pakaian-dinas/pengajuan`, { waitUntil: "domcontentloaded" });
      await expect(page.getByTestId("kartu-kegiatan").locator("h3").first()).toBeVisible({ timeout: 20000 });
      await expect(page.getByRole("button", { name: "Buat pengajuan", exact: true })).toHaveCount(
        harap.kegiatanBuat,
      );
      const ubah = page.getByTestId("ubah-kegiatan");
      if (harap.kegiatanUbah) expect(await ubah.count()).toBeGreaterThan(0);
      else await expect(ubah).toHaveCount(0);
      const hapusKegiatan = page.getByLabel("Hapus kegiatan");
      if (harap.kegiatanUbah) expect(await hapusKegiatan.count()).toBeGreaterThan(0);
      else await expect(hapusKegiatan).toHaveCount(0);
    });
  });
}

test.describe("Pakaian Dinas — the satker's sizes are filled by its operator and read by the rest", () => {
  test("the link and the page say which one you are", async ({ browser, request }) => {
    const { pengajuanId } = await kampanyeBaru(request);
    const list = `${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker`;
    const isi = `${list}/${SATKER_REVISI}/isi`;

    const operator = await browser.newContext({ storageState: storageStatePath("operator_a") });
    const po = await operator.newPage();
    await po.goto(list, { waitUntil: "domcontentloaded" });
    await expect(po.getByRole("link", { name: "Isi ukuran pegawai" })).toBeVisible({ timeout: 20000 });
    await po.goto(isi, { waitUntil: "domcontentloaded" });
    await expect(po.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    await expect(po.getByTestId("pengisian-pemantau")).toHaveCount(0);
    await operator.close();

    const wilayah = await browser.newContext({ storageState: storageStatePath("validator_wilayah") });
    const pw = await wilayah.newPage();
    await pw.goto(list, { waitUntil: "domcontentloaded" });
    await expect(pw.getByRole("link", { name: "Lihat ukuran pegawai" })).toBeVisible({ timeout: 20000 });
    await expect(pw.getByRole("link", { name: "Isi ukuran pegawai" })).toHaveCount(0);
    await pw.goto(isi, { waitUntil: "domcontentloaded" });
    await expect(pw.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    await expect(pw.getByTestId("pengisian-pemantau")).toBeVisible();
    await expect(pw.getByTestId("ajukan-pengisian")).toHaveCount(0);
    // A reader gets the values as text: no control to look usable and then refuse.
    await expect(pw.getByTestId("pengisian-baris").first()).toBeVisible();
    await expect(pw.getByTestId("ukuran-pilihan")).toHaveCount(0);
    await expect(pw.getByTestId("ukuran-teks")).toHaveCount(0);
    await expect(pw.getByTestId("pakai-usulan")).toHaveCount(0);
    await expect(pw.getByTestId("keluarkan-pegawai")).toHaveCount(0);
    await wilayah.close();
  });
});

// ── RBAC: the validator-action endpoint is role-gated ───────────────────────
test.describe("Pakaian Dinas — role-gated validator action", () => {
  test("an operator cannot drive a validator action", async ({ request }) => {
    const op = await tokenFor(request, "operator_a");
    const resp = await request.post(`${PD_API}/validator-action`, {
      headers: { Authorization: `Bearer ${op}` },
      data: {
        pengajuan_satker_id: "d1000000-0000-4d00-8d00-0000000a0001",
        aksi: "approve",
        komentar: "e2e role-gate probe",
      },
    });
    expect(resp.status(), "operator blocked from validator-action").toBeGreaterThanOrEqual(400);
  });
});


// ── Referensi Ukuran: size groups and their lists are DATA (V019) ───────────
// Until V019 a size group could only be BAJU, CELANA or SEPATU and the lists lived in migrations, so a
// new garment (T-shirt, hat, PDL shoes, chest name) meant a migration and a release. These tests drive
// the admin screen end to end and assert the state the server holds, not only what the page says.
const GRUP_API = `${PD_API}/ukuran-grup`;

/** Remove what a test created, tolerating that the test may already have removed it. */
async function bersihkanGrup(request: APIRequestContext, kode: string): Promise<void> {
  const token = await tokenFor(request, "admin");
  const auth = { Authorization: `Bearer ${token}` };
  const ukuran = await request.get(`${PD_API}/ukuran?group=${kode}`, { headers: auth });
  if (ukuran.ok()) {
    for (const u of (await ukuran.json()).data as Array<{ ukuran: string }>) {
      await request.delete(`${PD_API}/ukuran/${kode}/${encodeURIComponent(u.ukuran)}`, { headers: auth });
    }
  }
  await request.delete(`${GRUP_API}/${kode}`, { headers: auth });
}

test.describe("Referensi Ukuran — admin manages groups and sizes", () => {
  test.use({ storageState: storageStatePath("admin") });

  test("the seeded groups are listed with their sizes, and XXL is now 2XL", async ({ page }) => {
    await page.goto(`${BASE}/pakaian-dinas/referensi-ukuran`, { waitUntil: "domcontentloaded" });
    for (const kode of ["BAJU", "CELANA", "SEPATU", "TOPI", "NAMA_DADA"]) {
      await expect(page.getByTestId(`grup-${kode}`), `group ${kode} is seeded`).toBeVisible({
        timeout: 20000,
      });
    }
    await page.getByTestId("grup-BAJU").click();
    const daftar = page.getByTestId("ukuran-daftar");
    await expect(daftar.locator('[data-ukuran="2XL"]')).toHaveCount(1);
    await expect(daftar.locator('[data-ukuran="8XL"]')).toHaveCount(1);
    await expect(daftar.locator('[data-ukuran="XXL"]'), "the old spelling is gone").toHaveCount(0);

    // A text group has no list of sizes: it says so instead of showing an empty one.
    await page.getByTestId("grup-NAMA_DADA").click();
    await expect(page.getByText("Isian teks")).toBeVisible();
    await expect(page.getByTestId("ukuran-daftar")).toHaveCount(0);
  });

  test("a new group, its sizes and their order, used by a specification, then removed", async ({
    page,
    request,
  }) => {
    const stamp = Date.now();
    const kode = `E2E_SEPATU_${stamp}`;
    const namaGrup = `E2E Sepatu ${stamp}`;
    const namaSpek = `E2E Sepatu Lapangan ${stamp}`;
    const token = await tokenFor(request, "admin");
    const auth = { Authorization: `Bearer ${token}` };
    try {
      await page.goto(`${BASE}/pakaian-dinas/referensi-ukuran`, { waitUntil: "domcontentloaded" });
      await page.getByTestId("tambah-grup").click();
      await page.locator("#grup-kode").fill(kode.toLowerCase());
      await page.locator("#grup-nama").fill(namaGrup);
      await page.locator("#grup-tipe").selectOption("PILIHAN");
      await page.getByTestId("simpan-grup").click();
      await expect(page.getByTestId("referensi-sukses")).toContainText(namaGrup, { timeout: 15000 });
      // The code was normalised to upper case and the new group is the selected one.
      await expect(page.getByTestId("grup-detail")).toHaveAttribute("data-grup", kode);

      for (const u of ["40", "41"]) {
        await page.getByTestId("ukuran-baru").fill(u);
        await page.getByTestId("tambah-ukuran").click();
        await expect(page.locator(`[data-testid="ukuran-baris"][data-ukuran="${u}"]`)).toHaveCount(1, {
          timeout: 15000,
        });
      }

      // Reorder: 41 before 40. Asserted on the server's order, which is what every fill-in screen reads.
      await page.getByTestId("turun-40").click();
      await expect(page.getByTestId("ukuran-baris").first()).toHaveAttribute("data-ukuran", "41", {
        timeout: 15000,
      });
      const tersimpan = await request.get(`${PD_API}/ukuran?group=${kode}`, { headers: auth });
      const urut = ((await tersimpan.json()).data as Array<{ ukuran: string; urutan: number }>)
        .sort((a, b) => a.urutan - b.urutan)
        .map((u) => u.ukuran);
      expect(urut).toEqual(["41", "40"]);

      // A specification can use the new group straight away: it is offered in the dropdown, by name.
      const jenis = await fetchRows<{ id: string; nama: string }>(
        request,
        `${PD_API}/jenis?page=1&per_page=100`,
        token,
        "jenis list",
      );
      const pdl = jenis.find((j) => j.nama.trim().toUpperCase() === "PDL");
      expect(pdl, "V011 seeds PDL").toBeTruthy();
      await page.goto(`${BASE}/pakaian-dinas/jenis/${pdl!.id}/spesifikasi`, { waitUntil: "domcontentloaded" });
      await page.getByTestId("tambah-spesifikasi").click();
      await page.getByLabel("Nama spesifikasi").fill(namaSpek);
      await page.getByLabel("Grup ukuran").selectOption(kode);
      await page.getByRole("button", { name: "Simpan" }).click();
      const baris = page.getByTestId("spesifikasi-tabel").locator("tr", { hasText: namaSpek });
      await expect(baris).toHaveCount(1, { timeout: 20000 });
      await expect(baris, "the table names the group, not its code").toContainText(namaGrup);

      // The order every fill-in screen offers is the one asserted above from the server: the employee's own
      // "Ukuran" page used to show it in a select too, and was removed (size entry is the operator's).

      // A group the specification still uses is refused, with the reason on screen.
      await page.goto(`${BASE}/pakaian-dinas/referensi-ukuran`, { waitUntil: "domcontentloaded" });
      await page.getByTestId(`grup-${kode}`).click();
      await page.getByTestId("hapus-grup").click();
      await page.getByTestId("hapus-grup").click();
      await expect(page.getByTestId("referensi-galat")).toContainText(/masih dipakai/i, { timeout: 15000 });
      expect(
        ((await (await request.get(`${GRUP_API}`, { headers: auth })).json()).data as Array<{ kode: string }>).some(
          (g) => g.kode === kode,
        ),
        "a refused delete leaves the group in place",
      ).toBeTruthy();

      // Remove the specification, then the sizes, then the group (each refusal above is the guard).
      await page.goto(`${BASE}/pakaian-dinas/jenis/${pdl!.id}/spesifikasi`, { waitUntil: "domcontentloaded" });
      const barisHapus = page.getByTestId("spesifikasi-tabel").locator("tr", { hasText: namaSpek });
      await barisHapus.getByRole("button", { name: "Hapus spesifikasi" }).click();
      await expect(barisHapus).toHaveCount(0, { timeout: 20000 });

      await page.goto(`${BASE}/pakaian-dinas/referensi-ukuran`, { waitUntil: "domcontentloaded" });
      await page.getByTestId(`grup-${kode}`).click();
      for (const u of ["41", "40"]) {
        await page.getByTestId(`hapus-${u}`).click();
        await page.getByTestId(`hapus-${u}`).click();
        await expect(page.locator(`[data-testid="ukuran-baris"][data-ukuran="${u}"]`)).toHaveCount(0, {
          timeout: 15000,
        });
      }
      await page.getByTestId("hapus-grup").click();
      await page.getByTestId("hapus-grup").click();
      await expect(page.getByTestId(`grup-${kode}`)).toHaveCount(0, { timeout: 15000 });
    } finally {
      await bersihkanGrup(request, kode);
    }
  });

  // The page used to stop at its empty state before drawing the add button, so an admin who removed the
  // last group (the server allows it) had no way to create the first one again. The two lists are
  // answered empty here because the seeded groups cannot be deleted (they are in use).
  test("with no groups at all the admin can still add the first one", async ({ page }) => {
    const vide = { success: true, data: [], message: "" };
    await page.route("**/pakaian-dinas/ukuran-grup", async (route) =>
      route.request().method() === "GET" ? route.fulfill({ json: vide }) : route.continue(),
    );
    await page.route("**/pakaian-dinas/ukuran", async (route) =>
      route.request().method() === "GET" ? route.fulfill({ json: vide }) : route.continue(),
    );
    await page.goto(`${BASE}/pakaian-dinas/referensi-ukuran`, { waitUntil: "domcontentloaded" });
    await expect(page.getByText("Belum ada grup ukuran")).toBeVisible({ timeout: 20000 });
    await expect(page.getByTestId("grup-kosong")).toBeVisible();
    await page.getByTestId("tambah-grup").click();
    await expect(page.getByTestId("form-grup"), "the form to create the first group is offered").toBeVisible();
  });

  test("a text group has no size list and says what it is for", async ({ page, request }) => {
    const stamp = Date.now();
    const kode = `E2E_TEKS_${stamp}`;
    try {
      await page.goto(`${BASE}/pakaian-dinas/referensi-ukuran`, { waitUntil: "domcontentloaded" });
      await page.getByTestId("tambah-grup").click();
      await page.locator("#grup-kode").fill(kode);
      await page.locator("#grup-nama").fill(`E2E Teks ${stamp}`);
      await page.locator("#grup-tipe").selectOption("TEKS");
      await page.getByTestId("simpan-grup").click();
      await expect(page.getByTestId("grup-detail")).toHaveAttribute("data-grup", kode, { timeout: 15000 });
      await expect(page.getByText("Isian teks")).toBeVisible();
      await expect(page.getByTestId("ukuran-daftar")).toHaveCount(0);
      await expect(page.getByTestId("tambah-ukuran"), "no size can be added to a text group").toHaveCount(0);

      // The server also refuses it, for a caller that skips the screen.
      const token = await tokenFor(request, "admin");
      const res = await request.post(`${PD_API}/ukuran`, {
        headers: { Authorization: `Bearer ${token}` },
        data: { group: kode, ukuran: "X" },
      });
      expect(res.status(), await res.text()).toBe(400);
    } finally {
      await bersihkanGrup(request, kode);
    }
  });
});

test.describe("Referensi Ukuran — everyone else may look, not change", () => {
  test.use({ storageState: storageStatePath("operator_a") });

  test("an operator sees the groups without any control that changes them", async ({ page, request }) => {
    await page.goto(`${BASE}/pakaian-dinas/referensi-ukuran`, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("grup-BAJU")).toBeVisible({ timeout: 20000 });
    await expect(page.getByTestId("tambah-grup")).toHaveCount(0);
    await expect(page.getByTestId("hapus-grup")).toHaveCount(0);
    await expect(page.getByTestId("tambah-ukuran")).toHaveCount(0);
    await expect(page.getByText("Hanya administrator dan validator pusat yang dapat mengubah referensi ini.")).toBeVisible();

    // Hidden is not enough: the server refuses the write.
    const token = await tokenFor(request, "operator_a");
    const auth = { Authorization: `Bearer ${token}` };
    const grup = await request.post(GRUP_API, { headers: auth, data: { kode: "E2E_TERLARANG", nama: "x" } });
    expect(grup.status(), "creating a group is for admin and validator pusat only").toBe(403);
    const ukuran = await request.post(`${PD_API}/ukuran`, { headers: auth, data: { group: "TOPI", ukuran: "99" } });
    expect(ukuran.status(), "adding a size is for admin and validator pusat only").toBe(403);
  });
});

test.describe("Referensi Ukuran — validator pusat may change it too, and describe it", () => {
  test.use({ storageState: storageStatePath("validator_pusat") });

  test("pusat creates a group with a description, adds a described size, edits it, and removes both", async ({
    page,
    request,
  }) => {
    const stamp = Date.now();
    const kode = `E2E_PUSAT_${stamp}`;
    const namaGrup = `E2E Pusat ${stamp}`;
    try {
      await page.goto(`${BASE}/pakaian-dinas/referensi-ukuran`, { waitUntil: "domcontentloaded" });
      // The controls are there for this role (they were admin-only).
      await expect(page.getByTestId("tambah-grup")).toBeVisible({ timeout: 20000 });
      await page.getByTestId("tambah-grup").click();
      await page.locator("#grup-kode").fill(kode);
      await page.locator("#grup-nama").fill(namaGrup);
      await page.getByTestId("grup-deskripsi").fill("Ukur lingkar kepala, dalam cm");
      await page.getByTestId("simpan-grup").click();
      await expect(page.getByTestId("referensi-sukses")).toContainText(namaGrup, { timeout: 15000 });
      await expect(page.getByTestId("grup-deskripsi-ubah")).toHaveValue("Ukur lingkar kepala, dalam cm");

      await page.getByTestId("ukuran-baru").fill("56");
      await page.getByTestId("ukuran-baru-deskripsi").fill("lingkar 55-56 cm");
      await page.getByTestId("tambah-ukuran").click();
      const baris = page.locator('[data-testid="ukuran-baris"][data-ukuran="56"]');
      await expect(baris).toHaveCount(1, { timeout: 15000 });
      await expect(baris.getByTestId("ukuran-keterangan")).toHaveText("lingkar 55-56 cm");

      // Edit the size's description in place.
      await page.getByTestId("ubah-keterangan-56").click();
      await page.getByTestId("keterangan-56").fill("lingkar 56-57 cm");
      await page.getByTestId("simpan-keterangan-56").click();
      await expect(baris.getByTestId("ukuran-keterangan")).toHaveText("lingkar 56-57 cm", { timeout: 15000 });

      // What the screen shows is what the server holds, and any role reads it as a hint.
      const operator = await tokenFor(request, "operator_a");
      const dibaca = await request.get(`${PD_API}/ukuran?group=${kode}`, {
        headers: { Authorization: `Bearer ${operator}` },
      });
      expect((await dibaca.json()).data[0].deskripsi).toBe("lingkar 56-57 cm");

      // Deleting is also theirs, and through the page: the size first (two clicks: the first asks
      // "Yakin?"), then the now-empty group. Cleanup below runs as admin only if this did not.
      await page.getByTestId("hapus-56").click();
      await page.getByTestId("hapus-56").click();
      await expect(page.locator('[data-testid="ukuran-baris"][data-ukuran="56"]')).toHaveCount(0, {
        timeout: 15000,
      });
      await page.getByTestId("hapus-grup").click();
      await page.getByTestId("hapus-grup").click();
      await expect(page.getByTestId("referensi-sukses")).toContainText("Grup dihapus", {
        timeout: 15000,
      });
      await expect(page.getByTestId(`grup-${kode}`)).toHaveCount(0);
      const sisa = await request.get(GRUP_API, { headers: { Authorization: `Bearer ${operator}` } });
      const kodeGrup = ((await sisa.json()).data as Array<{ kode: string }>).map((g) => g.kode);
      expect(kodeGrup, "the server no longer has it").not.toContain(kode);
    } finally {
      await bersihkanGrup(request, kode);
    }
  });
});

test.describe("Referensi Ukuran — the descriptions reach whoever fills in the sizes", () => {
  test.use({ storageState: storageStatePath("operator_a") });

  test("a size's meaning shows under the chosen size, the group description does not show in the header; the submitted size is unchanged", async ({
    page,
    request,
  }) => {
    const pusat = await tokenFor(request, "validator_pusat");
    const authPusat = { Authorization: `Bearer ${pusat}` };
    const { pengajuanId } = await kampanyeBaru(request);
    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/isi`, {
      waitUntil: "domcontentloaded",
    });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });

    // The first column that is a list (not free text) tells which group and which size to describe.
    const operator = await tokenFor(request, "operator_a");
    const roster = await request.get(`${PD_API}/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/pegawai`, {
      headers: { Authorization: `Bearer ${operator}` },
    });
    const kolom = ((await roster.json()).data.pakaian as Array<{ spesifikasi_ukuran_group: string }>)[0];
    const kode = kolom.spesifikasi_ukuran_group.toUpperCase();
    const semuaGrup = (await (await request.get(GRUP_API, { headers: authPusat })).json()).data as Array<{
      kode: string;
      nama: string;
      urutan: number;
      is_active: boolean;
      tipe: string;
      deskripsi: string | null;
    }>;
    const grup = semuaGrup.find((g) => g.kode === kode)!;
    test.skip(grup.tipe === "TEKS", "the first column of this campaign is free text: no sizes to describe");
    const ukuran = (await (await request.get(`${PD_API}/ukuran?group=${kode}`, { headers: authPusat })).json())
      .data as Array<{ ukuran: string; deskripsi: string | null }>;
    const awalUkuran = ukuran[0];

    try {
      let r = await request.put(`${GRUP_API}/${kode}`, {
        headers: authPusat,
        data: { nama: grup.nama, urutan: grup.urutan, is_active: grup.is_active, deskripsi: "Ukur pada bagian yang terlebar" },
      });
      expect(r.ok(), await r.text()).toBeTruthy();
      r = await request.put(`${PD_API}/ukuran/${kode}/${encodeURIComponent(awalUkuran.ukuran)}/deskripsi`, {
        headers: authPusat,
        data: { deskripsi: "lingkar 98-102 cm" },
      });
      expect(r.ok(), await r.text()).toBeTruthy();

      await page.reload({ waitUntil: "domcontentloaded" });
      await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
      // The group description is set (above) but the column header carries the column name only: the
      // operator asked for no description under a column name.
      await expect(page.getByTestId("pengisian-tabel").locator("thead th").first()).toBeVisible();
      await expect(
        page.getByTestId("ukuran-petunjuk-grup"),
        "no description under any column name",
      ).toHaveCount(0);

      const baris = page.getByTestId("pengisian-baris").first();
      const pilihan = baris.getByTestId("ukuran-pilihan").first();
      const nip = (await baris.getAttribute("data-nip"))!;
      // And SAVE it: the request the table sends carries the label, not the hint, and the server
      // holds it afterwards. A regression in the save request would pass everything below.
      const simpan = tungguSimpan(page, nip);
      await pilihan.selectOption(awalUkuran.ukuran);
      await expect(baris.getByTestId("ukuran-petunjuk-ukuran").first()).toHaveText("lingkar 98-102 cm");
      // The hint is not part of the value: what is submitted is the size's label.
      await expect(pilihan).toHaveValue(awalUkuran.ukuran);
      expect((await simpan).ok()).toBeTruthy();
      const sesudah = await request.get(
        `${PD_API}/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/pegawai`,
        { headers: { Authorization: `Bearer ${operator}` } },
      );
      const orang = ((await sesudah.json()).data.pegawai as Array<{
        nip: string;
        ukuran: Array<{ pakaian_id: string; ukuran: string }>;
      }>).find((p) => p.nip === nip);
      expect(orang, `employee ${nip} is on the roster`).toBeTruthy();
      expect(
        orang!.ukuran.map((u) => u.ukuran),
        "the stored size is the label that was picked, not the hint text",
      ).toContain(awalUkuran.ukuran);
    } finally {
      await request.put(`${GRUP_API}/${kode}`, {
        headers: authPusat,
        data: { nama: grup.nama, urutan: grup.urutan, is_active: grup.is_active, deskripsi: grup.deskripsi },
      });
      await request.put(`${PD_API}/ukuran/${kode}/${encodeURIComponent(awalUkuran.ukuran)}/deskripsi`, {
        headers: authPusat,
        data: { deskripsi: awalUkuran.deskripsi },
      });
    }
  });
});

// ── Gambar referensi pakaian dinas (V022) ────────────────────────────────────────────────────
// Two real PNGs (every chunk checksum correct, so any decoder — the browser's and the server's —
// accepts them) in different colours, for "install" and "replace". Built here rather than pasted
// as base64: a pasted blob with one wrong checksum is rejected before the test reaches what it
// tests.
function crc32(buf: Buffer): number {
  let c = ~0;
  for (const b of buf) {
    c ^= b;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  }
  return ~c >>> 0;
}
function pngBerwarna(w: number, h: number, rgb: [number, number, number]): Buffer {
  const potong = (tipe: string, isi: Buffer) => {
    const panjang = Buffer.alloc(4);
    panjang.writeUInt32BE(isi.length);
    const badan = Buffer.concat([Buffer.from(tipe), isi]);
    const cek = Buffer.alloc(4);
    cek.writeUInt32BE(crc32(badan));
    return Buffer.concat([panjang, badan, cek]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 2; // RGB
  const baris = Buffer.alloc(w * 3 + 1); // filter byte 0, then pixels
  for (let x = 0; x < w; x++) rgb.forEach((v, i) => (baris[1 + x * 3 + i] = v));
  const mentah = Buffer.concat(Array.from({ length: h }, () => baris));
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    potong("IHDR", ihdr),
    potong("IDAT", zlib.deflateSync(mentah)),
    potong("IEND", Buffer.alloc(0)),
  ]);
}
const PNG_A = pngBerwarna(32, 32, [60, 120, 90]);
const PNG_B = pngBerwarna(32, 32, [200, 120, 40]);

async function gambarBerukuran(img: import("@playwright/test").Locator): Promise<number> {
  return img.evaluate((el: HTMLImageElement) => el.naturalWidth);
}

// `<img>` yang sudah ada di halaman belum tentu sudah dimuat (kotaknya terlihat sejak dipasang),
// dan yang ditolak CSP juga "terlihat": hanya `naturalWidth` yang membedakan. Gambar referensi
// disajikan dari URL blob:, jadi `img-src` harus memuat `blob:` — ini menunggu dekodenya, dan
// bila tak kunjung terdekode pesannya menunjuk ke sana.
async function tungguTerdekode(img: import("@playwright/test").Locator): Promise<void> {
  await expect
    .poll(() => gambarBerukuran(img), {
      message: "the browser decoded the picture (a blob: image refused by the CSP stays at 0)",
      timeout: 15000,
    })
    .toBeGreaterThan(0);
}

test.describe("Gambar referensi — validator pusat mengatur, semua peran melihat", () => {
  test.use({ storageState: storageStatePath("validator_pusat") });

  test("jenis: pasang, ganti, tolak yang bukan gambar, hapus — dan operator melihatnya tanpa kendali", async ({
    page,
    request,
    browser,
  }) => {
    const pusat = await tokenFor(request, "validator_pusat");
    const auth = { Authorization: `Bearer ${pusat}` };
    const daftar = (await (await request.get(`${PD_API}/jenis?page=1&per_page=20`, { headers: auth })).json())
      .data as Array<{ id: string; nama: string; gambar_versi: string | null }>;
    const jenis = daftar.find((j) => j.gambar_versi === null);
    test.skip(!jenis, "every jenis on the first page already has an image");
    const jalan = `${PD_API}/jenis/${jenis!.id}/gambar`;
    try {
      await page.goto(`${BASE}/pakaian-dinas/jenis`, { waitUntil: "domcontentloaded" });
      const baris = page
        .locator("tbody tr")
        .filter({ has: page.getByRole("cell", { name: jenis!.nama, exact: true }) })
        .first();
      await expect(baris.getByTestId("gambar-kosong")).toBeVisible({ timeout: 20000 });

      // Pasang.
      await baris.getByTestId("gambar-berkas").setInputFiles({ name: "pdh.png", mimeType: "image/png", buffer: PNG_A });
      const img = baris.getByTestId("gambar-referensi");
      await expect(img).toBeVisible({ timeout: 20000 });
      await tungguTerdekode(img);
      const tersimpan = await request.get(jalan, { headers: auth });
      expect(tersimpan.status()).toBe(200);
      expect(tersimpan.headers()["content-type"]).toBe("image/png");
      const etagA = tersimpan.headers()["etag"];

      // Yang bukan gambar raster ditolak di layar, dengan alasan, dan tak mengubah apa pun.
      await baris.getByTestId("gambar-berkas").setInputFiles({
        name: "x.svg",
        mimeType: "image/svg+xml",
        buffer: Buffer.from("<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>"),
      });
      await expect(baris.getByTestId("gambar-galat")).toContainText("PNG atau JPEG");
      expect((await request.get(jalan, { headers: auth })).headers()["etag"], "unchanged").toBe(etagA);
      // Ekstensi benar tetapi isi bukan gambar: server yang menolak, dan pesannya sampai ke layar.
      await baris.getByTestId("gambar-berkas").setInputFiles({
        name: "palsu.png",
        mimeType: "image/png",
        buffer: Buffer.from("ini bukan gambar sama sekali"),
      });
      await expect(baris.getByTestId("gambar-galat")).toContainText("tidak sesuai dengan ekstensi", { timeout: 15000 });
      // Tanda tangan PNG utuh tetapi isinya terpotong: tak boleh menimpa gambar yang berfungsi.
      await baris.getByTestId("gambar-berkas").setInputFiles({
        name: "terpotong.png",
        mimeType: "image/png",
        buffer: PNG_B.subarray(0, Math.floor(PNG_B.length / 2)),
      });
      await expect(baris.getByTestId("gambar-galat")).toContainText("rusak atau terpotong", { timeout: 15000 });
      const sesudahGagal = await request.get(jalan, { headers: auth });
      expect(sesudahGagal.headers()["etag"], "the working picture is untouched").toBe(etagA);
      expect(Buffer.from(await sesudahGagal.body()).equals(PNG_A)).toBe(true);

      // Ganti.
      await baris.getByTestId("gambar-berkas").setInputFiles({ name: "baru.png", mimeType: "image/png", buffer: PNG_B });
      await expect
        .poll(async () => (await request.get(jalan, { headers: auth })).headers()["etag"], { timeout: 15000 })
        .not.toBe(etagA);
      await expect(baris.getByTestId("gambar-referensi")).toBeVisible({ timeout: 20000 });

      // Operator: melihat gambarnya, tanpa satu pun kendali untuk mengubahnya.
      const ctx = await browser.newContext({ storageState: storageStatePath("operator_a") });
      const halamanOperator = await ctx.newPage();
      try {
        await halamanOperator.goto(`${BASE}/pakaian-dinas/jenis`, { waitUntil: "domcontentloaded" });
        const barisOperator = halamanOperator
          .locator("tbody tr")
          .filter({ has: halamanOperator.getByRole("cell", { name: jenis!.nama, exact: true }) })
          .first();
        const imgOperator = barisOperator.getByTestId("gambar-referensi");
        await expect(imgOperator).toBeVisible({ timeout: 20000 });
        await tungguTerdekode(imgOperator);
        await expect(barisOperator.getByTestId("gambar-pilih")).toHaveCount(0);
        await expect(barisOperator.getByTestId("gambar-hapus")).toHaveCount(0);
      } finally {
        await ctx.close();
      }

      // Hapus lewat halaman (dua klik).
      await baris.getByTestId("gambar-hapus").click();
      await baris.getByTestId("gambar-hapus").click();
      await expect(baris.getByTestId("gambar-kosong")).toBeVisible({ timeout: 20000 });
      expect((await request.get(jalan, { headers: auth })).status(), "gone on the server").toBe(404);
    } finally {
      await request.delete(jalan, { headers: auth });
    }
  });

  test("spesifikasi: gambar dipasang dari halaman spesifikasi, dan kepala kolom tabel pengisian operator tidak menampilkannya", async ({
    page,
    request,
    browser,
  }) => {
    const pusat = await tokenFor(request, "validator_pusat");
    const auth = { Authorization: `Bearer ${pusat}` };
    // `kampanyeBaru` memilih spesifikasi PERTAMA dari PDH: gambar dipasang pada yang sama, sehingga
    // satu-satunya kolom di tabel pengisian itulah yang harus menampilkannya.
    const jenis = await fetchRows<{ id: string; nama: string }>(
      request,
      `${PD_API}/jenis?page=1&per_page=100`,
      pusat,
      "jenis list",
    );
    const pdh = jenis.find((j) => j.nama.trim().toUpperCase() === "PDH");
    expect(pdh, "V011 seeds PDH").toBeTruthy();
    const spesifikasi = await fetchRows<{ id: string; nama: string }>(
      request,
      `${PD_API}/spesifikasi?page=1&per_page=100&jenis_pakaian_dinas_id=${pdh!.id}`,
      pusat,
      "spesifikasi list",
    );
    const kolom = spesifikasi[0];
    const jalan = `${PD_API}/spesifikasi/${kolom.id}/gambar`;
    try {
      // Dipasang oleh validator pusat dari halaman spesifikasi jenisnya.
      await page.goto(`${BASE}/pakaian-dinas/jenis/${pdh!.id}/spesifikasi`, { waitUntil: "domcontentloaded" });
      const baris = page
        .getByTestId("spesifikasi-tabel")
        .locator("tbody tr")
        .filter({ has: page.getByRole("button", { name: kolom.nama, exact: true }) })
        .first();
      await expect(baris.getByTestId("gambar-kosong")).toBeVisible({ timeout: 20000 });
      await baris.getByTestId("gambar-berkas").setInputFiles({ name: "kemeja.png", mimeType: "image/png", buffer: PNG_A });
      await expect(baris.getByTestId("gambar-referensi")).toBeVisible({ timeout: 20000 });
      expect((await request.get(jalan, { headers: auth })).status()).toBe(200);

      const { pengajuanId } = await kampanyeBaru(request);
      // Gambar itu ada di halaman spesifikasi, tetapi kepala kolom tabel pengisian tak lagi memuat gambar
      // (permintaan pengguna): kotak gambar tak membantu pengisi dan memakan tempat di tiap kolom.
      const ctx = await browser.newContext({ storageState: storageStatePath("operator_a") });
      const halaman = await ctx.newPage();
      try {
        await halaman.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/isi`, {
          waitUntil: "domcontentloaded",
        });
        await expect(halaman.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
        const kepala = halaman.getByTestId("pengisian-tabel").locator("thead");
        await expect(kepala.locator("th").first()).toBeVisible({ timeout: 20000 });
        await expect(
          kepala.locator("img, [data-testid=gambar-referensi], [data-testid=gambar-kosong]"),
          "the column header carries no reference image, set or not",
        ).toHaveCount(0);
      } finally {
        await ctx.close();
      }
    } finally {
      await request.delete(jalan, { headers: auth });
    }
  });
});

// ── Pengisian: a text column (nama dada) next to a choice column ────────────
test.describe("Pakaian Dinas — a text column in the fill-in table", () => {
  test.use({ storageState: storageStatePath("operator_a") });

  test("nama dada is typed, not picked; a profile value is offered; the full text is stored", async ({
    page,
    request,
  }) => {
    const operator = await tokenFor(request, "operator_a");
    const kolomProfil = await fetchRows<{
      spesifikasi_id: string;
      jenis_pakaian_nama: string;
      spesifikasi_nama: string;
    }>(request, `${PD_API}/ukuran-profil`, operator, "profile columns");
    const kaos = kolomProfil.find((k) => k.jenis_pakaian_nama === "PDL" && k.spesifikasi_nama === "Kaos");
    const namaDada = kolomProfil.find((k) => k.jenis_pakaian_nama === "PDL" && k.spesifikasi_nama === "Nama Dada");
    expect(kaos && namaDada, "V019 seeds PDL / Kaos and PDL / Nama Dada").toBeTruthy();

    // The operator is also a pegawai on the roster: their profile is what the row offers.
    const profil = await request.put(`${PD_API}/ukuran-profil`, {
      headers: { Authorization: `Bearer ${operator}` },
      data: {
        ukuran: [
          { spesifikasi_id: kaos!.spesifikasi_id, ukuran: "M" },
          { spesifikasi_id: namaDada!.spesifikasi_id, ukuran: "E2E PROFIL" },
        ],
      },
    });
    expect(profil.ok(), await profil.text()).toBeTruthy();

    const pusat = await tokenFor(request, "validator_pusat");
    const jenis = await fetchRows<{ id: string; nama: string }>(
      request,
      `${PD_API}/jenis?page=1&per_page=100`,
      pusat,
      "jenis list",
    );
    const pdl = jenis.find((j) => j.nama.trim().toUpperCase() === "PDL");
    expect(pdl, "V011 seeds PDL").toBeTruthy();
    const created = await request.post(`${PD_API}/pengajuan`, {
      headers: { Authorization: `Bearer ${pusat}` },
      data: {
        nama: `E2E nama dada ${Date.now()}`,
        tahun: 2026,
        tgl_mulai: hari(-60),
        tgl_selesai: hari(300),
        is_reguler: true,
        pilihan_satker: "sebagian",
        jenis_pakaian_dinas_id: pdl!.id,
        spesifikasi_ids: [kaos!.spesifikasi_id, namaDada!.spesifikasi_id],
        satker_ids: [SATKER_REVISI],
      },
    });
    expect(created.status(), await created.text()).toBe(201);
    const pengajuanId = (await created.json()).data.id as string;

    await page.goto(`${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/isi`, {
      waitUntil: "domcontentloaded",
    });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });

    const baris = barisPegawai(page, NIP_OPERATOR_A);
    // One choice column and one text column: a select for the shirt, a text box for the name.
    const kaosPilih = baris.getByTestId("ukuran-pilihan");
    const teks = baris.getByTestId("ukuran-teks");
    await expect(kaosPilih).toHaveCount(1);
    await expect(teks).toHaveCount(1);
    // Offered, not entered for the operator.
    await expect(kaosPilih).toHaveValue("");
    await expect(teks).toHaveValue("");

    const dariProfil = tungguSimpan(page, NIP_OPERATOR_A);
    await baris.getByTestId("pakai-usulan").click();
    expect((await dariProfil).ok()).toBeTruthy();
    await expect(kaosPilih).toHaveValue("M");
    await expect(teks, "the profile value fills the text column too").toHaveValue("E2E PROFIL");

    // 22 characters: valid for the profile and for the campaign (the campaign column used to hold 20).
    // A text box saves when the typing is DONE (leaving the box), not on every letter.
    const panjang = "MUHAMMAD RIZKY PRATAMA";
    expect(panjang.length).toBe(22);
    const simpan = tungguSimpan(page, NIP_OPERATOR_A);
    await teks.fill(panjang);
    await teks.press("Tab");
    expect((await simpan).ok()).toBeTruthy();

    const roster = await request.get(
      `${PD_API}/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/pegawai`,
      { headers: { Authorization: `Bearer ${pusat}` } },
    );
    const saved = (await roster.json()).data.pegawai.find(
      (p: { nip: string }) => p.nip === NIP_OPERATOR_A,
    );
    expect(saved.sudah_diisi).toBe(true);
    expect((saved.ukuran as Array<{ ukuran: string }>).map((u) => u.ukuran).sort()).toEqual(["M", panjang].sort());

    // Still the whole text after a reload (the cell cuts nothing: the box is as wide as the column).
    await page.reload({ waitUntil: "domcontentloaded" });
    await expect(barisPegawai(page, NIP_OPERATOR_A).getByTestId("ukuran-teks")).toHaveValue(panjang);
  });
});

// ── Excel untuk satker besar ────────────────────────────────────────────────────────────────────
// Unduh daftar pegawai, isi di luar aplikasi, unggah kembali. Berkas diperiksa SEKALIGUS di server:
// diterapkan seluruhnya atau tidak sama sekali, dan kesalahan menyebut baris, NIP, dan kolomnya.
// Berkas unggahan dirakit di sini (`helpers/xlsx-mini.ts`) dari judul kolom yang dibaca dari
// roster, jadi yang diuji adalah pembaca di server, bukan salinan templatnya.
interface RosterExcel {
  pengajuan_satker_id: string;
  pengajuan_nama: string;
  satker_kode: string;
  pakaian: Array<{
    spesifikasi_nama: string;
    subspesifikasi_nama: string | null;
    subspesifikasi_gender: string | null;
    spesifikasi_ukuran_group: string;
  }>;
  pegawai: Array<{
    nip: string;
    nama: string;
    jenis_kelamin: string;
    dikeluarkan: boolean;
    sudah_diisi: boolean;
    ukuran: Array<{ ukuran: string }>;
  }>;
}

test.describe("Pakaian Dinas — Excel: unduh, isi di luar, unggah kembali", () => {
  test.use({ storageState: storageStatePath("operator_a") });

  const NIP = "200000000000000001";

  async function siapkan(request: APIRequestContext) {
    const { pengajuanId } = await kampanyeBaru(request);
    const pusat = await tokenFor(request, "validator_pusat");
    const baca = async (): Promise<RosterExcel> =>
      (
        await (
          await request.get(`${PD_API}/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/pegawai`, {
            headers: { Authorization: `Bearer ${pusat}` },
          })
        ).json()
      ).data as RosterExcel;
    const roster = await baca();
    const kolom = roster.pakaian[0];
    const judul = (kolom.subspesifikasi_nama ?? "").trim() || kolom.spesifikasi_nama.trim();
    const daftar = await fetchRows<{ ukuran: string }>(
      request,
      `${PD_API}/ukuran?group=${encodeURIComponent(kolom.spesifikasi_ukuran_group)}`,
      pusat,
      "valid sizes of the column",
    );
    expect(daftar.length, "the column's size family has choices").toBeGreaterThan(0);
    return {
      pengajuanId,
      baca,
      judul,
      // Penanda yang ditulis server di berkas unduhan: berkas tanpa itu ditolak seluruhnya.
      penanda: {
        pengajuanSatkerId: roster.pengajuan_satker_id,
        satkerKode: roster.satker_kode,
        pengajuanNama: roster.pengajuan_nama,
      },
      ukuranSah: daftar[0].ukuran,
      /** A second size of the same column, for an edit that must NOT survive the import. */
      ukuranLain: (daftar[1] ?? daftar[0]).ukuran,
      pegawai: roster.pegawai.find((p) => p.nip === NIP)!,
      halaman: `${BASE}/pakaian-dinas/pengajuan/${pengajuanId}/satker/${SATKER_REVISI}/isi`,
    };
  }

  const kepala = (judul: string) => ["NIP", "Nama", "Jenis Kelamin", judul];

  test("the file comes down as a real spreadsheet named for the satker", async ({ page, request }) => {
    const { halaman } = await siapkan(request);
    await page.goto(halaman, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });

    const [unduhan] = await Promise.all([
      page.waitForEvent("download"),
      page.getByTestId("unduh-excel").click(),
    ]);
    // Server menamainya dengan kampanye, satker, dan awalan ID: dua kampanye untuk satu satker tak
    // boleh menghasilkan dua unduhan bernama sama.
    expect(unduhan.suggestedFilename()).toMatch(
      new RegExp(`^Ukuran_E2E_revisi_\\d+_${SATKER_REVISI}_[0-9a-f]{8}\\.xlsx$`),
    );
    const jalan = await unduhan.path();
    const byte = readFileSync(jalan);
    expect(byte.subarray(0, 2).toString("latin1"), "an .xlsx is a zip: it starts with PK").toBe("PK");
    expect(byte.length).toBeGreaterThan(2000);
  });

  test("a file that is not .xlsx is refused on screen and never sent", async ({ page, request }) => {
    const { halaman } = await siapkan(request);
    const kiriman: string[] = [];
    page.on("request", (r) => {
      if (r.method() === "POST" && r.url().includes("/ukuran-excel")) kiriman.push(r.url());
    });
    await page.goto(halaman, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });

    await page.getByTestId("berkas-excel").setInputFiles({
      name: "data.csv",
      mimeType: "text/csv",
      buffer: Buffer.from("NIP,Nama\n"),
    });
    await expect(page.getByTestId("excel-galat-umum")).toContainText(".xlsx");
    await page.getByTestId("berkas-excel").setInputFiles({
      name: "besar.xlsx",
      mimeType: "application/octet-stream",
      buffer: Buffer.alloc(2 * 1024 * 1024 + 1),
    });
    await expect(page.getByTestId("excel-galat-umum")).toContainText("2 MB");
    expect(kiriman, "a refused file costs no request").toEqual([]);
  });

  test("a file with mistakes is refused whole, every mistake names its row and column, nothing is saved", async ({
    page,
    request,
  }) => {
    const { halaman, judul, baca, penanda } = await siapkan(request);
    await page.goto(halaman, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });

    // Row 2: a size that is not on the list. Row 3: a NIP that is not on this satker.
    const berkas = buatXlsx(
      [
        kepala(judul),
        [NIP, "", "", "UKURAN-NGAWUR"],
        ["199999999999999999", "", "", "L"],
      ],
      { penanda },
    );
    await page.getByTestId("berkas-excel").setInputFiles({
      name: "isi.xlsx",
      mimeType: "application/octet-stream",
      buffer: berkas,
    });
    const hasil = page.getByTestId("excel-hasil");
    await expect(hasil).toBeVisible({ timeout: 20000 });
    await expect(hasil).toHaveAttribute("data-diterapkan", "false");
    await expect(hasil).toContainText("2 kesalahan");
    const galat = page.getByTestId("excel-galat");
    await expect(galat, "every mistake is listed, not just the first").toHaveCount(2);
    await expect(galat.nth(0)).toContainText(NIP);
    await expect(galat.nth(0)).toContainText(judul);
    await expect(galat.nth(0).getByTestId("excel-galat-baris"), "the Excel row of the first mistake").toHaveText("2");
    await expect(galat.nth(1).getByTestId("excel-galat-baris")).toHaveText("3");

    const sesudah = await baca();
    expect(
      sesudah.pegawai.find((p) => p.nip === NIP)!.sudah_diisi,
      "a refused file leaves the satker exactly as it was",
    ).toBe(false);
  });

  test("a correct file is applied, the list shows it, and it can be uploaded again unchanged", async ({
    page,
    request,
  }) => {
    const { halaman, judul, ukuranSah, baca, penanda } = await siapkan(request);
    await page.goto(halaman, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });

    const berkas = buatXlsx([kepala(judul), [NIP, "", "", ukuranSah]], { penanda });
    const unggah = () =>
      page.getByTestId("berkas-excel").setInputFiles({
        name: "isi.xlsx",
        mimeType: "application/octet-stream",
        buffer: berkas,
      });
    await unggah();
    const hasil = page.getByTestId("excel-hasil");
    await expect(hasil).toHaveAttribute("data-diterapkan", "true", { timeout: 20000 });
    await expect(hasil).toContainText("1 pegawai diperbarui");

    const tersimpan = (await baca()).pegawai.find((p) => p.nip === NIP)!;
    expect(tersimpan.sudah_diisi).toBe(true);
    expect(tersimpan.ukuran.map((u) => u.ukuran)).toEqual([ukuranSah]);
    // The list was reloaded: the size is chosen in the row's own cell.
    await expect(barisPegawai(page, NIP).getByTestId("ukuran-pilihan").first()).toHaveValue(ukuranSah, {
      timeout: 15000,
    });

    // The same file again changes nobody: it is accepted and says so.
    await unggah();
    await expect(page.getByTestId("excel-hasil")).toContainText("0 pegawai diperbarui", { timeout: 20000 });
  });

  test("while an upload runs the table refuses edits, so a late save cannot undo the import", async ({
    page,
    request,
  }) => {
    const { halaman, judul, ukuranSah, ukuranLain, baca, penanda } = await siapkan(request);
    test.skip(ukuranSah === ukuranLain, "the column offers a single size: nothing to tell apart");
    await page.goto(halaman, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });

    // The server applies the import at once; only its ANSWER reaches the page late. Until then the page
    // still shows the old table, and an edit made there carries the values from BEFORE the import.
    await page.route("**/ukuran-excel", async (route) => {
      if (route.request().method() !== "POST") return route.continue();
      const asli = await route.fetch();
      await new Promise((r) => setTimeout(r, 1500));
      await route.fulfill({ response: asli });
    });
    const simpanBaris: string[] = [];
    page.on("request", (r) => {
      if (r.method() === "PUT" && r.url().includes("/pegawai/")) simpanBaris.push(r.url());
    });

    const pilihan = barisPegawai(page, NIP).getByTestId("ukuran-pilihan").first();
    await page.getByTestId("berkas-excel").setInputFiles({
      name: "isi.xlsx",
      mimeType: "application/octet-stream",
      buffer: buatXlsx([kepala(judul), [NIP, "", "", ukuranSah]], { penanda }),
    });
    await expect(pilihan, "the table is locked from the moment the upload starts").toBeDisabled();
    await expect(pilihan.selectOption(ukuranLain, { timeout: 700 })).rejects.toThrow();

    await expect(page.getByTestId("excel-hasil")).toHaveAttribute("data-diterapkan", "true", { timeout: 20000 });
    await expect(pilihan).toHaveValue(ukuranSah, { timeout: 15000 });
    await expect(pilihan, "the refreshed table is editable again").toBeEnabled();
    expect(simpanBaris, "no row save was sent during the upload").toEqual([]);
    expect((await baca()).pegawai.find((p) => p.nip === NIP)!.ukuran.map((u) => u.ukuran)).toEqual([ukuranSah]);
  });

  test("a workbook that carries no marker is refused whole with a sentence, and the sizes stay unsaved", async ({
    page,
    request,
  }) => {
    const { halaman, judul, ukuranSah, baca } = await siapkan(request);
    await page.goto(halaman, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    // Isinya benar semua, tetapi tak ada penanda pengajuan: dua kampanye untuk satker yang sama
    // memuat judul dan pegawai yang sama, jadi berkas ini bisa menimpa kampanye yang salah.
    await page.getByTestId("berkas-excel").setInputFiles({
      name: "buatan-sendiri.xlsx",
      mimeType: "application/octet-stream",
      buffer: buatXlsx([kepala(judul), [NIP, "", "", ukuranSah]]),
    });
    const hasil = page.getByTestId("excel-hasil");
    await expect(hasil).toHaveAttribute("data-diterapkan", "false", { timeout: 20000 });
    await expect(page.getByTestId("excel-galat")).toHaveCount(1);
    await expect(page.getByTestId("excel-galat")).toContainText("penanda");
    expect((await baca()).pegawai.find((p) => p.nip === NIP)!.sudah_diisi).toBe(false);
  });

  test("a workbook over nginx's old 1 MiB body cap goes through the browser's own proxy", async ({
    page,
    request,
  }) => {
    // Layar mengizinkan sampai 2 MB, aplikasi menerima 2 MiB, tetapi proxy yang melayani peramban
    // memotong badan di 1 MiB (413) sebelum aplikasi melihatnya: "galat jaringan". Dikirim lewat
    // layar karena `request` Playwright langsung ke API dan tak melewati proxy itu.
    const { halaman, judul, ukuranSah, baca, penanda } = await siapkan(request);
    await page.goto(halaman, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
    const besar = buatXlsx([kepala(judul), [NIP, "", "", ukuranSah]], {
      penanda,
      ganjalByte: 1_600_000,
    });
    expect(besar.length, "premise: di atas 1 MiB, di bawah 2 MiB").toBeGreaterThan(1_048_576);
    expect(besar.length).toBeLessThan(2 * 1_048_576);
    await page.getByTestId("berkas-excel").setInputFiles({
      name: "besar.xlsx",
      mimeType: "application/octet-stream",
      buffer: besar,
    });
    await expect(page.getByTestId("excel-hasil")).toHaveAttribute("data-diterapkan", "true", {
      timeout: 30000,
    });
    await expect(page.getByTestId("excel-galat-umum")).toHaveCount(0);
    expect((await baca()).pegawai.find((p) => p.nip === NIP)!.sudah_diisi).toBe(true);
  });

  test("someone who only reads the satker may download the file but is not offered the upload", async ({
    browser,
    request,
  }) => {
    const { halaman } = await siapkan(request);
    const ctx = await browser.newContext({ storageState: storageStatePath("validator_pusat") });
    try {
      const pw = await ctx.newPage();
      await pw.goto(halaman, { waitUntil: "domcontentloaded" });
      await expect(pw.getByTestId("pengisian-tabel")).toBeVisible({ timeout: 20000 });
      await expect(pw.getByTestId("unduh-excel")).toBeVisible();
      await expect(pw.getByTestId("unggah-excel")).toHaveCount(0);
    } finally {
      await ctx.close();
    }
  });
});

// ── Laporan: Eselon per tingkat dengan "Non Eselon", dan filter berjenjang Wilayah → Satker ─────────────────────
//
// MySIMKARI menyimpan eselon sebagai tingkat DAN sub-tingkat ("IV/a", "III/b") dan kosong untuk yang bukan
// pejabat struktural. Filter lama membandingkan teks utuh ("IV" = "IV"), jadi pada data nyata ia tak pernah
// cocok dengan "IV/a" (data contoh: 0 dari 1.740), dan tak ada pilihan untuk yang tanpa eselon. Wilayah (Kejati
// penaung) belum bisa dipilih; Satker memuat seluruh satker pengajuan.
//
// Seed 6b (lihat di atas): dua satker, 0200010 dan 0200020, keduanya di bawah Kejati 0200000, masing-masing
// satu pegawai berstatus eselon "IV".
test.describe("Pakaian Dinas — laporan: filter Eselon (Non Eselon) dan Wilayah → Satker", () => {
  test.use({ storageState: storageStatePath("admin") });

  const LAPORAN = `${BASE}/pakaian-dinas/laporan`;
  const KAMPANYE_LAPORAN = "d1000000-0000-4d00-8d00-0000000000c2";

  // Tiga wilayah, supaya jenjangnya terlihat: dua Kejati dan satu satker di luar Kejati mana pun.
  const satkerContoh = [
    { kode: "10.07", nama: "KEJARI KOTA TASIKMALAYA", wilayah: ["10", "KEJATI JAWA BARAT"] },
    { kode: "10.10", nama: "KEJARI KAB TASIKMALAYA", wilayah: ["10", "KEJATI JAWA BARAT"] },
    { kode: "11.01", nama: "KEJARI SEMARANG", wilayah: ["11", "KEJATI JAWA TENGAH"] },
    { kode: "00.01", nama: "KEJAKSAAN AGUNG", wilayah: null },
  ];

  async function simulasikanDaftarSatker(page: Page) {
    await page.route(new RegExp(`/pakaian-dinas/pengajuan/${KAMPANYE_LAPORAN}/satker(\\?.*)?$`), (route) =>
      route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({
          success: true,
          message: "ok",
          total: satkerContoh.length,
          page: 1,
          per_page: 1000,
          total_pages: 1,
          data: satkerContoh.map((s, i) => ({
            id: `x-${i}`,
            pengajuan_id: KAMPANYE_LAPORAN,
            satker_id: s.kode,
            aktivitas_id: 1008,
            created_at: "2026-01-01T00:00:00Z",
            updated_at: "2026-01-01T00:00:00Z",
            satker_nama: s.nama,
            satker_kode: s.kode,
            wilayah_code: s.wilayah ? s.wilayah[0] : null,
            wilayah_nama: s.wilayah ? s.wilayah[1] : null,
          })),
        }),
      }),
    );
  }

  const teksPilihan = (page: Page, testid: string) =>
    page.getByTestId(testid).locator("option").allTextContents();

  test("Wilayah narrows the Satker choices, picking a Wilayah clears a picked Satker, and every choice reaches the request", async ({
    page,
  }) => {
    const rekap: string[] = [];
    page.on("request", (r) => {
      if (r.url().includes("/laporan/rekap-ukuran")) rekap.push(r.url());
    });
    await simulasikanDaftarSatker(page);
    await reachable(page, LAPORAN);

    // Sebelum periode dipilih keduanya mati dan berkata kenapa.
    await expect(page.getByTestId("laporan-wilayah")).toBeDisabled();
    await expect(page.getByTestId("laporan-satker")).toBeDisabled();

    await page.getByTestId("laporan-pengajuan").selectOption(KAMPANYE_LAPORAN);
    await expect(page.getByTestId("laporan-wilayah")).toBeEnabled();
    await expect.poll(() => teksPilihan(page, "laporan-wilayah")).toEqual([
      "Semua wilayah",
      "KEJATI JAWA BARAT",
      "KEJATI JAWA TENGAH",
      "Di luar Kejati (pusat)",
    ]);
    // Tanpa wilayah terpilih: semua satker.
    expect(await teksPilihan(page, "laporan-satker")).toEqual([
      "Semua satker",
      "KEJARI KOTA TASIKMALAYA",
      "KEJARI KAB TASIKMALAYA",
      "KEJARI SEMARANG",
      "KEJAKSAAN AGUNG",
    ]);

    // Pilih wilayah: satker menyempit ke wilayah itu.
    await page.getByTestId("laporan-wilayah").selectOption("10");
    await expect.poll(() => teksPilihan(page, "laporan-satker")).toEqual([
      "Semua satker",
      "KEJARI KOTA TASIKMALAYA",
      "KEJARI KAB TASIKMALAYA",
    ]);
    await expect.poll(() => rekap.at(-1) ?? "").toContain("wilayah=10");
    expect(rekap.at(-1)).not.toContain("satker_id=");

    // Pilih satker di dalamnya: kedua pilihan dikirim.
    await page.getByTestId("laporan-satker").selectOption("10.07");
    await expect.poll(() => rekap.at(-1) ?? "").toContain("satker_id=10.07");
    expect(rekap.at(-1)).toContain("wilayah=10");

    // Ganti wilayah: satker terpilih TIDAK terbawa (satker Jabar tak ada di wilayah Jateng), dan tampilannya
    // kembali "Semua Satker", bukan hanya sinyalnya.
    await page.getByTestId("laporan-wilayah").selectOption("11");
    await expect.poll(() => rekap.at(-1) ?? "").toContain("wilayah=11");
    expect(rekap.at(-1), "a satker of another wilayah must not stay selected").not.toContain("satker_id=");
    await expect(page.getByTestId("laporan-satker")).toHaveValue("");
    expect(await teksPilihan(page, "laporan-satker")).toEqual(["Semua satker", "KEJARI SEMARANG"]);

    // Satker di luar semua Kejati.
    await page.getByTestId("laporan-wilayah").selectOption("pusat");
    await expect.poll(() => rekap.at(-1) ?? "").toContain("wilayah=pusat");
    expect(await teksPilihan(page, "laporan-satker")).toEqual(["Semua satker", "KEJAKSAAN AGUNG"]);

    // Kembali ke "Semua Wilayah": semua satker tersedia lagi dan filter wilayah hilang dari permintaan.
    // (Permintaan tanpa filter sudah pernah dibuat, jadi cache menjawabnya; filter lain memaksa satu
    // permintaan baru yang kuncinya memuat semua sinyal.)
    await page.getByTestId("laporan-wilayah").selectOption("");
    await expect(page.getByTestId("laporan-satker")).toHaveValue("");
    expect(await teksPilihan(page, "laporan-satker")).toHaveLength(satkerContoh.length + 1);
    const sebelum = rekap.length;
    await page.getByTestId("laporan-eselon").selectOption({ label: "Eselon III" });
    await expect.poll(() => rekap.length).toBeGreaterThan(sebelum);
    expect(rekap.at(-1)).toContain("eselon=III");
    expect(rekap.at(-1), "no wilayah left once Semua Wilayah is picked").not.toContain("wilayah=");
  });

  test("changing the period clears a picked Wilayah and Satker, so a leftover cannot narrow the next report to nothing", async ({
    page,
  }) => {
    const rekap: string[] = [];
    page.on("request", (r) => {
      if (r.url().includes("/laporan/rekap-ukuran")) rekap.push(r.url());
    });
    await simulasikanDaftarSatker(page);
    await reachable(page, LAPORAN);
    await page.getByTestId("laporan-pengajuan").selectOption(KAMPANYE_LAPORAN);
    await page.getByTestId("laporan-wilayah").selectOption("10");
    await page.getByTestId("laporan-satker").selectOption("10.07");
    await expect.poll(() => rekap.at(-1) ?? "").toContain("satker_id=10.07");

    await page.getByTestId("laporan-pengajuan").selectOption("");
    await page.getByTestId("laporan-pengajuan").selectOption(KAMPANYE_LAPORAN);
    // Tampilannya kembali ke "Semua", bukan hanya sinyalnya.
    await expect(page.getByTestId("laporan-wilayah")).toHaveValue("");
    await expect(page.getByTestId("laporan-satker")).toHaveValue("");
    // Permintaan tanpa filter itu sudah pernah dibuat, jadi cache menjawabnya tanpa permintaan baru; filter
    // lain memaksa satu permintaan yang kuncinya memuat SEMUA sinyal, dan di situ tak boleh ada sisa.
    const sebelum = rekap.length;
    await page.getByTestId("laporan-eselon").selectOption({ label: "Eselon IV" });
    await expect.poll(() => rekap.length).toBeGreaterThan(sebelum);
    expect(rekap.at(-1)).toContain("eselon=IV");
    expect(rekap.at(-1), "no satker left over from the previous period").not.toContain("satker_id=");
    expect(rekap.at(-1), "no wilayah left over from the previous period").not.toContain("wilayah=");
  });

  test("Eselon offers the levels I to V and Non Eselon, and each choice is sent as the server expects it", async ({
    page,
  }) => {
    const rekap: string[] = [];
    page.on("request", (r) => {
      if (r.url().includes("/laporan/rekap-ukuran")) rekap.push(r.url());
    });
    await simulasikanDaftarSatker(page);
    await reachable(page, LAPORAN);
    await page.getByTestId("laporan-pengajuan").selectOption(KAMPANYE_LAPORAN);

    expect(await teksPilihan(page, "laporan-eselon")).toEqual([
      "Semua eselon",
      "Eselon I",
      "Eselon II",
      "Eselon III",
      "Eselon IV",
      "Eselon V",
      "Non Eselon",
    ]);

    await page.getByTestId("laporan-eselon").selectOption({ label: "Non Eselon" });
    await expect.poll(() => rekap.at(-1) ?? "").toContain("eselon=non_eselon");
    await page.getByTestId("laporan-eselon").selectOption({ label: "Eselon IV" });
    await expect.poll(() => rekap.at(-1) ?? "").toContain("eselon=IV");
  });

  // Server sungguhan (seed 6b): SQL-nya sendiri, tak ada yang disimulasikan. Dua satker (0200010, 0200020) di
  // bawah Kejati 0200000, satu pegawai eselon "IV" di masing-masing. Hanya benar pada server yang memuat
  // perubahan ini.
  test("the server filters by eselon level, by Non Eselon and by Wilayah, and the satker list carries each satker's wilayah", async ({
    request,
  }) => {
    const auth = { Authorization: `Bearer ${await tokenFor(request, "admin")}` };
    const jumlah = async (filter: string) => {
      const r = await request.get(
        `${PD_API}/laporan/daftar-pegawai?pengajuan_id=${KAMPANYE_LAPORAN}&page=1&per_page=100${filter}`,
        { headers: auth },
      );
      expect(r.status(), `${filter}: ${await r.text()}`).toBe(200);
      return ((await r.json()) as { total: number }).total;
    };

    expect(await jumlah(""), "the seed has one employee in each of the two satker").toBe(2);
    expect(await jumlah("&eselon=IV"), "level IV").toBe(2);
    expect(await jumlah("&eselon=iv"), "the level is not case sensitive").toBe(2);
    expect(await jumlah("&eselon=III"), "another level").toBe(0);
    expect(await jumlah("&eselon=non_eselon"), "both have an eselon, so none is Non Eselon").toBe(0);

    expect(await jumlah("&wilayah=0200000"), "both satker are under Kejati 0200000").toBe(2);
    expect(await jumlah("&wilayah=0200000&satker_id=0200010"), "wilayah and satker narrow together").toBe(1);
    expect(await jumlah("&wilayah=9999999"), "another wilayah").toBe(0);
    expect(await jumlah("&wilayah=pusat"), "pusat means under no Kejati").toBe(0);
    expect(await jumlah("&wilayah=0200000&eselon=IV&jenis_kelamin=P"), "three filters, three placeholders").toBe(1);

    const daftar = await request.get(`${PD_API}/pengajuan/${KAMPANYE_LAPORAN}/satker?page=1&per_page=100`, {
      headers: auth,
    });
    expect(daftar.status()).toBe(200);
    const baris = ((await daftar.json()) as { data: Array<{ satker_id: string; wilayah_code?: string | null }> }).data;
    const jakpus = baris.find((s) => s.satker_id === "0200010");
    expect(jakpus?.wilayah_code, "the satker list names the wilayah of each satker").toBe("0200000");
  });
});
