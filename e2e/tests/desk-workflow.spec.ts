// Workflow through Desk (FR-DESK-11 without the evaluator; docs/m6/plan.md section 3.2 S15, docs/m6/workflow.md 7.4).
// 1. Administrator creates a Workflow through the form (`Workflow.on_update`: state Custom Field, `clear_cache`).
// 2. user_limited creates a document: the initial state, there is no Submit, the form is read only because `allow_edit`
//    is not its role (`workflow.js: is_read_only`).
// 3. user_sysmgr uses the Actions menu (`states.js` -> `frappe.model.workflow.apply_workflow`) with a confirmation,
//    then the Cancel button according to `can_cancel_document`, then two documents are approved from the list
//    (`bulk_workflow_approval`).
// 4. The Workflow Builder opens that Workflow.
// Karat: process B (`KARAT_URL_B`) uses the Workflow just created in process A without a restart, and sees it being
// turned off. Saving a Workflow runs DDL (Custom Field) and changes old documents, so never on the live oracle outside
// a run with a restore. The Workflow is deleted in afterEach so that other specs do not use it; its state column stays
// behind.
import { expect, test, type Page, type Response } from "@playwright/test";
import {
  ADMIN,
  allowSocketIo404,
  apiAs,
  closeSession,
  login,
  oeWithoutSocketIo,
  requireRestoredRun,
  secondBrowser,
  TARGET,
  USER_LIMITED,
  watchErrors,
  type User,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;
declare const frappe: any;

const stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
const USER_SYSMGR: User = { usr: "user_sysmgr@example.com", pwd: USER_LIMITED.pwd };
const DT = "KT Sub Hash";
const SLUG = "kt-sub-hash";
const NAME = `E2E Flow ${stamp}`;
/** A new state field in every run, so its Custom Field is always created. */
const FIELD = `flow_${stamp}`;

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;

function watch(page: Page) {
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io: xhr poll error/] : [];
  return watchErrors(page, { allow: [...allowSocketIo404(), ...oeSocket] });
}

/** Ctrl+S; waits for `savedocs` 200. */
async function save(page: Page) {
  const saved = page.waitForResponse((r) => isMethod(r, "frappe.desk.form.save.savedocs"));
  await page.keyboard.press("Control+s");
  const res = await saved;
  expect(res.status(), `savedocs ${(await res.text()).slice(0, 800)}`).toBe(200);
}

/** The form `name` is open with the expected state and docstatus, and its indicator shows that state. */
async function expectState(page: Page, name: string, state: string, docstatus: number) {
  await expect
    .poll(() => page.evaluate((f) => [cur_frm?.doc?.name, cur_frm?.doc?.[f], cur_frm?.doc?.docstatus], FIELD))
    .toEqual([name, state, docstatus]);
  await expect(page.locator(".title-area .page-indicator-pill:visible")).toHaveText(state);
}

/** Opens the Actions menu of this page (form or list), returns its items; the menu sits in `body` (`ui/dropdown`). */
async function openActions(page: Page): Promise<string[]> {
  await page.locator(".page-head:visible .actions-btn-group").getByRole("button", { name: "Actions" }).click();
  const items = page.getByRole("menu").getByRole("menuitem");
  await expect(items.first()).toBeVisible();
  return (await items.allInnerTexts()).map((t) => t.trim());
}

const action = (page: Page, name: string) => page.getByRole("menu").getByRole("menuitem", { name });

async function newDoc(page: Page, title: string): Promise<string> {
  await page.goto(`/desk/${SLUG}/new`);
  await expect.poll(() => page.evaluate(() => [cur_frm?.doctype, Boolean(cur_frm?.doc?.__islocal)])).toEqual([DT, true]);
  await page.locator('.frappe-control[data-fieldname="title"] input').fill(title);
  await save(page);
  await expect.poll(() => page.evaluate(() => Boolean(cur_frm?.doc?.__islocal))).toBe(false);
  return page.evaluate(() => cur_frm.doc.name as string);
}

let created = false;

test.afterEach(async ({ page, browser }) => {
  try {
    if (created) {
      created = false;
      const context = await browser.newContext();
      const admin = await context.newPage();
      await login(admin, ADMIN);
      await (await apiAs(context)).deleteDoc("Workflow", NAME);
      await closeSession(admin);
      await context.close();
    }
  } finally {
    await closeSession(page).catch((e: unknown) => console.error(`afterEach: ${String(e)}`));
  }
});

test("Workflow from the form to bulk approval", { tag: "@M6" }, async ({ page, browser }) => {
  requireRestoredRun("new Workflow (Custom Field, DDL)");
  test.setTimeout(240_000);
  const errors = watch(page);
  const docs: string[] = [];

  await test.step("Administrator creates a Workflow through the form", async () => {
    await login(page, ADMIN);
    await page.goto("/desk/workflow/new");
    await expect
      .poll(() => page.evaluate(() => [cur_frm?.doctype, Boolean(cur_frm?.doc?.__islocal)]))
      .toEqual(["Workflow", true]);
    await page.evaluate(
      async ([workflow_name, document_type, workflow_state_field]) => {
        await cur_frm.set_value({
          workflow_name,
          document_type,
          workflow_state_field,
          is_active: 1,
          enable_action_confirmation: 1,
        });
        cur_frm.clear_table("states");
        cur_frm.clear_table("transitions");
        for (const [state, doc_status] of [["Pending", "0"], ["Approved", "1"], ["Rejected", "0"]]) {
          cur_frm.add_child("states", { state, doc_status, allow_edit: "System Manager" });
        }
        for (const [state, action, next_state] of [
          ["Pending", "Approve", "Approved"],
          ["Pending", "Reject", "Rejected"],
          ["Rejected", "Review", "Pending"],
        ]) {
          cur_frm.add_child("transitions", { state, action, next_state, allowed: "System Manager" });
        }
        cur_frm.refresh_fields(["states", "transitions"]);
      },
      [NAME, DT, FIELD],
    );
    created = true;
    await save(page);
    await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(NAME);
    // `create_custom_field_for_workflow_state` tells about it through msgprint.
    await expect(page.locator(".modal.show .msgprint, .desk-alert").filter({ hasText: FIELD }).first()).toBeVisible();
  });

  await test.step("Workflow Builder opens that Workflow", async () => {
    await page.goto(`/desk/workflow-builder/${encodeURIComponent(NAME)}`);
    await expect(page.locator(".vue-flow__node-state:visible")).toHaveCount(3, { timeout: 15_000 });
    await closeSession(page);
  });

  await test.step("user_limited creates documents, the form is read only", async () => {
    await login(page, USER_LIMITED);
    for (const title of ["one", "two", "three"]) docs.push(await newDoc(page, `${stamp} ${title}`));
    await expectState(page, docs[2], "Pending", 0);
    await expect(page.getByText("This form is not editable due to a Workflow.").first()).toBeVisible();
    await expect(page.locator(".page-head:visible .primary-action:visible", { hasText: "Submit" })).toHaveCount(0);
    await closeSession(page);
  });

  await test.step("user_sysmgr approves from the Actions menu", async () => {
    await login(page, USER_SYSMGR);
    await page.goto(`/desk/${SLUG}/${docs[0]}`);
    await expectState(page, docs[0], "Pending", 0);
    expect(await openActions(page)).toEqual(["Approve", "Reject", "Help"]);
    await action(page, "Approve").click();
    const applied = page.waitForResponse((r) => isMethod(r, "frappe.model.workflow.apply_workflow"));
    const cancellable = page.waitForResponse((r) => isMethod(r, "frappe.model.workflow.can_cancel_document"));
    await page.locator(".modal.show", { hasText: "Are you sure you want to Approve?" }).getByRole("button", { name: "Yes" }).click();
    expect((await applied).status()).toBe(200);
    await expectState(page, docs[0], "Approved", 1);
    // This Workflow has no cancelled state, so the ordinary cancel is still offered.
    expect(((await (await cancellable).json()) as { message: boolean }).message).toBe(true);
    await expect(page.locator(".page-head:visible button:visible", { hasText: /^\s*Cancel\s*$/ })).toHaveCount(1);
  });

  await test.step("two documents are approved from the list", async () => {
    await page.goto(`/desk/${SLUG}`);
    const rows = page.locator(".list-row-container:visible");
    await expect(rows.first()).toBeVisible({ timeout: 15_000 });
    const common = page.waitForResponse((r) => isMethod(r, "frappe.model.workflow.get_common_transition_actions"));
    for (const title of ["two", "three"]) {
      const row = rows.filter({ hasText: `${stamp} ${title}` });
      await expect(row).toHaveCount(1);
      await row.locator(".list-row-checkbox").check();
    }
    expect(((await (await common).json()) as { message: string[] }).message.sort()).toEqual(["Approve", "Reject"]);
    expect(await openActions(page)).toEqual(expect.arrayContaining(["Approve", "Reject"]));
    const bulk = page.waitForResponse((r) => isMethod(r, "frappe.model.workflow.bulk_workflow_approval"));
    await action(page, "Approve").click();
    expect((await bulk).status()).toBe(200);
    const api = await apiAs(page.context());
    const res = await api.call("frappe.client.get_list", {
      doctype: DT,
      fields: ["title", FIELD, "docstatus"],
      filters: { name: ["in", docs] },
      order_by: "creation asc",
    });
    expect((await res.json()).message).toEqual(
      ["one", "two", "three"].map((t) => ({ title: `${stamp} ${t}`, [FIELD]: "Approved", docstatus: 1 })),
    );
  });

  if (TARGET === "karat") {
    await test.step("process B follows the Workflow that is changed in process A", async () => {
      const b = await secondBrowser(browser, ADMIN);
      try {
        await b.page.goto(`/desk/${SLUG}/${docs[1]}`);
        await expectState(b.page, docs[1], "Approved", 1);
        const known = () => b.page.evaluate((dt) => frappe.get_meta(dt).__workflow_docs.map((d: any) => d.name), DT);
        expect(await known()).toEqual([NAME, "Pending", "Approved", "Rejected"]);
        const api = await apiAs(page.context());
        const off = await api.call("frappe.client.set_value", {
          doctype: "Workflow",
          name: NAME,
          fieldname: "is_active",
          value: 0,
        });
        expect(off.status(), (await off.text()).slice(0, 500)).toBe(200);
        const other = await (await apiAs(b.context)).get(`/api/method/frappe.desk.form.load.getdoctype?doctype=${DT}`);
        expect((await other.json()).docs[0].__workflow_docs).toEqual([]);
      } finally {
        await b.close();
      }
    });
  }

  expect(errors).toEqual([]);
});
