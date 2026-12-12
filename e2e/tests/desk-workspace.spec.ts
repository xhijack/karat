// Navigasi workspace Administrator (FR-DESK-2, FR-DESK-6; docs/m4/plan.md S5b N8). Ekspektasi literal dari oracle
// (rekaman 12 Des 2026, korpus `scripts/record-nav-corpus.sh`):
// - desktop (`frappe.desk.desk_page.getpage?name=desktop`, `home_page` boot = "desktop") berisi satu tile app
//   "Framework" ke `/desk/build` (`boot.home_shell` = "Build");
// - klik tile: route `/desk/build`, `frappe.desk.desktop.get_desktop_page` workspace Build (tanpa chart, jadi tidak
//   ada `dashboard_chart.get` atau Dashboard Settings), sidebar "Build" dengan item `/desk/build/<doctype>`;
// - sidebar: hanya "Home" dan "DocType" terlihat, item lain di seksi yang terlipat (Customization, Scripting, Views,
//   ...); klik "DocType" membuka list (`getdoctype`), membuka seksi lalu klik "Report", dan "Home" kembali ke
//   `/desk/build`.
// Aturan oracle hidup (M4-D4 b): spec ini tidak membuka workspace ber-chart (KT Workspace Charts, System, Users,
// Website) karena widget chart menulis Dashboard Settings dan `last_synced_on`; penjaga counter globalSetup ikut
// memeriksa jumlah Dashboard Settings.
import { expect, test, type Page, type Response } from "@playwright/test";
import { apiAs, login, watchErrors } from "./helpers";

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;

/** Halaman workspace dari query `page` `get_desktop_page`. */
const desktopPageName = (r: Response) => {
  const page = new URL(r.url()).searchParams.get("page");
  return page ? (JSON.parse(page) as { name?: string }).name : undefined;
};

/**
 * Oracle hidup: msgprint realtime dari job agen lain untuk Administrator (mis. "Bulk Operation Failed") bisa
 * membuka dialog kapan saja dan menghalangi klik; tutup dulu sebelum berinteraksi.
 */
async function closeDialogs(page: Page) {
  const modal = page.locator(".modal.show");
  for (let i = 0; i < 3 && (await modal.count()) > 0; i++) {
    await page.keyboard.press("Escape");
    await modal
      .first()
      .waitFor({ state: "hidden", timeout: 2_000 })
      .catch(() => {});
  }
}

/** Item sidebar (termasuk di seksi terlipat): teks dirapikan dan href. */
async function sidebar(page: Page) {
  const items = page.locator(".body-sidebar .sidebar-items a.item-anchor[href]");
  await expect(items.first()).toBeVisible();
  const texts = (await items.evaluateAll((els) => els.map((e) => e.textContent ?? ""))).map((t) => t.trim());
  const hrefs = await items.evaluateAll((els) => els.map((e) => e.getAttribute("href") ?? ""));
  return { items, texts, hrefs };
}

const breadcrumb = (page: Page) => page.getByRole("navigation", { name: "Breadcrumb" });

test.describe("workspace Administrator", () => {
  // Sesi login form Administrator ditutup juga sesudah tes yang gagal (review G1 B-9, K-G1-6). `handler.py:logout`
  // hanya menerima POST (`methods=["POST"]`) dengan token CSRF sesi; lewat `apiAs` supaya status logout ditegaskan 200
  // (`helpers.ts:logout` sejak K-G2-2 juga POST bertoken CSRF, tetapi hanya mencetak status yang bukan 200).
  test.afterEach(async ({ page }, testInfo) => {
    try {
      const res = await (await apiAs(page.context())).call("logout");
      expect(res.status(), "logout").toBe(200);
    } catch (e) {
      // Tes yang sudah gagal (mis. sebelum login selesai) tidak ditutupi galat pembersihan.
      if (testInfo.status === testInfo.expectedStatus) throw e;
    }
  });

  test("tile Framework ke /desk/build, navigasi sidebar Build", { tag: "@M4" }, async ({ page }) => {
    // Tanpa error console yang diizinkan: workspace Build tanpa chart, list DocType dan Report bersih di oracle.
    const errors = watchErrors(page, { allow: [] });
    const methods: string[] = [];
    page.on("request", (r) => {
      const m = /^\/api\/method\/([^/?#]+)/.exec(new URL(r.url()).pathname);
      if (m?.[1]) methods.push(decodeURIComponent(m[1]));
    });

    await test.step("a. desktop: satu tile Framework ke /desk/build", async () => {
      const desktop = page.waitForResponse(
        (r) => isMethod(r, "frappe.desk.desk_page.getpage") && new URL(r.url()).searchParams.get("name") === "desktop",
      );
      await login(page, "admin");
      expect((await desktop).status()).toBe(200);
      await expect(page).toHaveURL(/\/desk\/?$/);
      const tile = page.locator(".desktop-icon a.icon-title", { hasText: "Framework" });
      await expect(tile).toHaveCount(1);
      await expect(tile).toHaveAttribute("href", "/desk/build");
      await expect(page.locator(".desktop-icon a.icon-link")).toHaveAttribute("href", "/desk/build");
    });

    await test.step("b. klik tile: workspace Build lewat get_desktop_page", async () => {
      const build = page.waitForResponse(
        (r) => isMethod(r, "frappe.desk.desktop.get_desktop_page") && desktopPageName(r) === "Build",
      );
      await closeDialogs(page);
      await page.locator(".desktop-icon a.icon-title", { hasText: "Framework" }).click();
      await page.waitForURL(/\/desk\/build$/);
      const res = await build;
      expect(res.status()).toBe(200);
      const body = (await res.json()) as { message: { charts: { items: unknown[] } } };
      expect(body.message.charts.items).toEqual([]);
      await expect(page.locator(".body-sidebar .sidebar-header")).toContainText("Build");
      await expect(breadcrumb(page)).toContainText("Build");
    });

    await test.step("c. sidebar Build sama dengan oracle", async () => {
      const visible = page.locator(".body-sidebar .sidebar-items a.item-anchor[href]:visible");
      await expect(visible).toHaveCount(2);
      expect((await visible.allInnerTexts()).map((t) => t.trim())).toEqual(["Home", "DocType"]);
      const sections = page.locator(".body-sidebar .sidebar-items .section-item > .standard-sidebar-item");
      expect((await sections.allInnerTexts()).map((t) => t.trim())).toEqual(
        expect.arrayContaining(["Customization", "Scripting", "Views", "Desk", "Modules", "Settings"]),
      );
      const { texts, hrefs } = await sidebar(page);
      expect(texts.slice(0, 4)).toEqual(["Home", "DocType", "Customize Form", "DocType Layout"]);
      expect(hrefs.slice(0, 4)).toEqual([
        "/desk/build",
        "/desk/build/doctype",
        "/desk/build/customize-form",
        "/desk/build/doctype-layout",
      ]);
      expect(texts).toEqual(expect.arrayContaining(["Report", "Workspace", "Dashboard Chart", "Notification Log"]));
      expect(hrefs).toEqual(
        expect.arrayContaining(["/desk/build/report", "/desk/build/workspace", "/desk/build/notification-settings"]),
      );
      expect(hrefs.every((h) => h.startsWith("/desk/build"))).toBe(true);
    });

    await test.step("d. item sidebar DocType membuka list, sidebar tetap Build", async () => {
      const meta = page.waitForResponse(
        (r) =>
          isMethod(r, "frappe.desk.form.load.getdoctype") && new URL(r.url()).searchParams.get("doctype") === "DocType",
      );
      await closeDialogs(page);
      const { items } = await sidebar(page);
      await items.filter({ hasText: /^\s*DocType\s*$/ }).first().click();
      await page.waitForURL(/\/desk\/doctype$/);
      expect((await meta).status()).toBe(200);
      await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible();
      await expect(page.locator(".body-sidebar .sidebar-header")).toContainText("Build");
    });

    await test.step("e. buka seksi berisi Report, klik Report, lalu Home kembali ke workspace", async () => {
      await closeDialogs(page);
      const report = page.locator('.body-sidebar .sidebar-items a.item-anchor[href="/desk/build/report"]');
      await expect(report).toBeHidden();
      const name = await report.evaluate((e) => e.closest(".section-item")?.getAttribute("item-name") ?? "");
      expect(name).toBe("Views");
      await page.locator(`.body-sidebar .section-item[item-name="${name}"] > .standard-sidebar-item a.item-anchor`).click();
      await expect(report).toBeVisible();
      await report.click();
      await page.waitForURL(/\/desk\/report$/);
      await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible();
      await closeDialogs(page);
      await page.locator('.body-sidebar .sidebar-items a.item-anchor[href="/desk/build"]').click();
      await page.waitForURL(/\/desk\/build$/);
      await expect(breadcrumb(page)).toContainText("Build");
    });

    // Workspace tanpa chart: widget K-a yang menulis (M4-D4 b) tidak pernah dipanggil.
    expect(methods).not.toContain("frappe.desk.doctype.dashboard_chart.dashboard_chart.get");
    expect(methods).not.toContain("frappe.desk.doctype.dashboard_settings.dashboard_settings.create_dashboard_settings");
    expect(errors).toEqual([]);
  });
});
