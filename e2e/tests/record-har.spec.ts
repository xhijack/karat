// M0: records a HAR of the flow login, /desk, list, form, save against the oracle.
// Output: e2e/har/desk-flow.har (in .gitignore), then processed by scripts/har-to-contract.py.
import { test } from "@playwright/test";
import { login } from "./helpers";

test("record the Desk flow", async ({ browser }) => {
  const context = await browser.newContext({
    recordHar: { path: "har/desk-flow.har", content: "embed", mode: "full" },
  });
  const page = await context.newPage();
  await login(page);
  await page.goto("/desk");
  await page.waitForLoadState("networkidle");
  await page.goto("/desk/kt-simple");
  await page.waitForLoadState("networkidle");
  await page.goto("/desk/kt-simple/new");
  await page.waitForLoadState("networkidle");
  await page.locator('[data-fieldname="title"] input').fill("e2e-har");
  await page.keyboard.press("Control+s");
  await page.waitForResponse((r) => r.url().includes("savedocs"));
  await page.waitForLoadState("networkidle");
  await page.reload();
  await page.waitForLoadState("networkidle");
  await context.close();
});
