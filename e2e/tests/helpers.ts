import { expect, type Page } from "@playwright/test";

export const ADMIN = { usr: "Administrator", pwd: process.env.ADMIN_PASSWORD ?? "admin" };

/** Kumpulkan error console dan respons 5xx; acceptance M1 menuntut keduanya nol. */
export function watchErrors(page: Page) {
  const errors: string[] = [];
  page.on("console", (m) => m.type() === "error" && errors.push(`console: ${m.text()}`));
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  page.on("response", (r) => r.status() >= 500 && errors.push(`${r.status()} ${r.url()}`));
  return errors;
}

export async function login(page: Page, { usr, pwd } = ADMIN) {
  await page.goto("/login");
  await page.fill("#login_email", usr);
  await page.fill("#login_password", pwd);
  // v16: tombol submit form login adalah `button.es-button[type=submit]` (frappe/www/login.html),
  // tidak ada lagi `.btn-login`.
  await page.click('section.for-login .form-login button[type="submit"]');
  await page.waitForURL(/\/desk/);
  await expect(page.locator("body")).toBeVisible();
}
