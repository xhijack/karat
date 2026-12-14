// Acceptance navigasi M4 untuk user dengan modul ter-block (FR-DESK-2, FR-DESK-6; docs/m4/plan.md S6b N8, fixture
// v4): user_perm2 = KT User dengan `User.block_modules` Website, layer Custom Sidebar `KT Sidebar` sendiri, dan Dock
// sendiri (urutan ulang; Dock situs menyembunyikan Geo).
// Upstream: frappe/boot.py:load_desktop_data -> desk/doctype/sidebar/sidebar.py:get_module_sidebars (modul dari
// utils/modules.py:get_visible_modules, yang membuang modul ter-block) beserta lapisan Custom Sidebar (relabel,
// hidden, baris `added`) dan Dock per app; Desk public/js/frappe/ui/toolbar/search_utils.js (item awesomebar
// "Open <X> Workspace" dari data boot). Ekspektasi literal dari oracle (12 Des 2026).
//
// Hanya membaca: login form, desktop, list KT Simple (`user_settings.save` ke Redis, sama dengan spec user_limited),
// menu header sidebar tanpa memilih item, awesomebar tanpa membuka hasil, lalu /logout. Tidak membuka workspace mana
// pun (System, Users, dan Website ber-chart; M4-D4 b).
import { expect, test, type Page } from "@playwright/test";
import { login, logout, watchErrors, type User } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;

const USER_PERM2: User = { usr: "user_perm2@example.com", pwd: process.env.E2E_USER_PASSWORD ?? "Karat#Test1" };

/** Item awesomebar tanpa penanda pilihan `↵`. */
async function awesomebar(page: Page, query: string) {
  const input = page.locator("#navbar-search");
  await input.fill(query);
  const items = page.locator(".awesomplete ul li");
  await expect(items.filter({ hasText: `Search for ${query}` })).toHaveCount(1);
  return (await items.allInnerTexts()).map((t) => t.replace("↵", "").trim());
}

// Langkah e menutup sesi lewat /logout; bila tes gagal sebelumnya, afterEach menutupnya dengan POST logout bertoken
// CSRF (K-G2-2, review G1 B-9). Sesudah /logout cookie sid = Guest, jadi afterEach tidak mengirim apa pun.
test.afterEach(async ({ page }) => {
  await logout(page);
});

test("user_perm2: modul Website ter-block, layer sidebar dan Dock sendiri", { tag: "@M4" }, async ({ page }) => {
  // Tanpa error console yang diizinkan: tidak ada route tanpa izin yang dibuka.
  const errors = watchErrors(page, { allow: [] });

  await test.step("a. boot: Website tidak ada di module_sidebars, Dock user_perm2", async () => {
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
      "Studio",
      "Users",
      "Workflow",
    ]);
    expect(boot.homeShell).toBe("Build");
    // Dock user_perm2 menaruh System di depan; Dock situs menyembunyikan Geo.
    expect(boot.dock).toEqual([
      ["System", 0],
      ["Build", 0],
      ["Studio", 0],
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

  await test.step("b. awesomebar: workspace Website tidak ditawarkan, Build tetap", async () => {
    await page.getByRole("button", { name: /Search/ }).first().click();
    expect(await awesomebar(page, "Website")).toEqual(["Search for Website"]);
    expect(await awesomebar(page, "Build")).toEqual(["Open Build Workspace", "Search for Build"]);
    await page.keyboard.press("Escape");
  });

  await test.step("c. sidebar KT Sidebar di /desk/kt-simple memakai layer situs dan layer user_perm2", async () => {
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

  await test.step("d. menu header sidebar: modul app Karat Fixtures", async () => {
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

  await test.step("e. /logout ke /login", async () => {
    await page.goto("/logout");
    await page.waitForURL(/\/login/);
  });

  expect(errors).toEqual([]);
});
