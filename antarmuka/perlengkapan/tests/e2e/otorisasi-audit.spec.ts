/**
 * Otorisasi & Fitur — the guard on the administrator role, and the audit trail of the matrix.
 *
 * WHAT THIS GUARDS
 *   Found on staging v0.1.3-rc1 while testing the matrix through its API:
 *   1. `PUT /admin/rbac/admin` with an empty feature list answered 200 and every holder of `admin`
 *      was left with no feature at all (`/authz/features` empty). The guard "at least one admin role
 *      keeps Otorisasi" counted `superadmin` and `admin_pusat`, which the API accepts but nobody holds.
 *   2. Changing the matrix, which decides what every role may open, left no row in
 *      `perlengkapan.audit_log`; only `updated_by` of the last editor survived.
 *
 * The test restores what it changes, even when an assertion fails.
 */
import { test, expect } from '@playwright/test';
import { tokenFor, PERLENGKAPAN_API_URL } from './helpers/real-auth';

const API = `${PERLENGKAPAN_API_URL}/api/v1/perlengkapan`;
const ROLE = 'approver_satker';

type PeranMatriks = { role: string; revision: number; features: string[] };
type Fitur = { key: string; admin_only: boolean };

test.describe.configure({ mode: 'serial' });

test.describe('Otorisasi & Fitur — admin guard and audit trail', () => {
  let auth: { Authorization: string };

  test.beforeAll(async ({ request }) => {
    auth = { Authorization: `Bearer ${await tokenFor(request, 'admin')}` };
  });

  const matriks = async (request: import('@playwright/test').APIRequestContext) => {
    const res = await request.get(`${API}/admin/rbac`, { headers: auth });
    expect(res.ok(), await res.text()).toBeTruthy();
    const data = (await res.json()).data as { roles: PeranMatriks[]; features: Fitur[] };
    return { roles: new Map(data.roles.map((r) => [r.role, r])), katalog: data.features };
  };

  test('emptying the admin role is refused and leaves the matrix as it was', async ({ request }) => {
    const sebelum = (await matriks(request)).roles.get('admin')!;
    expect(sebelum.features, 'precondition: admin has Otorisasi').toContain('admin_otorisasi');

    const res = await request.put(`${API}/admin/rbac/admin`, {
      headers: auth,
      data: { features: [], expected_revision: sebelum.revision },
    });
    // A 200 here is the defect: it saved the empty list.
    expect(res.status(), await res.text()).toBe(400);

    const sesudah = (await matriks(request)).roles.get('admin')!;
    expect(sesudah.features).toEqual(sebelum.features);
    expect(sesudah.revision, 'a refused change does not advance the revision').toBe(sebelum.revision);

    const saya = await request.get(`${API}/authz/features`, { headers: auth });
    expect(((await saya.json()).data.features as string[]).length, 'the admin still sees features').toBeGreaterThan(0);
  });

  test('a change to the matrix leaves audit rows saying who changed which role and what was added', async ({ request }) => {
    const { roles, katalog } = await matriks(request);
    const awal = roles.get(ROLE)!;
    const tambah = katalog.find((f) => !f.admin_only && !awal.features.includes(f.key))!.key;
    // `total` is the size of the whole trail for this role; counting the rows of ONE page stops at the page size
    // once a long-lived database (staging keeps every earlier run's rows) holds more than that.
    const entri = async () => {
      const res = await request.get(`${API}/audit?module=admin&resource_id=${ROLE}&per_page=10`, { headers: auth });
      expect(res.ok(), await res.text()).toBeTruthy();
      const body = (await res.json()) as {
        total: number;
        data: Array<{ action_name?: string; actor_role?: string; resource_id?: string; message?: string }>;
      };
      return { total: body.total, baris: body.data };
    };
    const totalSebelum = (await entri()).total;

    try {
      const put = await request.put(`${API}/admin/rbac/${ROLE}`, {
        headers: auth,
        data: { features: [...awal.features, tambah], expected_revision: awal.revision },
      });
      expect(put.ok(), await put.text()).toBeTruthy();

      const sesudah = await entri();
      expect(sesudah.total, 'the change added exactly one row to the trail').toBe(totalSebelum + 1);
      const terbaru = sesudah.baris[0];
      expect(terbaru.action_name).toBe('admin.rbac.update');
      expect(terbaru.resource_id).toBe(ROLE);
      expect(terbaru.actor_role, 'the role the administrator acted with').toBe('admin');
      expect(terbaru.message ?? '').toContain('diubah');
    } finally {
      const sekarang = (await matriks(request)).roles.get(ROLE)!;
      const pulih = await request.put(`${API}/admin/rbac/${ROLE}`, {
        headers: auth,
        data: { features: awal.features, expected_revision: sekarang.revision },
      });
      expect(pulih.ok(), await pulih.text()).toBeTruthy();
    }
    expect((await matriks(request)).roles.get(ROLE)!.features).toEqual(awal.features);
  });
});
