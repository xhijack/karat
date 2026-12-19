// FR-JOB-2 (M5 S9, M5-D16 a, docs/m5/plan.md bagian 5.2): form dan daftar Error Log.
// - Daftar: `core/doctype/error_log/error_log_list.js` `get_indicator` (`seen` -> "Seen" hijau `seen,=,1`, selain itu
//   "Not Seen" merah `seen,=,0`), `add_fields: ["seen"]`.
// - Form: `ErrorLog.onload` (`error_log.py`: `if not self.seen and not frappe.flags.read_only: self.db_set("seen", 1,
//   update_modified=0); frappe.db.commit()`) lewat `getdoc`; `error_log.js` `refresh`: tombol "Show Similar Errors"
//   (`frappe.set_route("List", "Error Log", {fingerprint})`) dan `render_fingerprint_stats` (GET
//   `get_fingerprint_stats`, kartu Occurrences/First Seen/Last Seen dan linimasa 30 hari).
// Dua Error Log `e2e-<uniq>` ber-fingerprint sama dibuat lewat API Administrator lalu dihapus. Oracle (hidup dan OE):
// Deleted Document hasilnya ikut dihapus (M5-D5 b: Error Log `e2e-` hanya bila dihapus bersama Deleted Document-nya,
// tabel MyISAM). Karat: Deleted Document `Internal` (hapus D-4) dan DB `e2e-karat` dipulihkan tiap run, jadi dibiarkan.
// Nama berkas mengikuti plan bagian 5.2; proyek Playwright yang memuatnya ditambahkan pemilik integrasi (S24) di
// `playwright.config.ts` (proyek `desk` hanya `desk-*.spec.ts`).
import { expect, test, type Page } from "@playwright/test";
import { TARGET, allowSocketIo404, apiAs, login, logout, oeWithoutSocketIo, watchErrors, type Api } from "./helpers";

test.afterEach(async ({ page }) => {
  await logout(page);
});

async function insertErrorLog(api: Api, method: string, fingerprint: string): Promise<string> {
  const res = await api.call("frappe.client.insert", {
    doc: { doctype: "Error Log", method, error: `isi ${method}`, fingerprint },
  });
  expect(res.status(), await res.text()).toBe(200);
  const body = (await res.json()) as { message: { name: string } };
  return body.message.name;
}

/**
 * Daftar Error Log selesai dimuat. Desk v16 menulis ulang rute ke `/desk/system/error-log` (prefiks workspace modul),
 * jadi `waitListLoaded` (`/desk/<slug>`) tidak dipakai; yang ditunggu baris (`.list-row-container`) atau keadaan kosong.
 */
async function waitErrorLogList(page: Page) {
  await expect(page).toHaveURL(/\/desk\/(system\/)?error-log(\?|\/view\/list|$)/);
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });
}

/** Hapus Error Log lalu (oracle) Deleted Document-nya; 404 = sudah hilang. */
async function cleanup(api: Api, names: string[]) {
  for (const n of names) await api.deleteDoc("Error Log", n);
  if (TARGET === "karat" || names.length === 0) return;
  const filters = JSON.stringify([
    ["deleted_doctype", "=", "Error Log"],
    ["deleted_name", "in", names],
  ]);
  const res = await api.get(
    `/api/resource/Deleted Document?filters=${encodeURIComponent(filters)}&fields=${encodeURIComponent('["name"]')}`,
  );
  expect(res.status()).toBe(200);
  const rows = ((await res.json()) as { data: { name: string }[] }).data;
  for (const r of rows) await api.deleteDoc("Deleted Document", r.name);
}

test("Error Log: Not Seen lalu Seen, Show Similar Errors, panel statistik", { tag: "@M5" }, async ({ page, context }) => {
  // OE (`E2E_TARGET_KIND=oe`) tanpa proksi socket.io (`E2E_OE_SOCKETIO_PORT`, helpers.ts routeOeSocketIo): socket.io OE
  // berjalan di port terpisah (tanpa nginx), jadi klien realtime Desk gagal menyambung; artefak OE, bukan perilaku
  // target. Oracle hidup, Karat, dan OE berproksi tidak diberi kelonggaran ini.
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io/] : [];
  const errors = watchErrors(page, { allow: [...allowSocketIo404(), ...oeSocket] });
  await login(page);
  const api = await apiAs(context);
  const uniq = `e2e-${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}-els`;
  const fingerprint = `${uniq}-fp`;
  const names: string[] = [];
  try {
    names.push(await insertErrorLog(api, `${uniq}-a`, fingerprint));
    names.push(await insertErrorLog(api, `${uniq}-b`, fingerprint));

    // Daftar difilter fingerprint: keduanya "Not Seen".
    await page.goto(`/desk/error-log?fingerprint=${encodeURIComponent(fingerprint)}`);
    await waitErrorLogList(page);
    const row = (suffix: string) => page.locator(".list-row-container", { hasText: `${uniq}-${suffix}` });
    // Indikator `frappe.ui.badge.html` (`list_view.js:get_indicator_html`) dengan `data-filter` dari `get_indicator`;
    // baris merender badge dua kali (kolom subjek dan kolom status), keduanya sama.
    const indicator = (suffix: string) => row(suffix).locator('.filterable[data-filter^="seen,"]:visible').first();
    await expect(indicator("a")).toHaveText("Not Seen");
    await expect(indicator("b")).toHaveText("Not Seen");

    // Form Error Log a: onload menandai seen; panel statistik fingerprint (2 kejadian).
    await page.goto(`/desk/error-log/${names[0]}`);
    const stats = page.locator(".fingerprint-stats");
    await expect(stats).toBeVisible({ timeout: 15_000 });
    const card = stats.locator(".fingerprint-stat-card").filter({ hasText: "Occurrences" });
    await expect(card.locator(".fingerprint-stat-value")).toHaveText("2");
    await expect(stats.locator(".fingerprint-stat-label", { hasText: "First Seen" })).toBeVisible();
    await expect(stats.locator(".fingerprint-stat-label", { hasText: "Last Seen" })).toBeVisible();
    await expect(stats.locator(".fingerprint-timeline")).toBeVisible();

    // "Show Similar Errors": daftar ber-filter fingerprint, a kini "Seen", b tetap "Not Seen".
    await page.getByRole("button", { name: "Show Similar Errors" }).click();
    await waitErrorLogList(page);
    // Hanya dua Error Log ber-fingerprint ini (wadah baris lain di halaman, mis. placeholder, tidak memuat `uniq`).
    await expect(page.locator(".list-row-container:visible", { hasText: uniq })).toHaveCount(2);
    await expect(indicator("a")).toHaveText("Seen");
    await expect(indicator("b")).toHaveText("Not Seen");
    expect(errors).toEqual([]);
  } finally {
    await cleanup(api, names);
  }
});
