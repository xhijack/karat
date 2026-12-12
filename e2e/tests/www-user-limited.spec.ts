// Website minimum M4 untuk System User (docs/m4/plan.md S7 W13, www.md 7.4; M4-D7): login lewat form, token CSRF
// sesudah /desk, menu user sidebar "Reload" (`toolbar.js:clear_cache` -> `frappe.sessions.clear`) dan "Logout"
// (`desk.js:logout`: konfirmasi lalu POST `logout`, pindah ke /login), login ulang dengan `redirect-to`, lalu `/me`.
// Tanpa error console, tanpa pageerror, tanpa respons >= 500. Tidak membuka workspace (M4-D4 b) dan tidak membuat
// dokumen, jadi aman untuk oracle hidup.
import { expect, test, type Page, type Response } from "@playwright/test";
import { logout, recordMethods } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;

const USR = "user_limited@example.com";
const PWD = process.env.TEST_PASSWORD ?? "Karat#Test1";

/** Error console, pageerror, dan respons >= 500 (acceptance: ketiganya nol). */
function watch(page: Page): string[] {
  // Audit G12 (plan S16): method yang dipanggil halaman direkam bila E2E_RECORD_METHODS diisi (helpers.ts).
  recordMethods(page);
  const errors: string[] = [];
  page.on("console", (m) => m.type() === "error" && errors.push(`console: ${m.text()} (${m.location()?.url ?? ""})`));
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  page.on("response", (r) => {
    if (r.status() < 500) return;
    errors.push(`${r.status()} ${r.url()}`);
    // Potongan body untuk diagnosis (judul/pesan halaman error atau exc_type JSON).
    void r
      .text()
      .then((t) => console.log(`respons ${r.status()} ${r.url()}: ${t.replace(/\s+/g, " ").slice(0, 600)}`))
      .catch(() => undefined);
  });
  return errors;
}

async function formLogin(page: Page, url: string, expectUrl: RegExp) {
  await page.goto(url);
  await page.fill("#login_email", USR);
  await page.fill("#login_password", PWD);
  await page.click('section.for-login .form-login button[type="submit"]');
  // Dicocokkan dengan pathname, bukan URL utuh: `/login?redirect-to=/desk/kt-simple` sendiri sudah memuat
  // `/desk/...kt-simple` di query, sehingga regex atas URL utuh lolos sebelum POST login terkirim dan `/me` sesudahnya
  // terbuka sebagai Guest (403; temuan gerbang flake G3, Karat repeat 3).
  await page.waitForURL((u) => expectUrl.test(u.pathname));
}

const isMethod = (r: Response, m: string) => new URL(r.url()).pathname === `/api/method/${m}`;

async function userMenu(page: Page, item: string) {
  await page.locator(".dropdown-navbar-user").first().click();
  await page.getByRole("menuitem", { name: item, exact: true }).click();
}

// Tes berakhir dalam sesi login kedua (redirect-to); sesi itu ditutup di afterEach dengan POST logout bertoken CSRF,
// juga sesudah tes yang gagal (K-G2-2: tanpa ini setiap run meninggalkan satu baris tabSessions user_limited di
// oracle hidup, teramati G2 dengan --repeat-each=3).
test.afterEach(async ({ page }) => {
  await logout(page);
});

test("user_limited: login, Reload, Logout, login ulang dengan redirect-to, /me", { tag: "@M4" }, async ({ page }) => {
  const errors = watch(page);

  await test.step("login form ke /desk, token CSRF 56 hex", async () => {
    await formLogin(page, "/login", /\/desk$/);
    await page.waitForLoadState("networkidle");
    expect(await page.evaluate(() => frappe.csrf_token)).toMatch(/^[0-9a-f]{56}$/);
  });

  await test.step("menu Reload memanggil frappe.sessions.clear", async () => {
    await page.goto("/desk/kt-simple");
    await page.waitForLoadState("networkidle");
    const cleared = page.waitForResponse((r) => isMethod(r, "frappe.sessions.clear"));
    // Sesudah respons, `clear_cache` memanggil `location.reload(true)`; body sudah dibandingkan skenario
    // `www/sessions_clear` (body tidak bisa dibaca lagi sesudah reload).
    const reloaded = page.waitForEvent("load");
    await userMenu(page, "Reload");
    const res = await cleared;
    expect(res.status()).toBe(200);
    expect(res.request().method()).toBe("POST");
    await reloaded;
    await page.waitForLoadState("networkidle");
  });

  await test.step("menu Logout dengan konfirmasi ke /login", async () => {
    const out = page.waitForResponse((r) => isMethod(r, "logout") && r.request().method() === "POST");
    await userMenu(page, "Logout");
    await page.locator(".modal:visible").getByRole("button", { name: "Yes" }).click();
    expect((await out).status()).toBe(200);
    await page.waitForURL(/\/login$/);
    const cookies = await page.context().cookies();
    expect(cookies.find((c) => c.name === "sid")?.value).toBe("Guest");
  });

  await test.step("/desk sesudah logout dialihkan ke login", async () => {
    // Lewat request konteks (cookie jar yang sama), bukan navigasi: halaman /login yang baru dimuat tidak terganggu.
    const res = await page.request.get("/desk/kt-simple", { maxRedirects: 0 });
    expect(res.status()).toBe(301);
    expect(res.headers()["location"]).toBe("/login?redirect-to=%2Fdesk%2Fkt-simple");
  });

  await test.step("login ulang dengan redirect-to", async () => {
    await formLogin(page, "/login?redirect-to=/desk/kt-simple", /\/desk\/.*kt-simple/);
    await page.waitForLoadState("networkidle");
  });

  await test.step("/me untuk System User (tab baru, Desk tetap terbuka)", async () => {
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
