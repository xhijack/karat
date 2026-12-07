// Acceptance M1: login, list KT Simple, buat, simpan, buka lagi, ubah, simpan.
// Asersi memakai respons kontrak (savedocs) dan URL, bukan class CSS indikator yang berubah
// antar rilis Desk.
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

test("slice Desk KT Simple", async ({ page }) => {
  const errors = watchErrors(page);
  await login(page);

  await page.goto("/desk/kt-simple");
  await expect(page.locator(".list-row-container, .no-result").first()).toBeVisible();

  await page.goto("/desk/kt-simple/new");
  // Data uji di oracle hanya KT Simple berjudul research-/e2e- (docs/m1/decisions.md).
  const title = `e2e-${Date.now()}`;
  await page.locator('[data-fieldname="title"] input').fill(title);
  await page.locator('[data-fieldname="qty"] input').fill("3");
  const created = await save(page);
  expect(created.title).toBe(title);
  expect(created.qty).toBe(3);
  // Setelah dokumen baru tersimpan, route berpindah dari /new ke nama dokumen.
  await page.waitForURL(new RegExp(`/kt-simple/${created.name}$`));

  await page.goto(page.url());
  await expect(page.locator('[data-fieldname="title"] input')).toHaveValue(title);
  await page.locator('[data-fieldname="qty"] input').fill("5");
  const updated = await save(page);
  expect(updated.name).toBe(created.name);
  expect(updated.qty).toBe(5);

  expect(errors).toEqual([]);
});
