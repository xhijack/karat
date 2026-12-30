// M1 acceptance: login, KT Simple list, create, save, open again, change, save.
// The assertions use the contract responses (savedocs) and the URL, not the CSS class of the indicator, which changes
// between Desk releases.
import { expect, test, type Page } from "@playwright/test";
import { login, watchErrors } from "./helpers";

async function save(page: Page) {
  const saved = page.waitForResponse(
    (r) => r.url().includes("/api/method/frappe.desk.form.save.savedocs") && r.request().method() === "POST",
  );
  await page.keyboard.press("Control+s");
  const res = await saved;
  expect(res.status()).toBe(200);
  return (await res.json()).docs[0] as { name: string; title: string; qty: number };
}

test("Desk slice on KT Simple", async ({ page }) => {
  const errors = watchErrors(page);
  await login(page);

  await page.goto("/desk/kt-simple");
  await expect(page.locator(".list-row-container, .no-result").first()).toBeVisible();

  await page.goto("/desk/kt-simple/new");
  // Test data on the oracle is only KT Simple with titles research-/e2e- (docs/m1/decisions.md).
  const title = `e2e-${Date.now()}`;
  await page.locator('[data-fieldname="title"] input').fill(title);
  await page.locator('[data-fieldname="qty"] input').fill("3");
  const created = await save(page);
  expect(created.title).toBe(title);
  expect(created.qty).toBe(3);
  // After the new document is saved, the route moves from /new to the document name.
  await page.waitForURL(new RegExp(`/kt-simple/${created.name}$`));

  await page.goto(page.url());
  await expect(page.locator('[data-fieldname="title"] input')).toHaveValue(title);
  await page.locator('[data-fieldname="qty"] input').fill("5");
  const updated = await save(page);
  expect(updated.name).toBe(created.name);
  expect(updated.qty).toBe(5);

  expect(errors).toEqual([]);
});
