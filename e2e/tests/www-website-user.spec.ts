// The minimal M4 website for a Website User (docs/m4/plan.md S7 W13, www.md 3.1, 3.6, 7.4; M4-D7): the form login moves
// to `get_home_page()` = `/me` ("My Account"), `/desk/*` gives 403 NotPermittedPage "Not Permitted" (one 403 resource
// console error for that document also appears on the oracle, pitfall 20, allowed explicitly), `/message`, then
// `/logout` (`logout.html` -> `frappe.logout()` -> POST `logout` -> /login). Safe for the live oracle.
import { expect, test, type Page } from "@playwright/test";
import { closeSession, recordMethods } from "./helpers";

const USR = "user_website@example.com";
const PWD = process.env.TEST_PASSWORD ?? "Karat#Test1";

/** Console errors outside `allow` (RegExp on text + URL), pageerrors, and responses >= 500. */
function watch(page: Page, allow: RegExp[] = []): { errors: string[]; allowed: string[] } {
  // G12 audit (plan S16): the methods that the page calls are recorded if E2E_RECORD_METHODS is set (helpers.ts).
  recordMethods(page);
  const errors: string[] = [];
  const allowed: string[] = [];
  const push = (t: string) => (allow.some((a) => a.test(t)) ? allowed : errors).push(t);
  page.on("console", (m) => m.type() === "error" && push(`console: ${m.text()} (${m.location()?.url ?? ""})`));
  page.on("pageerror", (e) => push(`pageerror: ${e.message}`));
  page.on("response", (r) => r.status() >= 500 && errors.push(`${r.status()} ${r.url()}`));
  return { errors, allowed };
}

// The form login session of user_website is closed also if the test fails before the step that closes it (K-G2-2,
// review G2 E-2). A cleanup error does not hide a test that has already failed.
test.afterEach(async ({ page }, testInfo) => {
  try {
    await closeSession(page);
  } catch (e) {
    if (testInfo.status === testInfo.expectedStatus) throw e;
    console.error(`session cleanup failed: ${String(e)}`);
  }
});

test("user_website: /me, /desk 403, /message, /logout", { tag: "@M4" }, async ({ page }) => {
  const seen = watch(page, [/status of 403 .*\(http[^)]*\/desk\/kt-simple\)$/]);

  await test.step("form login to /me", async () => {
    await page.goto("/login");
    await page.fill("#login_email", USR);
    await page.fill("#login_password", PWD);
    await page.click('section.for-login .form-login button[type="submit"]');
    await page.waitForURL(/\/me$/);
    await expect(page).toHaveTitle("My Account");
    await page.waitForLoadState("networkidle");
  });

  await test.step("/desk/kt-simple 403 Not Permitted", async () => {
    const res = await page.goto("/desk/kt-simple");
    expect(res?.status()).toBe(403);
    expect(res?.headers()["x-page-name"]).toBe("message");
    await expect(page).toHaveTitle("Not Permitted");
    await expect(page.locator("#page-desk")).toHaveCount(1);
    await page.waitForLoadState("networkidle");
    expect(seen.allowed).toHaveLength(1);
  });

  await test.step("/message with a title", async () => {
    const res = await page.goto("/message?title=Hello&message=Content");
    expect(res?.status()).toBe(200);
    await expect(page).toHaveTitle("Hello");
    await expect(page.locator(".page-card-head")).toHaveText("Hello");
  });

  await test.step("/logout to /login as Guest", async () => {
    await page.goto("/logout");
    await page.waitForURL(/\/login$/);
    const cookies = await page.context().cookies();
    expect(cookies.find((c) => c.name === "user_id")?.value).toBe("Guest");
  });

  expect(seen.errors).toEqual([]);
});
