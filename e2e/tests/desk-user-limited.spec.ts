// Acceptance 1 M4 (docs/m4/acceptance.md 7.3 butir 1 langkah a-i, koreksi gaps C7/C8; plan S4, integrasi S16): Desk
// sebagai user_limited (role KT User). Ekspektasi literal dari oracle v4 (fixture-hash 32b8cad38f699454); daftar
// panjang dibangkitkan `npm run gen-data` ke tests/data/ (S16 membangkitkan ulang 12 Des 2026 dari oracle hidup, baca
// saja: isinya sama dengan G1).
//
// Aturan oracle hidup (M4-D4 b, c): DocType submittable lewat E2E_SUBMITTABLE, bawaan `KT Sub Hash` sejak fixture v4
// (G1; nama hash, tidak menggeser seri; v3: `KT Ref Doc`). `KT Submittable` (seri KTS-) hanya di CI atau jendela
// gerbang. Tes a-h tidak membuka workspace; tes i membuka workspace System ber-chart (menulis Dashboard Settings
// `create_dashboard_settings` dan `last_synced_on` lewat `update_last_synced_on`, `utils/dashboard.py:cache_source`)
// dan hanya berjalan di run berpemulihan: TARGET=karat (scripts/e2e-karat.sh memulihkan DB-nya) atau TARGET=oracle
// dengan CI=1 (scripts/ci.sh e2e-oracle dan jendela gerbang G4, oracle dipulihkan sesudahnya). Dokumen spec dihapus di
// afterAll lewat API key user_limited, tanpa sesi baru (urutan: dokumen KT Ref Doc yang dibuat spec, File, lalu dokumen
// submittable yang di-cancel dulu bila masih submitted, `delete_doc.py:check_permission_and_not_submitted`; jebakan 6).
// Sesi login form ditutup di afterEach (K-G1-6, review G1 B-9).
//
// Daftar izin error console (watchErrors `allow`) eksplisit per tes: a-d tepat satu 403 `getpage?name=error-log`
// (acceptance.md 2.1, router Desk memperlakukan DocType tanpa izin sebagai Page); e-h dan i kosong.
import { readFileSync } from "node:fs";
import { expect, test, type Page, type Response } from "@playwright/test";
import { apiToken, baseUrlFor, login, logout, TARGET, USER_LIMITED, watchErrors } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;
declare const cur_frm: any;

const SUB = process.env.E2E_SUBMITTABLE ?? "KT Sub Hash";
// M4-D4 b: workspace ber-chart hanya di run yang memulihkan DB target sesudahnya (lihat komentar berkas).
const RESTORED_RUN = TARGET === "karat" || process.env.CI === "1";
const LINKER = "KT Ref Doc"; // Link `ref_sub` -> KT Submittable (fixture v3)
const slug = (doctype: string) => doctype.toLowerCase().replace(/ /g, "-");

function data<T>(file: string): T {
  return JSON.parse(readFileSync(new URL(`./data/${file}`, import.meta.url), "utf8")) as T;
}

// Dokumen yang dibuat spec ini, dihapus berurutan di afterAll.
const created: { linker?: string; file?: string; sub?: string } = {};

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;

/** Parameter request Frappe dari query string atau body form (GET maupun QUERY/POST). */
function formParam(r: Response, name: string): string | null {
  const q = new URL(r.url()).searchParams.get(name);
  if (q !== null) return q;
  const body = r.request().postData();
  return body ? new URLSearchParams(body).get(name) : null;
}

/** Nama workspace dari query `page` `get_desktop_page`. */
function desktopPageName(r: Response): string | undefined {
  const p = formParam(r, "page");
  return p ? (JSON.parse(p) as { name?: string }).name : undefined;
}

async function save(page: Page, action = "Save") {
  const saved = page.waitForResponse(
    (r) => isMethod(r, "frappe.desk.form.save.savedocs") && r.request().method() === "POST",
  );
  await page.keyboard.press("Control+s");
  const res = await saved;
  expect(res.status(), `savedocs ${action}`).toBe(200);
  return (await res.json()).docs[0] as { name: string; title: string; docstatus: number };
}

async function docstatus(page: Page) {
  return page.evaluate(() => cur_frm?.doc?.docstatus);
}

/**
 * Item awesomebar tanpa penanda pilihan `↵`. `anchor` = item yang ditunggu sebelum daftar dibaca (bawaan
 * `Search for <query>`). Fixture v5 (G1 M5) menambah empat DocType KT yang terbaca user_limited, sehingga opsi
 * "KT" berskor fuzzy di atas 100 melebihi `maxItems: 99` Awesomplete dan `Search for KT` (index 100) tidak lagi
 * tampil di oracle (frappe/public/js/frappe/ui/toolbar/awesome_bar.js: setup_event_listeners `maxItems`, `sort`;
 * make_global_search `index: 100`; search_utils.js: get_doctypes `index: score + order`).
 */
async function awesomebar(page: Page, query: string, anchor = `Search for ${query}`) {
  const input = page.locator("#navbar-search");
  await input.fill(query);
  const items = page.locator(".awesomplete ul li");
  await expect(items.filter({ hasText: anchor })).toHaveCount(1);
  return (await items.allInnerTexts()).map((t) => t.replace("↵", "").trim());
}

test.describe("user_limited", () => {
  // K-G1-6 (review G1 B-9): setiap tes login lewat form; sesinya ditutup walau tes gagal.
  test.afterEach(async ({ page }) => {
    await logout(page);
  });

  test("a-d: boot, awesomebar, sidebar, route tanpa izin", { tag: "@M4" }, async ({ page }) => {
    const errors = watchErrors(page, { allow: [/status of 403 .*getpage\?name=error-log/] });

    await test.step("a. login, desktop tanpa ikon app, can_read sama dengan oracle", async () => {
      const desktop = page.waitForResponse(
        (r) => isMethod(r, "frappe.desk.desk_page.getpage") && new URL(r.url()).searchParams.get("name") === "desktop",
      );
      await login(page, USER_LIMITED);
      expect((await desktop).status()).toBe(200);
      await page.waitForLoadState("networkidle");
      await expect(page.locator(".desktop-icon")).toHaveCount(0);
      const expected = data<{ can_read: string[] }>("limited-can-read.json");
      const canRead = await page.evaluate(() => [...(frappe.boot.user.can_read as string[])].sort());
      expect(canRead).toEqual(expected.can_read);
    });

    await test.step("b. awesomebar mengikuti can_read/can_create", async () => {
      await page.getByRole("button", { name: /Search/ }).first().click();
      const kt = await awesomebar(page, "KT", "KT Simple List");
      expect(kt).toEqual(expect.arrayContaining(["KT Simple List", "New KT Simple", "KT Ref Doc List"]));
      for (const q of ["Error Log", "DocType", "Role", "System Settings"]) {
        const items = await awesomebar(page, q);
        expect(items, q).toContain(`Search for ${q}`);
        expect(items, q).not.toContain(`${q} List`);
        expect(items, q).not.toContain(`${q} Report`);
        expect(items, q).not.toContain(`New ${q}`);
      }
      const file = await awesomebar(page, "File");
      expect(file).toEqual(expect.arrayContaining(["File List", "New File"]));
      await page.keyboard.press("Escape");
    });

    await test.step("c. sidebar /desk/kt-simple sama dengan oracle, tanpa baris 'more not shown'", async () => {
      await page.goto("/desk/kt-simple");
      await expect(page.locator(".list-row-container, .no-result").first()).toBeVisible();
      const expected = data<{ items: string[] }>("limited-sidebar.json");
      const items = page.locator(".body-sidebar .sidebar-items a.item-anchor[href]");
      await expect(items).toHaveCount(expected.items.length);
      expect((await items.allInnerTexts()).map((t) => t.trim())).toEqual(expected.items);
      await expect(page.locator(".body-sidebar")).not.toContainText("not shown");
    });

    await test.step("d. /desk/error-log: getpage 403, dialog, tepat satu error console 403", async () => {
      const getpage = page.waitForResponse(
        (r) => isMethod(r, "frappe.desk.desk_page.getpage") && new URL(r.url()).searchParams.get("name") === "error-log",
      );
      await page.goto("/desk/error-log");
      const res = await getpage;
      expect(res.status()).toBe(403);
      expect((await res.json()).exc_type).toBe("PermissionError");
      await expect(page.locator(".modal.show").filter({ hasText: "No permission for Page" })).toBeVisible();
      await expect.poll(() => errors.allowed.length).toBe(1);
    });

    expect(errors).toEqual([]);
    expect(errors.allowed).toHaveLength(1);
  });

  test("e-h: submittable, lampiran privat, Link, submit, cancel", { tag: "@M4" }, async ({ page, playwright }) => {
    // Tanpa error console yang diizinkan: alur submittable, lampiran, Link, submit, dan cancel bersih di oracle.
    const errors = watchErrors(page, { allow: [] });
    const uniq = `${Date.now()}`;
    const title = `e2e-${uniq}`;
    let sub = "";
    await login(page, USER_LIMITED);

    await test.step(`e. buat ${SUB} dan unggah lampiran privat`, async () => {
      await page.goto(`/desk/${slug(SUB)}/new`);
      await page.locator('[data-fieldname="title"] input').fill(title);
      const amount = page.locator('[data-fieldname="amount"] input');
      if ((await amount.count()) > 0) await amount.fill("7");
      const doc = await save(page);
      sub = doc.name;
      created.sub = sub;
      expect(doc.title).toBe(title);
      await page.waitForURL(new RegExp(`/${slug(SUB)}/${sub}$`));

      await page.locator(".add-attachment-btn").click();
      const uploader = page.locator(".modal.show .file-uploader");
      await expect(uploader).toBeVisible();
      const fileName = `e2e-${uniq}.txt`;
      await uploader.locator('input[type="file"]').setInputFiles({
        name: fileName,
        mimeType: "text/plain",
        buffer: Buffer.from(`e2e ${uniq} lampiran privat\n`),
      });
      const uploaded = page.waitForResponse((r) => isMethod(r, "upload_file") && r.request().method() === "POST");
      await page.locator(".modal.show").getByRole("button", { name: "Upload", exact: true }).click();
      const res = await uploaded;
      expect(res.status()).toBe(200);
      const file = (await res.json()).message as { name: string; file_url: string; is_private: number };
      created.file = file.name;
      expect(file.is_private).toBe(1);
      expect(file.file_url).toBe(`/private/files/${fileName}`);
      await expect(page.locator(".attachment-row").filter({ hasText: fileName })).toBeVisible();

      const own = await page.request.get(file.file_url);
      expect(own.status()).toBe(200);
      expect(await own.text()).toBe(`e2e ${uniq} lampiran privat\n`);
      const guest = await playwright.request.newContext({ baseURL: baseUrlFor() });
      try {
        expect((await guest.get(file.file_url)).status()).toBe(403);
      } finally {
        await guest.dispose();
      }
    });

    await test.step("f. submit lewat dialog konfirmasi", async () => {
      await page.getByRole("button", { name: "Submit", exact: true }).click();
      const dialog = page.locator(".modal.show").filter({ hasText: "Permanently Submit" });
      await expect(dialog).toBeVisible();
      const submitted = page.waitForResponse(
        (r) => isMethod(r, "frappe.desk.form.save.savedocs") && r.request().method() === "POST",
      );
      await dialog.locator(".btn-modal-primary").click();
      expect((await submitted).status()).toBe(200);
      await expect.poll(() => docstatus(page)).toBe(1);
    });

    await test.step(`g. ${LINKER} baru: Link ref_sub lewat dropdown, validate_link_and_fetch, simpan draf`, async () => {
      // Seri KTS- hanya boleh bertambah di CI (M4-D4 c): tanpa KT Submittable baru, pilih KTS seed yang submitted.
      const pick = SUB === "KT Submittable" ? sub : "KTS-00004";
      const query = SUB === "KT Submittable" ? sub : "KTS-0000";
      await page.goto(`/desk/${slug(LINKER)}/new`);
      await page.locator('[data-fieldname="title"] input').fill(`${title}-link`);
      const input = page.locator('input[data-fieldname="ref_sub"]');
      await input.click();
      await input.pressSequentially(query, { delay: 30 });
      const option = page.locator(`div[data-fieldname="ref_sub"] [role="option"] p[title="${pick}"]`);
      await expect(option).toBeVisible();
      const validated = page.waitForResponse((r) => isMethod(r, "frappe.client.validate_link_and_fetch"));
      await option.click();
      const res = await validated;
      expect(res.status()).toBe(200);
      expect((await res.json()).message.name).toBe(pick);
      await expect(input).toHaveValue(pick);
      const doc = await save(page);
      created.linker = doc.name;
      expect(doc.docstatus).toBe(0);
    });

    await test.step(`h. cancel ${SUB}: get_submitted_linked_docs kosong, dialog, docstatus 2`, async () => {
      await page.goto(`/desk/${slug(SUB)}/${sub}`);
      await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(sub);
      await expect.poll(() => docstatus(page)).toBe(1);
      const linked = page.waitForResponse((r) => isMethod(r, "frappe.desk.form.linked_with.get_submitted_linked_docs"));
      await page.getByRole("button", { name: "Cancel", exact: true }).click();
      const lr = await linked;
      expect(lr.status()).toBe(200);
      expect((await lr.json()).message.docs).toEqual([]);
      const dialog = page.locator(".modal.show").filter({ hasText: "Permanently Cancel" });
      await expect(dialog).toBeVisible();
      const cancelled = page.waitForResponse((r) => isMethod(r, "frappe.desk.form.save.cancel"));
      await dialog.locator(".btn-modal-primary").click();
      expect((await cancelled).status()).toBe(200);
      await expect.poll(() => docstatus(page)).toBe(2);
    });

    expect(errors).toEqual([]);
  });

  test("i: workspace System ber-chart (run berpemulihan)", { tag: "@M4" }, async ({ page }) => {
    test.skip(!RESTORED_RUN, "M4-D4 b: workspace System menulis Dashboard Settings; hanya TARGET=karat atau CI=1");
    // Tanpa error console yang diizinkan: chart Notification Log tersaring `for_user` (badan `{}`) tetap dirender.
    const errors = watchErrors(page, { allow: [] });
    const charts: { chart: string; status: number }[] = [];
    page.on("response", (r) => {
      if (!isMethod(r, "frappe.desk.doctype.dashboard_chart.dashboard_chart.get")) return;
      charts.push({ chart: formParam(r, "chart_name") ?? "", status: r.status() });
    });
    await login(page, USER_LIMITED);
    await page.waitForLoadState("networkidle");

    await test.step("get_desktop_page System hanya menyisakan chart yang DocType-nya terbaca", async () => {
      const ws = page.waitForResponse(
        (r) => isMethod(r, "frappe.desk.desktop.get_desktop_page") && desktopPageName(r) === "System",
      );
      const chart = page.waitForResponse(
        (r) =>
          isMethod(r, "frappe.desk.doctype.dashboard_chart.dashboard_chart.get") &&
          formParam(r, "chart_name") === "Notifications By Type",
      );
      await page.goto("/desk/system");
      const res = await ws;
      expect(res.status()).toBe(200);
      const body = (await res.json()) as { message: { charts: { items: { chart_name: string }[] } } };
      // `desk/desktop.py:get_desktop_page` -> `Workspace.get_charts`: hanya chart atas DocType yang terbaca user
      // (Notification Log); "Background Job Activity" (Scheduled Job Type) dibuang.
      expect(body.message.charts.items.map((c) => c.chart_name)).toEqual(["Notifications By Type"]);
      expect((await chart).status()).toBe(200);
    });

    await test.step("widget chart dirender tanpa 5xx dan tanpa error console", async () => {
      await expect(page.locator(".widget.dashboard-widget-box").filter({ hasText: "Notifications By Type" })).toBeVisible();
      await page.waitForLoadState("networkidle");
      expect(charts.length).toBeGreaterThan(0);
      expect(charts.every((c) => c.chart === "Notifications By Type" && c.status === 200)).toBe(true);
    });

    expect(errors).toEqual([]);
  });

  test.afterAll(async () => {
    if (!created.linker && !created.file && !created.sub) return;
    const api = await apiToken(USER_LIMITED);
    try {
      if (created.linker) await api.deleteDoc(LINKER, created.linker);
      if (created.file) await api.deleteDoc("File", created.file);
      if (created.sub) await api.cancelAndDelete(SUB, created.sub);
    } finally {
      await api.dispose();
    }
  });
});
