// The Custom Field form in Desk (FR-DESK-8; docs/m5/plan.md section 3.2 S16 and section 5.2, docs/m5/customize.md 7.3):
// Administrator creates a new Custom Field at `/desk/custom-field/new` for KT Customize (a fixture v5 DocType only for
// customization tests), and then the field appears in the form of the target DocType at the `insert_after` position.
// - `custom_field.js`: `dt` through a Link control (`set_query`: not Single, not custom, not a core DocType), the `dt`
//   event calls `custom_field.py: get_fields_label` (`type: "QUERY"`) for the Select options of `insert_after`; saved
//   through `frappe.desk.form.save.savedocs` (`CustomField.before_insert`, `validate`, `on_update` -> `updatedb`,
//   `clear_cache(doctype)`).
// - The button "Rename Fieldname" (`custom_field.js: add_rename_field` -> `custom_field.py: rename_fieldname`, W9):
//   `rename_column` (`ALTER TABLE ... CHANGE COLUMN`), `db_set("fieldname")`, `frappe.clear_cache()`; Karat validates
//   the new fieldname before the DDL (DEV-49), the name used here passes on both sides.
// - A new KT Customize form has the field with the new fieldname after `code` (before `qty`).
// Live oracle: saving a Custom Field runs DDL, so only in a run with a restore (`requireRestoredRun`, M5-D5 c). Karat
// and OE always. Label and fieldname carry a stamp unique per run. The Custom Field and its column are not deleted
// (same as desk-customize.spec.ts: deleting a Custom Field does not DROP the column; the DB is restored after the suite
// and `schema-noop` checks the columns that Karat made). The form login session is closed even if the test fails
// (K-G1-6, K-G2-2).
import { expect, test, type Page, type Response } from "@playwright/test";
import {
  ADMIN,
  allowSocketIo404,
  apiAs,
  closeSession,
  dbQuery,
  login,
  oeWithoutSocketIo,
  pickLink,
  requireRestoredRun,
  TARGET,
  watchErrors,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;

const DT = "KT Customize";
const SLUG = "kt-customize";
const stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
const LABEL = `E2E CF Note ${stamp}`;
// `CustomField.set_fieldname`: label, spaces -> `_`, prefix `custom_`, lower case.
const FIELDNAME = `custom_e2e_cf_note_${stamp}`;
const RENAMED = `custom_e2e_cf_renamed_${stamp}`;
const CF_NAME = `${DT}-${FIELDNAME}`;

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;
const isSave = (r: Response) => isMethod(r, "frappe.desk.form.save.savedocs") && r.request().method() === "POST";

test.afterEach(async ({ page }) => {
  await closeSession(page).catch((e: unknown) => console.error(`afterEach: ${String(e)}`));
});

test("new Custom Field through the form, rename fieldname, field on the KT Customize form", { tag: "@M5" }, async ({
  page,
}) => {
  requireRestoredRun("DDL Custom Field (form Custom Field)");
  test.setTimeout(180_000);
  // An upstream bug visible on both targets (same JS assets): `custom_field.js: add_rename_field` calls `frm.reload()`,
  // but the v16 Form only has `reload_doc` (`public/js/frappe/form/form.js`), so after `rename_fieldname` succeeds the
  // pageerror "frm.reload is not a function" appears and the form does not reload itself. OE without a socket.io proxy
  // (`E2E_OE_SOCKETIO_PORT`): Desk tries socket.io on the same origin (gunicorn 404); the realtime client logs repeated
  // connection errors in the console (same pattern as desk-user-role.spec.ts).
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io: xhr poll error/] : [];
  const errors = watchErrors(page, { allow: [/frm\.reload is not a function/, ...allowSocketIo404(), ...oeSocket] });
  await login(page, ADMIN);

  await test.step("new Custom Field form: dt, label, fieldtype, insert_after, save", async () => {
    await page.goto("/desk/custom-field/new");
    await expect
      .poll(() => page.evaluate(() => cur_frm?.doctype === "Custom Field" && Boolean(cur_frm.doc.__islocal)))
      .toBe(true);
    const labels = page.waitForResponse((r) =>
      isMethod(r, "frappe.custom.doctype.custom_field.custom_field.get_fields_label"),
    );
    await pickLink(page.locator('.frappe-control[data-fieldname="dt"]'), DT);
    await expect.poll(() => page.evaluate(() => cur_frm.doc.dt)).toBe(DT);
    expect((await labels).status(), "get_fields_label").toBe(200);
    await page.locator('.frappe-control[data-fieldname="label"] input').fill(LABEL);
    await page.locator('.frappe-control[data-fieldname="fieldtype"] select').selectOption("Data");
    const insertAfter = page.locator('.frappe-control[data-fieldname="insert_after"] select');
    await expect(insertAfter.locator('option[value="code"]')).toHaveCount(1);
    await insertAfter.selectOption("code");
    await expect.poll(() => page.evaluate(() => cur_frm.doc.insert_after)).toBe("code");

    const saved = page.waitForResponse(isSave);
    await page.keyboard.press("Control+s");
    const res = await saved;
    expect(res.status(), `savedocs ${(await res.text()).slice(0, 500)}`).toBe(200);
    const doc = ((await res.json()) as { docs: { name: string; fieldname: string; idx: number }[] }).docs[0];
    expect(doc?.name).toBe(CF_NAME);
    expect(doc?.fieldname).toBe(FIELDNAME);
    // The route can have a sidebar prefix (`/desk/build/custom-field/...`), so the form document is what is checked.
    await expect.poll(() => page.evaluate(() => [cur_frm?.doc?.name, Boolean(cur_frm?.doc?.__islocal)])).toEqual([
      CF_NAME,
      false,
    ]);
  });

  await test.step("Rename Fieldname (rename_fieldname, W9)", async () => {
    const button = page.locator(".form-inner-toolbar button, .page-actions button", { hasText: "Rename Fieldname" });
    await button.first().click();
    const dialog = page.locator(".modal.show").filter({ hasText: "Rename Fieldname" });
    await expect(dialog).toBeVisible();
    const input = dialog.locator('.frappe-control[data-fieldname="fieldname"] input');
    await expect(input).toHaveValue(FIELDNAME);
    await input.fill(RENAMED);
    const renamed = page.waitForResponse((r) =>
      isMethod(r, "frappe.custom.doctype.custom_field.custom_field.rename_fieldname"),
    );
    await dialog.locator(".modal-footer .btn-modal-primary", { hasText: "Rename" }).click();
    const res = await renamed;
    expect(res.status(), `rename_fieldname ${(await res.text()).slice(0, 500)}`).toBe(200);
    await expect(page.getByRole("status").getByText(`Custom field renamed to ${RENAMED} successfully.`)).toBeVisible();
    await expect
      .poll(() => errors.allowed.filter((e) => e.includes("frm.reload is not a function")).length)
      .toBe(1);
    // The form does not reload (the bug above): the user reloads the page.
    await page.reload();
    await expect.poll(() => page.evaluate(() => [cur_frm?.doc?.name, cur_frm?.doc?.fieldname])).toEqual([
      CF_NAME,
      RENAMED,
    ]);
  });

  await test.step("new KT Customize form: field with the new fieldname after code", async () => {
    await page.goto(`/desk/${SLUG}/new`);
    await expect.poll(() => page.evaluate(() => Boolean(cur_frm?.doc?.__islocal))).toBe(true);
    await expect(page.locator(`.frappe-control[data-fieldname="${RENAMED}"] input`)).toBeVisible();
    await expect(page.locator(`.frappe-control[data-fieldname="${FIELDNAME}"]`)).toHaveCount(0);
    const order: string[] = await page.evaluate(() =>
      cur_frm.meta.fields.map((f: { fieldname: string }) => f.fieldname),
    );
    // After `code` and before the next standard field (`qty`); Custom Fields of other runs in the same DB (development
    // OE) may be in between.
    const at = order.indexOf(RENAMED);
    expect(at).toBeGreaterThan(order.indexOf("code"));
    expect(at).toBeLessThan(order.indexOf("qty"));
    await expect(page.locator(`.frappe-control[data-fieldname="${RENAMED}"] .control-label`)).toHaveText(LABEL);
  });

  await test.step("Custom Field is stored with the new fieldname", async () => {
    const api = await apiAs(page.context());
    const res = await api.call("frappe.client.get_value", {
      doctype: "Custom Field",
      filters: { name: CF_NAME },
      fieldname: ["dt", "fieldname", "fieldtype", "label", "insert_after"],
    });
    expect(res.status()).toBe(200);
    expect((await res.json()).message).toEqual({
      dt: DT,
      fieldname: RENAMED,
      fieldtype: "Data",
      label: LABEL,
      insert_after: "code",
    });
    if (TARGET === "karat") {
      // The old column is renamed (CHANGE COLUMN), the new column can be read.
      expect(dbQuery(`SELECT COUNT(\`${RENAMED}\`) FROM \`tab${DT}\``)).toEqual([["0"]]);
    }
  });

  expect(errors).toEqual([]);
});
