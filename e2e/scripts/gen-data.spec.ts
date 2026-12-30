// Generator of the E2E expected data from the oracle (docs/m4/plan.md S4, acceptance.md 7.3 items 1a and 1c). Run by
// `npm run gen-data` (scripts/gen-data.sh) through the Playwright project `gen-data`; G1 runs it again against
// fixture v4. Read only: login of the test user, /desk (desktop, not a workspace) and the list /desk/kt-simple.
// Deterministic output (sorted, no time stamp) in e2e/tests/data/.
import { writeFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { login, logout, TARGET, USER_LIMITED } from "../tests/helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;

const out = (file: string) => new URL(`../tests/data/${file}`, import.meta.url);

function write(file: string, value: unknown) {
  writeFileSync(out(file), `${JSON.stringify(value, null, 2)}\n`);
}

// The form login is closed with a logout that carries the CSRF token, so that `npm run gen-data` leaves no
// `user_limited` session on the oracle (handoff-s16.md limit 6; the sid is stored hashed in tabSessions, so a leftover
// session cannot be logged out from outside).
test.afterEach(async ({ page }) => {
  await logout(page);
});

test("user_limited data from the oracle", async ({ page }) => {
  test.skip(process.env.E2E_GEN_DATA !== "1", "only through npm run gen-data (E2E_GEN_DATA=1)");
  expect(TARGET, "expected data always comes from the oracle").toBe("oracle");
  await login(page, USER_LIMITED);
  await page.waitForLoadState("networkidle");
  const canRead = await page.evaluate(() => [...(frappe.boot.user.can_read as string[])].sort());
  write("limited-can-read.json", {
    user: USER_LIMITED.usr,
    source: "oracle frappe.boot.user.can_read (frappe/boot.py get_user), sorted",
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
    source: "oracle .body-sidebar .sidebar-items a.item-anchor (display order)",
    items: texts,
  });
});
