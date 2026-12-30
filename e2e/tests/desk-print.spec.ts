// Print view in Desk (FR-DESK-13; docs/m6/plan.md S14): the preview `/desk/print/<DocType>/<name>` with the standard
// format, the paper size from the sidebar, and a custom Print Format made on the site, then the Print button that opens
// `/printview` and calls `window.print` once.
// - `print.js: preview_html` -> `frappe.www.printview.get_html_and_style`, the result goes into the `srcdoc` iframe;
// - `print.js: printit` -> `window.open("/printview?...&trigger_print=1")`. `window.print` is replaced by a counter.
// `/printview` writes an Access Log and a Print Format is created, so the live oracle only in a run with a restore
// (M5-D5 c).
import { expect, test, type Page, type Response } from "@playwright/test";
import {
  ADMIN,
  allowSocketIo404,
  apiAs,
  closeSession,
  login,
  oeWithoutSocketIo,
  pickLink,
  requireRestoredRun,
  watchErrors,
} from "./helpers";

const stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
const FORMAT = `E2E Print ${stamp}`;
const HTML = "/api/method/frappe.www.printview.get_html_and_style";

const preview = (page: Page) => page.frameLocator(".preview-beta-wrapper iframe");
const printed = (page: Page) =>
  page.waitForResponse((r: Response) => new URL(r.url()).pathname === HTML && r.request().method() === "POST");

test.afterEach(async ({ page }) => {
  await closeSession(page).catch((e: unknown) => console.error(`afterEach: ${String(e)}`));
});

test("Print view: standard format, paper size, custom format, Print button", { tag: "@M6" }, async ({ page, context }) => {
  requireRestoredRun("new Print Format and print Access Log");
  test.setTimeout(120_000);
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io: xhr poll error/] : [];
  const errors = watchErrors(page, { allow: [...allowSocketIo404(), ...oeSocket] });
  await context.addInitScript(() => {
    const w = window as unknown as { printCalls: number };
    w.printCalls = 0;
    window.print = () => {
      w.printCalls += 1;
    };
  });
  await login(page, ADMIN);
  const api = await apiAs(context);

  await test.step("custom Print Format", async () => {
    const doc = {
      doctype: "Print Format",
      name: FORMAT,
      doc_type: "KT Types",
      custom_format: 1,
      print_format_type: "Jinja",
      html: '<h1 class="e2e">{{ doc.name }} | {{ doc.title | upper }}</h1>{% for d in doc.items %}<p class="item-idx">{{ d.idx }}</p>{% endfor %}',
      css: ".e2e { color: rgb(1, 2, 3); }",
    };
    const res = await api.call("frappe.client.insert", { doc });
    expect(res.status(), (await res.text()).slice(0, 500)).toBe(200);
  });

  await test.step("preview of the standard format", async () => {
    const first = printed(page);
    await page.goto("/desk/print/KT%20Types/ktt-004");
    expect((await first).status()).toBe(200);
    await expect(preview(page).locator(".print-format .print-heading")).toContainText("ktt-004");
    await expect(preview(page).locator(".print-format .data-field").first()).toBeVisible();
  });

  await test.step("paper size from the sidebar", async () => {
    const next = printed(page);
    await page.locator('.print-page-settings .frappe-control[data-fieldname="pdf_page_size"] select').selectOption("A5");
    const { message } = (await (await next).json()) as { message: { style: string } };
    expect(message.style).toContain("148mm");
  });

  await test.step("preview of the custom format", async () => {
    await pickLink(page.locator('.print-preview-sidebar .frappe-control[data-fieldname="print_format"]'), FORMAT);
    const title = preview(page).locator("h1.e2e");
    await expect(title).toContainText("ktt-004 | ");
    await expect(title).toHaveCSS("color", "rgb(1, 2, 3)");
  });

  await test.step("the Print button opens /printview", async () => {
    const popup = context.waitForEvent("page");
    await page.locator(".page-head .primary-action", { hasText: "Print" }).click();
    const view = await popup;
    await view.waitForLoadState();
    const url = new URL(view.url());
    expect(url.pathname).toBe("/printview");
    expect(url.searchParams.get("format")).toBe(FORMAT);
    await expect(view.locator("h1.e2e")).toContainText("ktt-004 | ");
    expect(await view.evaluate(() => (window as unknown as { printCalls: number }).printCalls)).toBe(1);
    await view.close();
  });

  await api.deleteDoc("Print Format", FORMAT);
  expect(errors, "console errors").toEqual([]);
});
