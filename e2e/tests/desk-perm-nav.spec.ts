// M4 navigation acceptance for a user with blocked modules (FR-DESK-2, FR-DESK-6; docs/m4/plan.md S6b N8, fixture v4):
// user_perm2 = KT User with `User.block_modules` Website, its own Custom Sidebar layer of `KT Sidebar`, and its own
// Dock (reordered; the site Dock hides Geo). Upstream: frappe/boot.py:load_desktop_data ->
// desk/doctype/sidebar/sidebar.py:get_module_sidebars (modules from utils/modules.py:get_visible_modules, which drops
// blocked modules) with the Custom Sidebar layers (relabel, hidden, `added` rows) and the Dock per app; Desk
// public/js/frappe/ui/toolbar/search_utils.js (awesomebar item "Open <X> Workspace" from the boot data). Literal
// expectations from the oracle (12 Dec 2026).
//
// Read only: form login, desktop, the KT Simple list (`user_settings.save` to Redis, same as the user_limited spec),
// the menu of the sidebar header without choosing an item, the awesomebar without opening a result, then /logout. It
// opens no workspace at all (System, Users and Website have charts; M4-D4 b).
import { expect, test, type Page } from "@playwright/test";
import { login, logout, TARGET, watchErrors, type User } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;

const USER_PERM2: User = { usr: "user_perm2@example.com", pwd: process.env.E2E_USER_PASSWORD ?? "Karat#Test1" };

// Karat hides the Studio menu, which is not ported, as long as its look is on (DEV-121).
const STUDIO = TARGET === "karat" ? [] : ["Studio"];

/** Awesomebar items without the selection marker `↵`. */
async function awesomebar(page: Page, query: string) {
  const input = page.locator("#navbar-search");
  await input.fill(query);
  const items = page.locator(".awesomplete ul li");
  await expect(items.filter({ hasText: `Search for ${query}` })).toHaveCount(1);
  return (await items.allInnerTexts()).map((t) => t.replace("↵", "").trim());
}

// Step e closes the session through /logout; if the test fails before that, afterEach closes it with a POST logout that
// carries the CSRF token (K-G2-2, review G1 B-9). After /logout the sid cookie = Guest, so afterEach sends nothing.
test.afterEach(async ({ page }) => {
  await logout(page);
});

test("user_perm2: module Website blocked, own sidebar layer and Dock", { tag: "@M4" }, async ({ page }) => {
  // No allowed console errors: no route without permission is opened.
  const errors = watchErrors(page, { allow: [] });

  await test.step("a. boot: Website is not in module_sidebars, Dock of user_perm2", async () => {
    await login(page, USER_PERM2);
    await page.waitForLoadState("networkidle");
    const boot = await page.evaluate(() => ({
      sidebars: Object.keys(frappe.boot.module_sidebars),
      homeShell: frappe.boot.home_shell,
      dock: (frappe.boot.dock.frappe as { title: string; hidden: number }[]).map((d) => [d.title, d.hidden]),
    }));
    expect(boot.sidebars).toEqual([
      "Automation",
      "Build",
      "Contacts",
      "Data",
      "Email",
      "Geo",
      "Integrations",
      "KT Sidebar",
      "Karat Fixtures V4",
      "Karat Fixtures V5",
      "Printing",
      "Private",
      ...STUDIO,
      "Users",
      "Workflow",
    ]);
    expect(boot.homeShell).toBe("Build");
    // The Dock of user_perm2 puts System first; the site Dock hides Geo.
    expect(boot.dock).toEqual([
      ["System", 0],
      ["Build", 0],
      ...STUDIO.map((s) => [s, 0]),
      ["Flow", 0],
      ["Users", 0],
      ["Email", 0],
      ["Data", 0],
      ["Workflow", 0],
      ["Printing", 0],
      ["Integrations", 0],
      ["Contacts", 0],
      ["Automation", 0],
      ["Geo", 1],
    ]);
  });

  await test.step("b. awesomebar: the Website workspace is not offered, Build still is", async () => {
    await page.getByRole("button", { name: /Search/ }).first().click();
    expect(await awesomebar(page, "Website")).toEqual(["Search for Website"]);
    expect(await awesomebar(page, "Build")).toEqual(["Open Build Workspace", "Search for Build"]);
    await page.keyboard.press("Escape");
  });

  await test.step("c. the KT Sidebar on /desk/kt-simple uses the site layer and the user_perm2 layer", async () => {
    await page.goto("/desk/kt-simple");
    await expect(page.locator(".list-row-container, .no-result").first()).toBeVisible();
    const items = page.locator(".body-sidebar .sidebar-items a.item-anchor[href]");
    await expect(items).toHaveCount(10);
    expect((await items.allInnerTexts()).map((t) => t.trim())).toEqual([
      "KT Simple Situs",
      "KT Parent Terbuka",
      "Submittable Saya",
      "KT Link V4",
      "kt4-report-admin",
      "kt4-report-norole",
      "kt4-dashboard",
      "KT4 URL",
      "KT Workspace",
      "KT Owned Export",
    ]);
    expect(await items.evaluateAll((els) => els.map((e) => e.getAttribute("href")))).toEqual([
      "/desk/kt-sidebar/kt-simple",
      "/desk/kt-sidebar/kt-parent/view/list?title=%5B%22like%22%2C%22%25a%25%22%5D",
      "/desk/kt-sidebar/kt-submittable",
      "/desk/kt-sidebar/kt-link-v4",
      "/desk/kt-sidebar/kt-simple/view/report/kt4-report-admin",
      "/desk/kt-sidebar/kt-simple/view/report/kt4-report-norole",
      "/desk/kt-sidebar/dashboard-view/kt4-dashboard",
      "https://example.com/kt4",
      "/desk/kt-sidebar/kt-workspace",
      "/desk/kt-sidebar/kt-owned-export",
    ]);
  });

  await test.step("d. sidebar header menu: modules of the Karat Fixtures app", async () => {
    await page.locator(".body-sidebar .sidebar-header").click();
    await page.getByRole("menuitem", { name: "Modules" }).hover();
    const menus = page.locator("[role=menu]");
    await expect(menus).toHaveCount(2);
    expect((await menus.nth(1).innerText()).split("\n").map((t) => t.trim())).toEqual([
      "KT Sidebar",
      "Karat Fixtures V4",
      "Karat Fixtures V5",
    ]);
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
  });

  await test.step("e. /logout to /login", async () => {
    await page.goto("/logout");
    await page.waitForURL(/\/login/);
  });

  expect(errors).toEqual([]);
});
