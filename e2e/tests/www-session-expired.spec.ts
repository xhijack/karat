// Sesi kedaluwarsa di Desk (docs/m4/plan.md S7 W13, www.md 2.11, 7.4): sesi user_limited dihapus dari luar
// browser (POST `logout` dari konteks request lain dengan sid yang sama), lalu panggilan Desk berikutnya mendapat 401
// `{"session_expired":1}` (`sessions.py:Session.get_session_record`); `request.js:handle_session_expiry` membuka dialog
// "Session Expired", dan menutupnya memanggil `redirect_to_login` ke `/login?redirect-to=<path>`. Error console 401
// untuk panggilan itu juga muncul di oracle (jebakan 20) dan diizinkan eksplisit. Aman untuk oracle hidup.
import { expect, request as pwRequest, test, type Page } from "@playwright/test";
import { closeSession, recordMethods } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;

const USR = "user_limited@example.com";
const PWD = process.env.TEST_PASSWORD ?? "Karat#Test1";

function watch(page: Page, allow: RegExp[] = []): { errors: string[]; allowed: string[] } {
  // Audit G12 (plan S16): method yang dipanggil halaman direkam bila E2E_RECORD_METHODS diisi (helpers.ts).
  recordMethods(page);
  const errors: string[] = [];
  const allowed: string[] = [];
  const push = (t: string) => (allow.some((a) => a.test(t)) ? allowed : errors).push(t);
  page.on("console", (m) => m.type() === "error" && push(`console: ${m.text()} (${m.location()?.url ?? ""})`));
  page.on("pageerror", (e) => push(`pageerror: ${e.message}`));
  page.on("response", (r) => r.status() >= 500 && errors.push(`${r.status()} ${r.url()}`));
  return { errors, allowed };
}

// Sesi login form user_limited ditutup juga bila tes gagal sebelum langkah yang menutupnya (K-G2-2, review G2 E-2).
// Galat pembersihan tidak menutupi tes yang sudah gagal.
test.afterEach(async ({ page }, testInfo) => {
  try {
    await closeSession(page);
  } catch (e) {
    if (testInfo.status === testInfo.expectedStatus) throw e;
    console.error(`pembersihan sesi gagal: ${String(e)}`);
  }
});

test("user_limited: sesi dihapus dari luar, dialog Session Expired, kembali ke login", { tag: "@M4" }, async ({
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

  await test.step("sesi dihapus lewat konteks request lain dengan sid yang sama", async () => {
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

  await test.step("panggilan berikutnya 401 dan dialog Session Expired", async () => {
    const expired = page.waitForResponse((r) => new URL(r.url()).pathname === "/api/method/frappe.auth.get_logged_user");
    await page.evaluate(() => {
      frappe.call({ method: "frappe.auth.get_logged_user" });
    });
    const res = await expired;
    expect(res.status()).toBe(401);
    expect(await res.json()).toEqual({ session_expired: 1, exc_type: "SessionExpired" });
    await expect(page.locator(".modal:visible .modal-title")).toHaveText("Session Expired");
  });

  await test.step("menutup dialog membuka /login?redirect-to=<path>", async () => {
    await page.getByRole("dialog").getByRole("button", { name: "Close" }).click();
    await page.waitForURL(/\/login\?redirect-to=/);
    expect(new URL(page.url()).searchParams.get("redirect-to")).toBe(path);
    await expect(page.locator("#login_email")).toBeVisible();
  });

  expect(seen.allowed.length).toBeLessThanOrEqual(1);
  expect(seen.errors).toEqual([]);
});
