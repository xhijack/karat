// Website minimum M4 untuk Website User (docs/m4/plan.md S7 W13, www.md 3.1, 3.6, 7.4; M4-D7): login form pindah ke
// `get_home_page()` = `/me` ("My Account"), `/desk/*` 403 NotPermittedPage "Not Permitted" (satu error console
// resource 403 untuk dokumen itu juga muncul di oracle, jebakan 20, diizinkan eksplisit), `/message`, lalu
// `/logout` (`logout.html` -> `frappe.logout()` -> POST `logout` -> /login). Aman untuk oracle hidup.
import { expect, test, type Page } from "@playwright/test";
import { closeSession, recordMethods } from "./helpers";

const USR = "user_website@example.com";
const PWD = process.env.TEST_PASSWORD ?? "Karat#Test1";

/** Error console di luar `allow` (RegExp atas teks + URL), pageerror, dan respons >= 500. */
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

// Sesi login form user_website ditutup juga bila tes gagal sebelum langkah yang menutupnya (K-G2-2, review G2 E-2).
// Galat pembersihan tidak menutupi tes yang sudah gagal.
test.afterEach(async ({ page }, testInfo) => {
  try {
    await closeSession(page);
  } catch (e) {
    if (testInfo.status === testInfo.expectedStatus) throw e;
    console.error(`pembersihan sesi gagal: ${String(e)}`);
  }
});

test("user_website: /me, /desk 403, /message, /logout", { tag: "@M4" }, async ({ page }) => {
  const seen = watch(page, [/status of 403 .*\(http[^)]*\/desk\/kt-simple\)$/]);

  await test.step("login form ke /me", async () => {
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

  await test.step("/message dengan judul", async () => {
    const res = await page.goto("/message?title=Halo&message=Isi");
    expect(res?.status()).toBe(200);
    await expect(page).toHaveTitle("Halo");
    await expect(page.locator(".page-card-head")).toHaveText("Halo");
  });

  await test.step("/logout ke /login sebagai Guest", async () => {
    await page.goto("/logout");
    await page.waitForURL(/\/login$/);
    const cookies = await page.context().cookies();
    expect(cookies.find((c) => c.name === "user_id")?.value).toBe("Guest");
  });

  expect(seen.errors).toEqual([]);
});
