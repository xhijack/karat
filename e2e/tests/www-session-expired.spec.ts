// Expired session in Desk (docs/m4/plan.md S7 W13, www.md 2.11, 7.4): the session of user_limited is deleted from
// outside the browser (POST `logout` from another request context with the same sid), then the next Desk call gets 401
// `{"session_expired":1}` (`sessions.py:Session.get_session_record`); `request.js:handle_session_expiry` opens the
// dialog "Session Expired", and closing it calls `redirect_to_login` to `/login?redirect-to=<path>`. The 401 console
// error for that call also appears on the oracle (pitfall 20) and is allowed explicitly. Safe for the live oracle.
import { expect, request as pwRequest, test, type Page } from "@playwright/test";
import { closeSession, recordMethods } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;

const USR = "user_limited@example.com";
const PWD = process.env.TEST_PASSWORD ?? "Karat#Test1";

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

// The form login session of user_limited is closed also if the test fails before the step that closes it (K-G2-2,
// review G2 E-2). A cleanup error does not hide a test that has already failed.
test.afterEach(async ({ page }, testInfo) => {
  try {
    await closeSession(page);
  } catch (e) {
    if (testInfo.status === testInfo.expectedStatus) throw e;
    console.error(`session cleanup failed: ${String(e)}`);
  }
});

test("user_limited: session deleted from outside, Session Expired dialog, back to login", { tag: "@M4" }, async ({
  page,
  baseURL,
}) => {
  const seen = watch(page, [/status of 401 .*frappe\.auth\.get_logged_user/]);

  await page.goto("/login");
  await page.fill("#login_email", USR);
  await page.fill("#login_password", PWD);
  await page.click('section.for-login .form-login button[type="submit"]');
  await page.waitForURL(/\/desk$/);
  await page.goto("/desk/kt-simple");
  await page.waitForLoadState("networkidle");
  const path = new URL(page.url()).pathname;

  await test.step("the session is deleted through another request context with the same sid", async () => {
    const sid = (await page.context().cookies()).find((c) => c.name === "sid")?.value;
    expect(sid).toMatch(/^[0-9a-f]{20,}$/);
    const csrf: string = await page.evaluate(() => frappe.csrf_token);
    const other = await pwRequest.newContext({
      baseURL,
      extraHTTPHeaders: { Cookie: `sid=${sid}`, "X-Frappe-CSRF-Token": csrf, Accept: "application/json" },
    });
    const res = await other.post("/api/method/logout");
    expect(res.status()).toBe(200);
    await other.dispose();
  });

  await test.step("the next call gets 401 and the Session Expired dialog", async () => {
    const expired = page.waitForResponse((r) => new URL(r.url()).pathname === "/api/method/frappe.auth.get_logged_user");
    await page.evaluate(() => {
      frappe.call({ method: "frappe.auth.get_logged_user" });
    });
    const res = await expired;
    expect(res.status()).toBe(401);
    expect(await res.json()).toEqual({ session_expired: 1, exc_type: "SessionExpired" });
    await expect(page.locator(".modal:visible .modal-title")).toHaveText("Session Expired");
  });

  await test.step("closing the dialog opens /login?redirect-to=<path>", async () => {
    await page.getByRole("dialog").getByRole("button", { name: "Close" }).click();
    await page.waitForURL(/\/login\?redirect-to=/);
    expect(new URL(page.url()).searchParams.get("redirect-to")).toBe(path);
    await expect(page.locator("#login_email")).toBeVisible();
  });

  expect(seen.allowed.length).toBeLessThanOrEqual(1);
  expect(seen.errors).toEqual([]);
});
