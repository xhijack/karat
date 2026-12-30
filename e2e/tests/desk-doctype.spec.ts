// DocType through Desk (FR-DESK-10; docs/m6/plan.md section 3.2 S9, docs/m6/doctype.md 7.3).
// 1. Administrator creates a custom DocType: DocType list -> "+ Add DocType" (`doctype_list.js: new_doctype_dialog` ->
//    `frappe.client.insert`, the initial fields are one Section Break), adds Data, Int and Link fields in the form
//    builder (`form_builder/components/AddFieldButton.vue`), saves (`frappe.desk.form.save.savedocs`:
//    `DocType.on_update` -> `updatedb`, ALTER TABLE), opens its list through the button "Go to ... List" (new tab),
//    then creates and saves one document.
// 2. A custom Module Def through the form: `ModuleDef.after_insert` creates a Workspace with the same name
//    (`workspace.py: make_module_workspace`) that can be opened at once.
// 3. A System Manager who is not Administrator (`user_sysmgr@example.com`): the same dialog succeeds, but a permission
//    row with the role `All` is rejected with 417 (`doctype.py: validate_permission_for_all_role`) and not saved.
// Karat: process B (`KARAT_URL_B`) opens the new DocType without a restart (Meta epoch and bus, M5-D11). Saving a
// DocType runs DDL (CREATE/ALTER TABLE), so the live oracle only in a run with a restore (`requireRestoredRun`, M5-D5
// c); Karat and OE always. Names carry a stamp unique per run. The DocType is not deleted: deleting a DocType does not
// DROP the table (`delete_doc.py: delete_from_table`), the DB is restored after the suite. The Module Def is deleted in
// afterEach.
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
  secondBrowser,
  TARGET,
  USER_LIMITED,
  watchErrors,
  type User,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;

const stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
/** All test users have the same password (CLAUDE.md "User uji oracle"). */
const USER_SYSMGR: User = { usr: "user_sysmgr@example.com", pwd: USER_LIMITED.pwd };
const MODULE = "Karat Fixtures";

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;
const isSave = (r: Response) => isMethod(r, "frappe.desk.form.save.savedocs") && r.request().method() === "POST";
const slug = (name: string) => name.toLowerCase().replace(/ /g, "-");

/** OE without a socket.io proxy: the realtime client logs repeated connection errors (as in desk-custom-field). */
function watch(page: Page, allow: RegExp[] = []) {
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io: xhr poll error/] : [];
  return watchErrors(page, { allow: [...allow, ...allowSocketIo404(), ...oeSocket] });
}

/**
 * The list of the new DocType is loaded. The v16 router may put in the prefix of the last sidebar workspace
 * (`/desk/kt-sidebar/<slug>`), so only the end of the path is matched (the pattern of desk-timeline.spec.ts, not
 * `waitListLoaded`).
 */
async function listLoaded(page: Page, name: string) {
  await expect(page).toHaveURL(new RegExp(`/${slug(name)}(\\?|/view/list|$)`));
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });
}

/** The "Create New DocType" dialog, until the form of the new DocType is open. */
async function createDocType(page: Page, name: string) {
  // The route of the DocType list is redirected to its module (`/desk/build/doctype`) and already has rows.
  await page.goto("/desk/doctype");
  await expect(page).toHaveURL(/\/desk\/(build\/)?doctype(\?|\/view\/list|$)/);
  await expect(page.locator(".list-row-container:visible").first()).toBeVisible({ timeout: 15_000 });
  await page.locator(".page-actions .primary-action:visible").click();
  const dialog = page.locator(".modal.show").filter({ hasText: "Create New DocType" });
  await expect(dialog).toBeVisible();
  await dialog.locator('.frappe-control[data-fieldname="name"] input').fill(name);
  const link = dialog.locator('.frappe-control[data-fieldname="module"] input');
  await pickLink(dialog.locator('.frappe-control[data-fieldname="module"]'), MODULE);
  await expect(link).toHaveValue(MODULE);
  // Without developer_mode `Custom?` is read only, also for Administrator. The box shows empty although its value is
  // `true` (`default: true`, measured on OE), so the saved value is what is checked.
  await expect(dialog.locator('.frappe-control[data-fieldname="custom"] input[type="checkbox"]')).toBeDisabled();

  const inserted = page.waitForResponse((r) => isMethod(r, "frappe.client.insert"));
  await dialog.getByRole("button", { name: "Create & Continue" }).click();
  const res = await inserted;
  expect(res.status(), `frappe.client.insert ${(await res.text()).slice(0, 500)}`).toBe(200);
  expect(((await res.json()) as { message: { custom: number } }).message.custom).toBe(1);
  await expect
    .poll(() => page.evaluate(() => [cur_frm?.doctype, cur_frm?.doc?.name, Boolean(cur_frm?.doc?.__islocal)]))
    .toEqual(["DocType", name, false]);
  await expect(page.locator(".form-builder-container")).toBeVisible();
}

/**
 * Adds a field `fieldtype` with the label `label` to the first column of the form builder. A new DocType opens an empty
 * tab without a section (a first Section Break without a label is not shown), so a section is created first if there is
 * no column yet.
 */
async function addField(page: Page, fieldtype: string, label: string, options?: string) {
  const builder = page.locator(".form-builder-container");
  const columns = builder.locator(".tab-content.active .column");
  if ((await columns.count()) === 0) {
    await builder.locator(".tab-content.active .empty-tab").getByRole("button", { name: "Add a new section" }).click();
    await expect(columns).toHaveCount(1);
  }
  const fields = columns.first().locator(".column-container .field");
  const before = await fields.count();
  // The last button in the column: `.empty-column` if it is empty, `.add-new-field-btn` below the last field if not.
  await columns.first().locator(".add-field-btn:visible").last().click();
  const list = page.locator(".combo-box-options:visible");
  await list.locator("input.search-input").fill(fieldtype);
  await list.locator(".combo-box-option", { hasText: new RegExp(`^\\s*${fieldtype}\\s*$`) }).click();
  await expect(fields).toHaveCount(before + 1);
  // A new field is selected at once and its label is ready for typing (`Field.vue: onMounted`).
  const field = builder.locator(".column-container .field.selected");
  await expect(field).toHaveCount(1);
  await field.locator("input.input-text").fill(label);
  await field.locator("input.input-text").press("Enter");
  await expect(field.locator(".field-label")).toContainText(label);
  if (options) {
    const control = builder.locator('.sidebar-container [data-fieldname="options"]').first();
    await pickLink(control, options);
    await expect(control.locator("input")).toHaveValue(options);
  }
}

/** Ctrl+S; returns the `savedocs` response. */
async function save(page: Page): Promise<Response> {
  const saved = page.waitForResponse(isSave);
  await page.keyboard.press("Control+s");
  return saved;
}

/**
 * Deleted after the test: a custom module appears in the sidebar of every user (`boot.py: get_module_sidebars`), so
 * later specs (desk-perm-nav) would see it. The module Workspace stays behind on both sides: the sidebar is built from
 * Module Def, and Karat does not delete a Workspace on user request yet (S-DOC-12).
 */
const created: [doctype: string, name: string][] = [];

test.afterEach(async ({ page }) => {
  try {
    const left = created.splice(0);
    if (left.length) {
      const api = await apiAs(page.context());
      for (const [doctype, name] of left) await api.deleteDoc(doctype, name);
    }
  } finally {
    await closeSession(page).catch((e: unknown) => console.error(`afterEach: ${String(e)}`));
  }
});

test("custom DocType through the dialog and form builder, then its document", { tag: "@M6" }, async ({
  page,
  browser,
}) => {
  requireRestoredRun("DocType DDL (DocType form)");
  test.setTimeout(240_000);
  const dt = `E2E DT ${stamp}`;
  let docname = "";
  const errors = watch(page);
  await login(page, ADMIN);

  await test.step("DocType list, Create New DocType dialog", async () => {
    await createDocType(page, dt);
  });

  await test.step("form builder: Data, Int, Link, save", async () => {
    await addField(page, "Data", "Subject");
    await addField(page, "Int", "Quantity");
    await addField(page, "Link", "Reference", "KT Simple");
    const res = await save(page);
    expect(res.status(), `savedocs ${(await res.text()).slice(0, 800)}`).toBe(200);
    const doc = ((await res.json()) as { docs: any[] }).docs[0];
    const got = doc.fields
      .filter((f: any) => !["Section Break", "Column Break", "Tab Break"].includes(f.fieldtype))
      .map((f: any) => [f.fieldname, f.label, f.fieldtype, f.options ?? null]);
    expect(got).toEqual([
      ["subject", "Subject", "Data", null],
      ["quantity", "Quantity", "Int", null],
      ["reference", "Reference", "Link", "KT Simple"],
    ]);
    expect(doc.custom).toBe(1);
    await expect.poll(() => page.evaluate(() => Boolean(cur_frm.doc.__unsaved))).toBe(false);
  });

  await test.step("Go to List, new document, save", async () => {
    const popup = page.waitForEvent("popup");
    await page.locator(".form-inner-toolbar button, .page-actions button", { hasText: `Go to ${dt} List` }).first().click();
    const list = await popup;
    const listErrors = watch(list);
    await listLoaded(list, dt);
    await list.goto(`/desk/${slug(dt)}/new`);
    await expect.poll(() => list.evaluate(() => Boolean(cur_frm?.doc?.__islocal))).toBe(true);
    await list.locator('.frappe-control[data-fieldname="subject"] input').fill("First document");
    await list.locator('.frappe-control[data-fieldname="quantity"] input').fill("7");
    await pickLink(list.locator('.frappe-control[data-fieldname="reference"]'), "kt-simple-seed-1");
    await expect.poll(() => list.evaluate(() => cur_frm.doc.reference)).toBe("kt-simple-seed-1");
    const res = await save(list);
    expect(res.status(), `savedocs ${(await res.text()).slice(0, 800)}`).toBe(200);
    await expect.poll(() => list.evaluate(() => Boolean(cur_frm?.doc?.__islocal))).toBe(false);
    docname = await list.evaluate(() => cur_frm.doc.name as string);
    expect(listErrors).toEqual([]);
    await list.close();

    const api = await apiAs(page.context());
    const rows = await api.call("frappe.client.get_list", {
      doctype: dt,
      fields: ["subject", "quantity", "reference"],
    });
    expect(rows.status()).toBe(200);
    expect((await rows.json()).message).toEqual([
      { subject: "First document", quantity: 7, reference: "kt-simple-seed-1" },
    ]);
  });

  if (TARGET === "karat") {
    await test.step("process B uses the new DocType without a restart", async () => {
      const b = await secondBrowser(browser, ADMIN);
      try {
        await b.page.goto(`/desk/${slug(dt)}`);
        await listLoaded(b.page, dt);
        // Without `in_list_view` fields and a `title_field`, a list row only has the document name; its content is
        // checked in the form.
        await expect(b.page.locator(".list-row-container", { hasText: docname })).toHaveCount(1);
        await b.page.goto(`/desk/${slug(dt)}/${docname}`);
        await expect
          .poll(() =>
            b.page.evaluate(() => {
              const doc = cur_frm?.doc;
              return [doc?.name, doc?.subject, doc?.quantity, doc?.reference];
            }),
          )
          .toEqual([docname, "First document", 7, "kt-simple-seed-1"]);
        await expect(b.page.locator('.frappe-control[data-fieldname="subject"] input')).toHaveValue("First document");
      } finally {
        await b.close();
      }
    });
  }

  expect(errors).toEqual([]);
});

test("a custom Module Def creates the module Workspace", { tag: "@M6" }, async ({ page }) => {
  requireRestoredRun("new Module Def and Workspace");
  test.setTimeout(120_000);
  const module = `E2E Module ${stamp}`;
  const errors = watch(page);
  await login(page, ADMIN);
  await page.goto("/desk/module-def/new");
  await expect
    .poll(() => page.evaluate(() => [cur_frm?.doctype, Boolean(cur_frm?.doc?.__islocal), cur_frm?.doc?.custom]))
    .toEqual(["Module Def", true, 1]);
  await page.locator('.frappe-control[data-fieldname="module_name"] input').fill(module);
  created.push(["Module Def", module]);
  const res = await save(page);
  expect(res.status(), `savedocs ${(await res.text()).slice(0, 800)}`).toBe(200);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(module);

  const api = await apiAs(page.context());
  const ws = await api.call("frappe.client.get_value", {
    doctype: "Workspace",
    filters: { name: module },
    fieldname: ["module", "public", "title"],
  });
  expect(ws.status()).toBe(200);
  expect((await ws.json()).message).toEqual({ module, public: 1, title: module });
  await page.goto(`/desk/${slug(module)}`);
  await expect(page.locator(".layout-main-section .codex-editor, .layout-main-section .editor-js-container").first()).toBeVisible();
  await expect(page).toHaveTitle(new RegExp(module));
  expect(errors).toEqual([]);
});

test("System Manager: the role All on a custom DocType is rejected", { tag: "@M6" }, async ({ page }) => {
  requireRestoredRun("DocType DDL (DocType form)");
  test.setTimeout(120_000);
  const dt = `E2E SM ${stamp}`;
  // The browser logs the 417 response of `savedocs` as a console error; exactly one. The client also prints the `exc`
  // of that response: a traceback on the oracle, `<class>: <message>` on Karat (DEV-1).
  const exc =
    TARGET === "karat"
      ? /^console: frappe\.exceptions\.ValidationError: Row # 2: Non administrator user/
      : /^console: Traceback \(most recent call last\)/;
  const errors = watch(page, [/status of 417/, exc]);
  await login(page, USER_SYSMGR);
  await createDocType(page, dt);

  // The role dropdown uses `role.py: role_query`, which does not offer automatic roles; the server is what enforces it.
  await page.evaluate(() => {
    cur_frm.add_child("permissions", { role: "All", permlevel: 0, read: 1 });
    cur_frm.refresh_field("permissions");
    cur_frm.dirty();
  });
  const res = await save(page);
  expect(res.status()).toBe(417);
  const body = (await res.json()) as { exc_type: string; _server_messages: string };
  expect(body.exc_type).toBe("ValidationError");
  const dialog = page.locator(".modal.show .msgprint");
  await expect(dialog).toContainText("Non administrator user can not set the role All to the custom doctype");
  expect(errors.allowed.filter((e) => e.includes("status of 417")).length).toBe(1);

  const api = await apiAs(page.context());
  const stored = await api.call("frappe.client.get", { doctype: "DocType", name: dt });
  expect(stored.status()).toBe(200);
  const roles = (await stored.json()).message.permissions.map((p: { role: string }) => p.role);
  expect(roles).toEqual(["System Manager"]);
  expect(errors).toEqual([]);
});
