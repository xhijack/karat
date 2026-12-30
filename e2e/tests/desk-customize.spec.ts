// Acceptance 1 M5 (SPEC.md:558, FR-DESK-8, FR-DB-8; docs/m5/plan.md M5-D2 item 1 and section 3.2 S16,
// docs/m5/acceptance.md 2.1 and 5.1): a Custom Field made through Customize Form applies in another process without a
// restart.
// - a. Administrator in process A: `/desk/customize-form`, `doc_type` = KT Customize (a fixture v5 DocType only for
//   this test), adds a Data and an Int field through the form builder (`form_builder/components/AddFieldButton.vue`:
//   the button `.add-new-field-btn button.add-field-btn`, choose the fieldtype in the Autocomplete, fill in the label
//   in the properties panel), clicks Update (`customize_form.js: set_primary_action` -> `run_doc_method`
//   `save_customization`), alert "KT Customize updated" (`customize_form.py: save_customization` ->
//   `frappe.msgprint(..., alert=True)`). Two columns are added through `updatedb`
//   (`custom_field.py: CustomField.on_update`, `mysqlclient.py: updatedb`).
// - b. A new document in process A: the new fields are visible, filled in, saved (`savedocs`), the values stay after a
//   reload.
// - c. user_limited (KT User, DocPerm read/write on KT Customize) in process B (`secondBrowser`: Karat `KARAT_URL_B`,
//   oracle and OE one URL): before a, B has already loaded the KT Customize meta (list view), so the L1 meta of process
//   B is filled; after a, `getdoctype` in B has the new fields within `eventually(2000)` without a restart
//   (`clear_cache(doctype)` -> `client_cache.delete_value`; Karat: channel `<db>|karat:invalidate`, M5-D11 d), then B
//   fills in the new fields and saves, and A sees B's values after a reload.
// - d. Values in the DB: `frappe.client.get_value` (both targets) and `dbQuery` (TARGET=karat); the field types in the
//   meta.
// - e. Negative (always, also on the live oracle because it writes nothing): user_limited opens `/desk/customize-form`:
//   Desk does not know that route as a DocType that may be read, so `getpage customize-form` gives 403 and the dialog
//   "Not permitted" (one allowed 403 console error); `run_doc_method fetch_to_customize` gives 403 PermissionError "No
//   permission for Customize Form" (same shape as the oracle, 16 Dec 2026).
// Live oracle: a-d run DDL, so only in a run with a restore (`requireRestoredRun`, M5-D5 c). Karat and OE always. The
// field labels carry a stamp unique per run, so repeated runs on the same DB (development OE) do not collide. The
// Custom Fields and their columns are not deleted on purpose: deleting a Custom Field does not DROP the column
// (`CustomField.on_trash`), and `schema-noop` (scripts/roundtrip.sh, H-C4) on the Karat E2E DB after the suite proves
// that the columns Karat made equal Frappe's DDL; the schema-aware reset restores the DB after that (M5-D10 f). The KT
// Customize documents of the spec are deleted in afterAll. The form login session is closed even if the test fails
// (K-G1-6, K-G2-2).
import { expect, test, type BrowserContext, type Page, type Response } from "@playwright/test";
import {
  ADMIN,
  allowSocketIo404,
  apiAs,
  closeSession,
  dbQuery,
  eventually,
  login,
  oeWithoutSocketIo,
  requireRestoredRun,
  secondBrowser,
  TARGET,
  USER_LIMITED,
  watchErrors,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;
declare const frappe: any;

const DT = "KT Customize";
const SLUG = "kt-customize";
const stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
// `custom_field.py: CustomField.set_fieldname`: label, spaces -> `_`, prefix `custom_`, lower case.
const DATA_LABEL = `E2E Acc Data ${stamp}`;
const INT_LABEL = `E2E Acc Int ${stamp}`;
const DATA_FN = `custom_e2e_acc_data_${stamp}`;
const INT_FN = `custom_e2e_acc_int_${stamp}`;
const TITLE = `e2e-s16-acc-${stamp}`;
// OE without a socket.io proxy (`E2E_OE_SOCKETIO_PORT`): Desk tries socket.io on the same origin (gunicorn 404); the
// realtime client logs repeated connection errors in the console (same pattern as desk-user-role.spec.ts).
const ALLOW = [
  ...allowSocketIo404(),
  ...(oeWithoutSocketIo() ? [/Error connecting to socket\.io: xhr poll error/] : []),
];

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;
const isRunDocMethod = (r: Response, method: string) =>
  isMethod(r, "run_doc_method") &&
  r.request().method() === "POST" &&
  new URLSearchParams(r.request().postData() ?? "").get("method") === method;
const isSave = (r: Response) => isMethod(r, "frappe.desk.form.save.savedocs") && r.request().method() === "POST";

type DocField = { fieldname?: string; fieldtype?: string; label?: string };

/** DocType fields according to `getdoctype` of the context session (meta merged with Custom Fields). */
async function metaFields(context: BrowserContext): Promise<DocField[]> {
  const res = await context.request.get(
    `/api/method/frappe.desk.form.load.getdoctype?doctype=${encodeURIComponent(DT)}`,
    { headers: { Accept: "application/json" } },
  );
  expect(res.status(), "getdoctype KT Customize").toBe(200);
  const body = (await res.json()) as { docs: { name: string; fields: DocField[] }[] };
  const meta = body.docs.find((d) => d.name === DT);
  if (!meta) throw new Error("getdoctype without the KT Customize meta");
  return meta.fields;
}

/** Adds one field through the Customize Form builder: last add button, fieldtype, label in the properties panel. */
async function addField(page: Page, fieldtype: string, label: string) {
  await page.locator(".add-new-field-btn button.add-field-btn").last().click();
  const search = page.locator(".combo-box-options .search-input:visible");
  await expect(search).toHaveCount(1);
  await search.fill(fieldtype);
  const options = page.locator(".combo-box-options:visible [role=option]");
  await options.filter({ hasText: new RegExp(`^${fieldtype}$`) }).click();
  // The new field is selected automatically (`add_new_field` -> `store.form.selected_field`); the properties panel
  // shows Label.
  await expect
    .poll(() => page.evaluate(() => frappe.form_builder.store.form.selected_field?.fieldtype))
    .toBe(fieldtype);
  const input = page.locator('.sidebar-container .control-data [data-fieldname="label"] input.form-control');
  await expect(input).toHaveCount(1);
  await input.fill(label);
  await expect.poll(() => page.evaluate(() => frappe.form_builder.store.form.selected_field?.label)).toBe(label);
}

/** Opens the form of a document and waits until `cur_frm` holds it. */
async function openDoc(page: Page, name: string) {
  await page.goto(`/desk/${SLUG}/${name}`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(name);
}

/** Saves the open form (Ctrl+S) and returns the document name from the `savedocs` response. */
async function saveForm(page: Page): Promise<string> {
  const saved = page.waitForResponse(isSave);
  await page.keyboard.press("Control+s");
  const res = await saved;
  expect(res.status(), `savedocs ${(await res.text()).slice(0, 300)}`).toBe(200);
  const name = ((await res.json()) as { docs: { name: string }[] }).docs[0]?.name;
  if (!name) throw new Error("savedocs without a document name");
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.__unsaved ?? 0)).toBe(0);
  return name;
}

// Documents created by this spec (deleted in afterAll through the session of Administrator A).
const created: { doc?: string } = {};

test.describe("acceptance 1: Custom Field through Customize Form", () => {
  test.afterEach(async ({ page }) => {
    await closeSession(page).catch((e: unknown) => console.error(`afterEach: ${String(e)}`));
  });

  test("a-d. Administrator on A adds fields, user_limited on B uses them without a restart", { tag: "@M5" }, async ({
    page,
    browser,
  }) => {
    requireRestoredRun("DDL Customize Form (acceptance 1 a-d)");
    test.setTimeout(240_000);
    const errorsA = watchErrors(page, { allow: ALLOW });
    const b = await secondBrowser(browser, USER_LIMITED);
    const errorsB = watchErrors(b.page, { allow: ALLOW });
    try {
      await test.step("c0. B (user_limited) loads the KT Customize meta before the customization", async () => {
        // The list view loads the meta through `getdoctype` (`frappe.model.with_doctype`). The route can have a sidebar
        // module prefix (`/desk/karat-fixtures-v5/kt-customize`), so the URL is not checked here.
        await b.page.goto(`/desk/${SLUG}`);
        await expect(b.page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({
          timeout: 15_000,
        });
        const names = (await metaFields(b.context)).map((f) => f.fieldname);
        expect(names).toContain("title");
        expect(names).not.toContain(DATA_FN);
        expect(names).not.toContain(INT_FN);
      });

      await test.step("a. Customize Form of KT Customize: add a Data and an Int field, Update", async () => {
        await login(page, ADMIN);
        await page.goto("/desk/customize-form");
        await page.waitForFunction(() => cur_frm?.doctype === "Customize Form", null, { timeout: 30_000 });
        const fetched = page.waitForResponse((r) => isRunDocMethod(r, "fetch_to_customize"));
        await page.evaluate((dt) => cur_frm.set_value("doc_type", dt), DT);
        expect((await fetched).status(), "fetch_to_customize").toBe(200);
        await expect(page.locator(".add-new-field-btn button.add-field-btn").last()).toBeVisible({ timeout: 30_000 });

        await addField(page, "Data", DATA_LABEL);
        await addField(page, "Int", INT_LABEL);

        const saved = page.waitForResponse((r) => isRunDocMethod(r, "save_customization"));
        await page.locator(".page-actions .primary-action", { hasText: "Update" }).click();
        const res = await saved;
        expect(res.status(), `save_customization ${(await res.text()).slice(0, 500)}`).toBe(200);
        // `frappe.show_alert` in v16 = a toast with the role `status`.
        await expect(page.getByRole("status").getByText(`${DT} updated`, { exact: true })).toBeVisible();
        // Desk reloads the customization (`clear_locals_and_refresh`): both new fields show in the form builder.
        await expect(page.locator(".form-builder-container").getByText(DATA_LABEL)).toBeVisible({ timeout: 30_000 });
        await expect(page.locator(".form-builder-container").getByText(INT_LABEL)).toBeVisible();
      });

      await test.step("b. new document on A: fill in the new fields, save, reload", async () => {
        await page.goto(`/desk/${SLUG}/new`);
        await expect.poll(() => page.evaluate(() => Boolean(cur_frm?.doc?.__islocal))).toBe(true);
        const dataInput = page.locator(`[data-fieldname="${DATA_FN}"] input`);
        const intInput = page.locator(`[data-fieldname="${INT_FN}"] input`);
        await expect(dataInput).toBeVisible();
        await expect(intInput).toBeVisible();
        await page.locator('[data-fieldname="title"] input').fill(TITLE);
        // `code` is mandatory through the Property Setter of seed v5 (`KT Customize-code-reqd`).
        await page.locator('[data-fieldname="code"] input').fill(`E2E-${stamp}`);
        await dataInput.fill(`value A ${stamp}`);
        await intInput.fill("42");
        await intInput.blur();
        created.doc = await saveForm(page);
        await page.reload();
        await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(created.doc);
        expect(await page.evaluate((f) => cur_frm.doc[f], DATA_FN)).toBe(`value A ${stamp}`);
        expect(await page.evaluate((f) => cur_frm.doc[f], INT_FN)).toBe(42);
        await expect(page.locator(`[data-fieldname="${DATA_FN}"] input`)).toHaveValue(`value A ${stamp}`);
      });

      await test.step("c. B (user_limited) sees the new fields without a restart, fills them in, saves", async () => {
        const name = created.doc ?? "";
        await eventually(
          async () => {
            const fields = await metaFields(b.context);
            const byName = new Map(fields.map((f) => [f.fieldname, f]));
            expect(byName.get(DATA_FN)?.fieldtype).toBe("Data");
            expect(byName.get(INT_FN)?.fieldtype).toBe("Int");
          },
          { timeout: 2000, label: "acceptance1 meta on B after save_customization" },
        );
        await openDoc(b.page, name);
        const dataB = b.page.locator(`[data-fieldname="${DATA_FN}"] input`);
        await expect(dataB).toBeVisible();
        await expect(dataB).toHaveValue(`value A ${stamp}`);
        await expect(b.page.locator(`[data-fieldname="${INT_FN}"] input`)).toHaveValue("42");
        await dataB.fill(`value B ${stamp}`);
        await dataB.blur();
        expect(await saveForm(b.page)).toBe(name);
        await page.reload();
        await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(name);
        await expect(page.locator(`[data-fieldname="${DATA_FN}"] input`)).toHaveValue(`value B ${stamp}`);
      });

      await test.step("d. values stored in the DB and field types in the meta", async () => {
        const name = created.doc ?? "";
        const api = await apiAs(page.context());
        const res = await api.call("frappe.client.get_value", {
          doctype: DT,
          filters: { name },
          fieldname: [DATA_FN, INT_FN],
        });
        expect(res.status()).toBe(200);
        expect((await res.json()).message).toEqual({ [DATA_FN]: `value B ${stamp}`, [INT_FN]: 42 });
        if (TARGET === "karat") {
          expect(dbQuery(`SELECT \`${DATA_FN}\`, \`${INT_FN}\` FROM \`tab${DT}\` WHERE name = '${name}'`)).toEqual([
            [`value B ${stamp}`, "42"],
          ]);
        }
        const cf = await api.call("frappe.client.get_list", {
          doctype: "Custom Field",
          filters: { dt: DT, fieldname: ["in", [DATA_FN, INT_FN]] },
          fields: ["fieldname", "fieldtype", "label"],
          order_by: "fieldname asc",
        });
        expect(cf.status()).toBe(200);
        expect((await cf.json()).message).toEqual([
          { fieldname: DATA_FN, fieldtype: "Data", label: DATA_LABEL },
          { fieldname: INT_FN, fieldtype: "Int", label: INT_LABEL },
        ]);
      });

      expect(errorsA).toEqual([]);
      expect(errorsB).toEqual([]);
    } finally {
      if (created.doc) {
        const api = await apiAs(page.context()).catch(() => undefined);
        await api
          ?.deleteDoc(DT, created.doc)
          .catch((e: unknown) => console.error(`delete ${created.doc}: ${String(e)}`));
      }
      await b.close();
    }
  });

  test("e. user_limited is rejected in Customize Form", { tag: "@M5" }, async ({ page }) => {
    // Desk treats a route without a readable DocType as a Page: one 403 console error from `getpage`.
    const errors = watchErrors(page, { allow: [/getpage\?name=customize-form/, ...ALLOW] });
    await login(page, USER_LIMITED);
    const page403 = page.waitForResponse((r) => isMethod(r, "frappe.desk.desk_page.getpage"));
    await page.goto("/desk/customize-form");
    expect((await page403).status()).toBe(403);
    const dialog = page.locator(".modal.show").filter({ hasText: "Not permitted" });
    await expect(dialog).toBeVisible();
    await expect(dialog).toContainText("No permission for Page");
    await expect(page.locator(".form-builder-container")).toHaveCount(0);
    expect(errors.allowed.filter((e) => e.includes("getpage?name=customize-form"))).toHaveLength(1);

    const api = await apiAs(page.context());
    const res = await api.call("run_doc_method", {
      docs: { doctype: "Customize Form", name: "Customize Form", doc_type: DT },
      method: "fetch_to_customize",
    });
    expect(res.status()).toBe(403);
    const body = (await res.json()) as { exc_type?: string; _error_message?: string };
    expect(body.exc_type).toBe("PermissionError");
    expect(body._error_message).toBe("No permission for Customize Form");
    expect(errors).toEqual([]);
  });
});
