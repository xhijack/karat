// A new site (`bench new-site`, `karat new-site`) up to the first ToDo through the unmodified Desk (FR-DESK-1,
// FR-CLI-2; docs/m6/plan.md section 3.2 S17, docs/m6/newsite.md).
// 1. Administrator logs in and Desk opens the setup wizard (`boot.py: add_home_page`, `sysdefaults.setup_complete` 0).
//    The region slide is filled from the language, time zone and locale of the browser (`setup_wizard.js`), the user
//    slide gets a name, email and password, then "Complete Setup" sends `setup_wizard.setup_complete`. The session
//    moves to the first user (`login_as_first_user`), Desk opens without the wizard, the workspace Build shows, and a
//    ToDo is created through the form and then visible in its list.
// 2. After the setup, Administrator and the first user log in normally: Desk opens without the wizard, and the wizard
//    route leads back to Desk.
// Only for a site whose setup is not complete (`E2E_SITE=fresh`, password through `ADMIN_PASSWORD`). Test 1 completes
// the setup, so the site must be new in every run and the two tests run in order. The live oracle is never used.
import { expect, test, type Page } from "@playwright/test";
import {
  ADMIN,
  allowSocketIo404,
  apiAs,
  closeSession,
  isLiveOracle,
  loggedUser,
  login,
  oeWithoutSocketIo,
  watchErrors,
  type User,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;
declare const frappe: any;

const OWNER: User = { usr: "owner@example.com", pwd: "Karat#Owner1" };
const OWNER_NAME = "Site Owner";
const TODO = "First ToDo on the new site";
const WIZARD = "frappe.desk.page.setup_wizard.setup_wizard";

test.describe.configure({ mode: "serial" });
test.skip(process.env.E2E_SITE !== "fresh", "only for a site whose setup is not complete yet (E2E_SITE=fresh)");
test.use({ locale: "en-US", timezoneId: "Asia/Kolkata" });

test.beforeAll(() => {
  if (isLiveOracle()) throw new Error("the setup wizard is not run on the live oracle");
});

test.afterEach(async ({ page }) => {
  await closeSession(page);
});

/** OE without a socket.io proxy: the realtime client logs repeated connection errors (as in desk-doctype). */
function watch(page: Page) {
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io: xhr poll error/] : [];
  return watchErrors(page, { allow: [...allowSocketIo404(), ...oeSocket] });
}

const field = (page: Page, name: string) =>
  page.locator(`.frappe-control[data-fieldname="${name}"]:visible`).locator("input, select").first();

/** Desk is loaded and is not the wizard. */
async function deskReady(page: Page) {
  await expect(page).not.toHaveURL(/setup-wizard/);
  await expect.poll(() => page.evaluate(() => Boolean(frappe?.boot?.setup_complete))).toBe(true);
}

/** The Build workspace of frappe: title and cards. */
async function openBuild(page: Page) {
  await page.goto("/desk/build");
  await expect(page.locator(".workspace:visible, .layout-main-section:visible").first()).toBeVisible();
  await expect(page.locator(".widget:visible").first()).toBeVisible({ timeout: 15_000 });
}

test("Administrator completes the setup wizard, opens a workspace, and creates a ToDo", { tag: "@M6" }, async ({ page }) => {
  test.setTimeout(180_000);
  const errors = watch(page);
  await login(page, ADMIN);
  await expect(page).toHaveURL(/\/desk\/setup-wizard/, { timeout: 30_000 });
  await page.locator(".setup-intro__start").click();

  // Region slide: filled by `setup_wizard.js` from the browser and `country_info`.
  await expect(field(page, "language")).toHaveValue("English");
  await expect(field(page, "country")).toHaveValue("India");
  await expect(field(page, "timezone")).toHaveValue("Asia/Kolkata");
  await expect(field(page, "currency")).toHaveValue("INR");
  await page.locator(".next-btn:visible").click();

  await field(page, "full_name").fill(OWNER_NAME);
  await field(page, "email").fill(OWNER.usr);
  await field(page, "password").fill(OWNER.pwd);
  const submitted = page.waitForResponse((r) => new URL(r.url()).pathname === `/api/method/${WIZARD}.setup_complete`, {
    timeout: 60_000,
  });
  await page.locator(".complete-btn:visible").click();
  const res = await submitted;
  expect(res.status()).toBe(200);
  expect(((await res.json()) as { message: unknown }).message).toEqual({ status: "ok" });

  // The wizard reloads Desk as the first user.
  await page.waitForURL((u) => !u.pathname.includes("setup-wizard"), { timeout: 60_000 });
  await deskReady(page);
  expect(await loggedUser(page.context())).toBe(OWNER.usr);
  expect(await page.evaluate(() => frappe.boot.user.name)).toBe(OWNER.usr);
  expect(await page.evaluate(() => frappe.boot.sysdefaults.country)).toBe("India");
  await openBuild(page);

  await page.goto("/desk/todo/new");
  await expect(page).toHaveURL(/\/todo\/new-todo-/);
  await page.waitForLoadState("networkidle");
  const editor = page.locator('.frappe-control[data-fieldname="description"]:visible .ql-editor[contenteditable="true"]');
  await editor.click();
  await editor.pressSequentially(TODO);
  // The value of a Text Editor enters the document after a delay (`text_editor.js`: `debounce`).
  await expect.poll(() => page.evaluate(() => String(cur_frm?.doc?.description ?? ""))).toContain(TODO);
  const saved = page.waitForResponse((r) => new URL(r.url()).pathname === "/api/method/frappe.desk.form.save.savedocs");
  await page.locator(".page-actions .primary-action:visible").click();
  expect((await saved).status()).toBe(200);
  await expect.poll(() => page.evaluate(() => Boolean(cur_frm?.doc?.__islocal))).toBe(false);
  const doc = await page.evaluate(() => ({ name: cur_frm.doc.name, owner: cur_frm.doc.owner }));
  expect(doc.owner).toBe(OWNER.usr);

  await page.goto("/desk/todo");
  await expect(page.locator(".list-row-container:visible", { hasText: TODO })).toHaveCount(1, { timeout: 15_000 });
  const api = await apiAs(page.context());
  const list = await api.get(`/api/resource/ToDo/${encodeURIComponent(doc.name)}`);
  expect(list.status()).toBe(200);
  expect(errors).toEqual([]);
});

for (const user of [ADMIN, OWNER]) {
  test(`${user === ADMIN ? "Administrator" : "First user"} logs in after the setup: Desk without the wizard`, { tag: "@M6" }, async ({
    page,
  }) => {
    const errors = watch(page);
    await login(page, user);
    await deskReady(page);
    await openBuild(page);
    // `setup_wizard.js: on_page_load`: the setup is complete, so back to Desk.
    await page.goto("/desk/setup-wizard");
    await deskReady(page);
    expect(await loggedUser(page.context())).toBe(user.usr);
    expect(errors).toEqual([]);
  });
}
