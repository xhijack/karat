// Tahap www M1 (docs/m1/www.md, gaps.md §5.1 langkah 4): halaman /login dan semua asetnya dimuat tanpa
// error console dan tanpa respons >= 400, lalu helper login mengisi form, klik submit, dan pindah ke /desk.
// Shell /desk sendiri diuji project `desk` (butuh boot).
import { expect, test } from "@playwright/test";
import { login, watchErrors } from "./helpers";

test("/login dan asetnya tanpa error", async ({ page }) => {
  const errors = watchErrors(page);
  const failed: string[] = [];
  page.on("response", (r) => r.status() >= 400 && failed.push(`${r.status()} ${r.url()}`));
  page.on("requestfailed", (r) => failed.push(`gagal ${r.url()} ${r.failure()?.errorText}`));
  await page.goto("/login");
  await expect(page.locator("#login_email")).toBeVisible();
  await expect(page.locator('section.for-login .form-login button[type="submit"]')).toBeVisible();
  await page.waitForLoadState("networkidle");
  expect(errors).toEqual([]);
  expect(failed).toEqual([]);
});

test("helper login sampai /desk", async ({ page }) => {
  await login(page);
  expect(new URL(page.url()).pathname).toMatch(/^\/desk/);
});
