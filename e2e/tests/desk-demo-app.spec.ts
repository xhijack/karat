// The sample app `karat_demo` in the unmodified Desk (acceptance 2 M6; docs/m6/plan.md 2.1 item 2, docs/m6/sdk.md
// 7.10): create a project and a task with a child table through the form, `total_hours` from the app controller, the
// workflow action Approve, a Script Report of the app, and an app method through `frappe.call`. Run by
// scripts/demo-parity.sh against Karat (the Rust app) and OE (the Python twin); in other runs the app is not installed
// (`E2E_APP`).
import { expect, test, type Page, type Response } from "@playwright/test";
import { ADMIN, allowSocketIo404, apiAs, closeSession, isLiveOracle, login, pickLink, watchErrors } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;
declare const frappe: any;
declare const format_number: any;

const stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
const PROJECT = `E2E Project ${stamp}`;
const TASK = `E2E Task ${stamp}`;
const REPORT = "Demo Task Summary";

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;
const field = (page: Page, name: string) => page.locator(`.frappe-control[data-fieldname="${name}"]:visible`);

test.skip(process.env.E2E_APP !== "karat_demo", "the example app is not installed (E2E_APP=karat_demo)");

test.beforeAll(() => {
  if (isLiveOracle()) throw new Error("the example app is not installed on the live oracle");
});

test.afterEach(async ({ page }) => {
  await closeSession(page);
});

/** A new form is open, ready to be filled in. */
async function newForm(page: Page, slug: string, doctype: string) {
  await page.goto(`/desk/${slug}/new`);
  await expect.poll(() => page.evaluate(() => [cur_frm?.doctype, Boolean(cur_frm?.doc?.__islocal)])).toEqual([doctype, true]);
}

/** Saves with Ctrl+S and waits until the document is no longer local; returns `cur_frm.doc`. */
async function save(page: Page): Promise<Record<string, any>> {
  const saved = page.waitForResponse((r) => isMethod(r, "frappe.desk.form.save.savedocs"));
  await page.keyboard.press("Control+s");
  const res = await saved;
  expect(res.status(), `savedocs ${(await res.text()).slice(0, 800)}`).toBe(200);
  await expect.poll(() => page.evaluate(() => Boolean(cur_frm.doc.__islocal || cur_frm.doc.__unsaved))).toBe(false);
  return page.evaluate(() => cur_frm.doc);
}

/** Adds one row to the `items` table of the form and fills in its cells. */
async function addItem(page: Page, idx: number, description: string, hours: number) {
  const grid = field(page, "items");
  await grid.locator(".grid-add-row").click();
  const cell = (name: string) => grid.locator(`.grid-row[data-idx="${idx}"] input[data-fieldname="${name}"]`);
  await cell("description").fill(description);
  // Decimal separator according to the `number_format` of the site.
  await cell("hours").fill(await page.evaluate((h) => format_number(h, null, 2), hours));
  await cell("hours").blur();
  await expect.poll(() => page.evaluate((i) => cur_frm.doc.items[i].hours, idx - 1)).toBe(hours);
}

test("example app: form, controller, workflow, report, and method", { tag: "@M6" }, async ({ page }) => {
  test.setTimeout(120_000);
  const errors = watchErrors(page, { allow: allowSocketIo404() });
  await login(page, ADMIN);

  await test.step("Demo Project", async () => {
    await newForm(page, "demo-project", "Demo Project");
    await field(page, "project_name").locator("input").fill(PROJECT);
    const doc = await save(page);
    expect([doc.name, doc.status, doc.task_count]).toEqual([PROJECT, "Open", 0]);
  });

  let task = "";
  await test.step("Demo Task: total hours from the controller", async () => {
    await newForm(page, "demo-task", "Demo Task");
    await field(page, "title").locator("input").fill(TASK);
    await pickLink(field(page, "project"), PROJECT);
    await addItem(page, 1, "Analysis", 1.5);
    await addItem(page, 2, "Testing", 2);
    const doc = await save(page);
    task = doc.name;
    expect([doc.project, doc.total_hours, doc.items.map((i: any) => i.hours)]).toEqual([PROJECT, 3.5, [1.5, 2]]);
    await expect(field(page, "total_hours").locator(".control-value")).toHaveText(/^3[.,]5/);
    // `doc_events` of the app: an Info Comment in the timeline.
    await expect(page.locator(".new-timeline")).toContainText("Total 3.50 hours");
  });

  await test.step("workflow: Approve", async () => {
    await expect.poll(() => page.evaluate(() => cur_frm.doc.workflow_state)).toBe("Pending");
    await page.locator(".actions-btn-group:visible > button").click();
    await expect(page.getByRole("menuitem")).toHaveText(["Approve", "Reject", "Help"]);
    const applied = page.waitForResponse((r) => isMethod(r, "frappe.model.workflow.apply_workflow"));
    await page.getByRole("menuitem", { name: "Approve" }).click();
    expect((await applied).status(), "apply_workflow").toBe(200);
    await expect
      .poll(() => page.evaluate(() => [cur_frm.doc.name, cur_frm.doc.docstatus, cur_frm.doc.workflow_state]))
      .toEqual([task, 1, "Approved"]);
    await expect(page.locator(".title-area .page-indicator-pill:visible")).toHaveText("Approved");
  });

  await test.step("Demo Task Summary report", async () => {
    const run = page.waitForResponse((r) => isMethod(r, "frappe.desk.query_report.run"));
    await page.goto(`/desk/query-report/${encodeURIComponent(REPORT)}?project=${encodeURIComponent(PROJECT)}`);
    const res = await run;
    expect(res.status(), "query_report.run").toBe(200);
    const { result } = (await res.json()).message;
    expect(result[0]).toEqual({ project: PROJECT, status: "Open", tasks: 1, approved: 1, hours: 3.5 });
    expect(result).toHaveLength(2);
    await expect(page.locator(".datatable .dt-scrollable .dt-row-0")).toContainText(PROJECT);
    await expect(page.locator(".datatable .dt-row-totalRow")).toContainText("Total");
    // Filters from the `.js` of the app report.
    expect(await page.evaluate(() => frappe.query_report.get_filter_values())).toEqual({ project: PROJECT });
  });

  await test.step("app method through frappe.call", async () => {
    const message = await page.evaluate(async () => (await frappe.call("karat_demo.api.hello", { name: "Desk" })).message);
    expect(message).toBe("hello Desk");
  });

  const api = await apiAs(page.context());
  const stored = await api.call("frappe.client.get_value", {
    doctype: "Demo Task",
    filters: { name: task },
    fieldname: ["docstatus", "total_hours", "workflow_state"],
  });
  expect((await stored.json()).message).toEqual({ docstatus: 1, total_hours: 3.5, workflow_state: "Approved" });
  expect(errors, "console errors").toEqual([]);
});
