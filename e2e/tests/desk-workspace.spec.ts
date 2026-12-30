// Workspace navigation of Administrator (FR-DESK-2, FR-DESK-6; docs/m4/plan.md S5b N8). Literal expectations from the
// oracle (recorded 12 Dec 2026, corpus `scripts/record-nav-corpus.sh`):
// - the desktop (`frappe.desk.desk_page.getpage?name=desktop`, boot `home_page` = "desktop") has one app tile
//   "Framework" to `/desk/build` (`boot.home_shell` = "Build");
// - a click on the tile: route `/desk/build`, `frappe.desk.desktop.get_desktop_page` of the workspace Build (no charts,
//   so there is no `dashboard_chart.get` or Dashboard Settings), sidebar "Build" with the items
//   `/desk/build/<doctype>`;
// - the sidebar: only "Home" and "DocType" are visible, the other items are in collapsed sections (Customization,
//   Scripting, Views, ...); a click on "DocType" opens the list (`getdoctype`), opening a section and then clicking
//   "Report", and "Home" goes back to `/desk/build`.
// Live oracle rules (M4-D4 b): this spec opens no workspace with charts (KT Workspace Charts, System, Users,
// Website) because the chart widget writes Dashboard Settings and `last_synced_on`; the globalSetup counter guard also
// checks the number of Dashboard Settings.
import { expect, test, type Page, type Response } from "@playwright/test";
import { apiAs, login, watchErrors } from "./helpers";

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;

/** Workspace page from the `page` query of `get_desktop_page`. */
const desktopPageName = (r: Response) => {
  const page = new URL(r.url()).searchParams.get("page");
  return page ? (JSON.parse(page) as { name?: string }).name : undefined;
};

/**
 * Live oracle: a realtime msgprint from another agent's job for Administrator (e.g. "Bulk Operation Failed") can open a
 * dialog at any time and block clicks; close it before interacting.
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

/** Sidebar items (also in collapsed sections): trimmed text and href. */
async function sidebar(page: Page) {
  const items = page.locator(".body-sidebar .sidebar-items a.item-anchor[href]");
  await expect(items.first()).toBeVisible();
  const texts = (await items.evaluateAll((els) => els.map((e) => e.textContent ?? ""))).map((t) => t.trim());
  const hrefs = await items.evaluateAll((els) => els.map((e) => e.getAttribute("href") ?? ""));
  return { items, texts, hrefs };
}

const breadcrumb = (page: Page) => page.getByRole("navigation", { name: "Breadcrumb" });

test.describe("workspace Administrator", () => {
  // The form login session of Administrator is closed also after a failed test (review G1 B-9, K-G1-6).
  // `handler.py:logout` only accepts POST (`methods=["POST"]`) with the CSRF token of the session; it goes through
  // `apiAs` so that the logout status is asserted to be 200 (`helpers.ts:logout` is also a POST with the CSRF token
  // since K-G2-2, but only prints a status that is not 200).
  test.afterEach(async ({ page }, testInfo) => {
    try {
      const res = await (await apiAs(page.context())).call("logout");
      expect(res.status(), "logout").toBe(200);
    } catch (e) {
      // A test that has already failed (e.g. before the login was complete) is not hidden by a cleanup error.
      if (testInfo.status === testInfo.expectedStatus) throw e;
    }
  });

  test("Framework tile to /desk/build, navigation in the Build sidebar", { tag: "@M4" }, async ({ page }) => {
    // No allowed console errors: the workspace Build without charts and the DocType and Report lists are clean on the
    // oracle.
    const errors = watchErrors(page, { allow: [] });
    const methods: string[] = [];
    page.on("request", (r) => {
      const m = /^\/api\/method\/([^/?#]+)/.exec(new URL(r.url()).pathname);
      if (m?.[1]) methods.push(decodeURIComponent(m[1]));
    });

    await test.step("a. desktop: one Framework tile to /desk/build", async () => {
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

    await test.step("b. click the tile: Build workspace through get_desktop_page", async () => {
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

    await test.step("c. the Build sidebar equals the oracle", async () => {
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

    await test.step("d. the DocType sidebar item opens the list, the sidebar stays Build", async () => {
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

    await test.step("e. open the section with Report, click Report, then Home goes back to the workspace", async () => {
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

    // A workspace without charts: the K-a widgets that write (M4-D4 b) are never called.
    expect(methods).not.toContain("frappe.desk.doctype.dashboard_chart.dashboard_chart.get");
    expect(methods).not.toContain("frappe.desk.doctype.dashboard_settings.dashboard_settings.create_dashboard_settings");
    expect(errors).toEqual([]);
  });
});
