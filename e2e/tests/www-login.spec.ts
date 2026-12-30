// Stage www of M1 (docs/m1/www.md, gaps.md §5.1 step 4): the page /login and all its assets load without console errors
// and without responses >= 400, then the login helper fills in the form, clicks submit, and moves to /desk. The /desk
// shell itself is tested by the project `desk` (needs boot).
import { expect, test } from "@playwright/test";
import { login, watchErrors } from "./helpers";

test("/login and its assets without errors", async ({ page }) => {
  const errors = watchErrors(page);
  const failed: string[] = [];
  page.on("response", (r) => r.status() >= 400 && failed.push(`${r.status()} ${r.url()}`));
  page.on("requestfailed", (r) => failed.push(`failed ${r.url()} ${r.failure()?.errorText}`));
  await page.goto("/login");
  await expect(page.locator("#login_email")).toBeVisible();
  await expect(page.locator('section.for-login .form-login button[type="submit"]')).toBeVisible();
  await page.waitForLoadState("networkidle");
  expect(errors).toEqual([]);
  expect(failed).toEqual([]);
});

test("the login helper reaches /desk", async ({ page }) => {
  await login(page);
  expect(new URL(page.url()).pathname).toMatch(/^\/desk/);
});
