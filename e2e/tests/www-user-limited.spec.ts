// The minimal M4 website for a System User (docs/m4/plan.md S7 W13, www.md 7.4; M4-D7): login through the form, the
// CSRF token after /desk, the user menu of the sidebar "Reload" (`toolbar.js:clear_cache` -> `frappe.sessions.clear`)
// and "Logout" (`desk.js:logout`: a confirmation, then POST `logout`, moves to /login), a new login with `redirect-to`,
// then `/me`. No console errors, no pageerror, no responses >= 500. Opens no workspace (M4-D4 b) and creates no
// documents, so it is safe for the live oracle.
import { expect, test, type Page, type Response } from "@playwright/test";
import { logout, recordMethods } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;

const USR = "user_limited@example.com";
const PWD = process.env.TEST_PASSWORD ?? "Karat#Test1";

/** Console errors, pageerrors, and responses >= 500 (acceptance: zero of all three). */
function watch(page: Page): string[] {
  // G12 audit (plan S16): the methods that the page calls are recorded if E2E_RECORD_METHODS is set (helpers.ts).
  recordMethods(page);
  const errors: string[] = [];
  page.on("console", (m) => m.type() === "error" && errors.push(`console: ${m.text()} (${m.location()?.url ?? ""})`));
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  page.on("response", (r) => {
    if (r.status() < 500) return;
    errors.push(`${r.status()} ${r.url()}`);
    // A piece of the body for diagnosis (title/message of an error page, or the exc_type of the JSON).
    void r
      .text()
      .then((t) => console.log(`response ${r.status()} ${r.url()}: ${t.replace(/\s+/g, " ").slice(0, 600)}`))
      .catch(() => undefined);
  });
  return errors;
}

async function formLogin(page: Page, url: string, expectUrl: RegExp) {
  await page.goto(url);
  await page.fill("#login_email", USR);
  await page.fill("#login_password", PWD);
  await page.click('section.for-login .form-login button[type="submit"]');
  // Matched on the pathname, not the full URL: `/login?redirect-to=/desk/kt-simple` itself already has
  // `/desk/...kt-simple` in its query, so a regex on the full URL passes before the login POST is sent and the `/me`
  // after it opens as Guest (403; a finding of the G3 flake gate, Karat repeat 3).
  await page.waitForURL((u) => expectUrl.test(u.pathname));
}

const isMethod = (r: Response, m: string) => new URL(r.url()).pathname === `/api/method/${m}`;

async function userMenu(page: Page, item: string) {
  await page.locator(".dropdown-navbar-user").first().click();
  await page.getByRole("menuitem", { name: item, exact: true }).click();
}

// The test ends in the second login session (redirect-to); that session is closed in afterEach with a POST logout that
// carries the CSRF token, also after a failed test (K-G2-2: without this every run leaves one tabSessions row of
// user_limited on the live oracle, observed in G2 with --repeat-each=3).
test.afterEach(async ({ page }) => {
  await logout(page);
});

test("user_limited: login, Reload, Logout, login again with redirect-to, /me", { tag: "@M4" }, async ({ page }) => {
  const errors = watch(page);

  await test.step("form login to /desk, CSRF token of 56 hex digits", async () => {
    await formLogin(page, "/login", /\/desk$/);
    await page.waitForLoadState("networkidle");
    expect(await page.evaluate(() => frappe.csrf_token)).toMatch(/^[0-9a-f]{56}$/);
  });

  await test.step("the Reload menu calls frappe.sessions.clear", async () => {
    await page.goto("/desk/kt-simple");
    await page.waitForLoadState("networkidle");
    const cleared = page.waitForResponse((r) => isMethod(r, "frappe.sessions.clear"));
    // After the response, `clear_cache` calls `location.reload(true)`; the body is already compared by the scenario
    // `www/sessions_clear` (the body cannot be read any more after the reload).
    const reloaded = page.waitForEvent("load");
    await userMenu(page, "Reload");
    const res = await cleared;
    expect(res.status()).toBe(200);
    expect(res.request().method()).toBe("POST");
    await reloaded;
    await page.waitForLoadState("networkidle");
  });

  await test.step("the Logout menu with confirmation goes to /login", async () => {
    const out = page.waitForResponse((r) => isMethod(r, "logout") && r.request().method() === "POST");
    await userMenu(page, "Logout");
    await page.locator(".modal:visible").getByRole("button", { name: "Yes" }).click();
    expect((await out).status()).toBe(200);
    await page.waitForURL(/\/login$/);
    const cookies = await page.context().cookies();
    expect(cookies.find((c) => c.name === "sid")?.value).toBe("Guest");
  });

  await test.step("/desk after logout redirects to login", async () => {
    // Through the request of the context (the same cookie jar), not a navigation: the freshly loaded /login page is not
    // disturbed.
    const res = await page.request.get("/desk/kt-simple", { maxRedirects: 0 });
    expect(res.status()).toBe(301);
    expect(res.headers()["location"]).toBe("/login?redirect-to=%2Fdesk%2Fkt-simple");
  });

  await test.step("login again with redirect-to", async () => {
    await formLogin(page, "/login?redirect-to=/desk/kt-simple", /\/desk\/.*kt-simple/);
    await page.waitForLoadState("networkidle");
  });

  await test.step("/me for a System User (new tab, Desk stays open)", async () => {
    const me = await page.context().newPage();
    const meErrors = watch(me);
    const res = await me.goto("/me");
    expect(res?.status()).toBe(200);
    expect(res?.headers()["x-page-name"]).toBe("me");
    await expect(me).toHaveTitle("My Account");
    await me.waitForLoadState("networkidle");
    expect(meErrors).toEqual([]);
    await me.close();
  });

  expect(errors).toEqual([]);
});
