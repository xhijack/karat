// Generator data ekspektasi E2E dari oracle (docs/m4/plan.md S4, acceptance.md 7.3 butir 1a dan 1c). Dijalankan
// `npm run gen-data` (scripts/gen-data.sh) lewat project Playwright `gen-data`; G1 menjalankannya lagi terhadap
// fixture v4. Hanya membaca: login user uji, /desk (desktop, bukan workspace) dan list /desk/kt-simple.
// Keluaran deterministik (terurut, tanpa stempel waktu) di e2e/tests/data/.
import { writeFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { login, logout, TARGET, USER_LIMITED } from "../tests/helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;

const out = (file: string) => new URL(`../tests/data/${file}`, import.meta.url);

function write(file: string, value: unknown) {
  writeFileSync(out(file), `${JSON.stringify(value, null, 2)}\n`);
}

// Login form ditutup logout bertoken CSRF supaya `npm run gen-data` tidak meninggalkan sesi `user_limited` di oracle
// (handoff-s16.md batas 6; sid tersimpan ter-hash di tabSessions, jadi sesi tertinggal tidak bisa di-logout dari luar).
test.afterEach(async ({ page }) => {
  await logout(page);
});

test("data user_limited dari oracle", async ({ page }) => {
  test.skip(process.env.E2E_GEN_DATA !== "1", "hanya lewat npm run gen-data (E2E_GEN_DATA=1)");
  expect(TARGET, "data ekspektasi selalu diambil dari oracle").toBe("oracle");
  await login(page, USER_LIMITED);
  await page.waitForLoadState("networkidle");
  const canRead = await page.evaluate(() => [...(frappe.boot.user.can_read as string[])].sort());
  write("limited-can-read.json", {
    user: USER_LIMITED.usr,
    source: "oracle frappe.boot.user.can_read (frappe/boot.py get_user), diurutkan",
    count: canRead.length,
    can_read: canRead,
  });

  await page.goto("/desk/kt-simple");
  await expect(page.locator(".list-row-container, .no-result").first()).toBeVisible();
  const items = page.locator(".body-sidebar .sidebar-items a.item-anchor[href]");
  await expect(items.first()).toBeVisible();
  const texts = (await items.allInnerTexts()).map((t) => t.trim());
  write("limited-sidebar.json", {
    user: USER_LIMITED.usr,
    route: "/desk/kt-simple",
    source: "oracle .body-sidebar .sidebar-items a.item-anchor (urutan tampil)",
    items: texts,
  });
});
