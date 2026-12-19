// Acceptance 1 M5 (SPEC.md:558, FR-DESK-8, FR-DB-8; docs/m5/plan.md M5-D2 butir 1 dan bagian 3.2 S16,
// docs/m5/acceptance.md 2.1 dan 5.1): Custom Field lewat Customize Form berlaku tanpa restart di proses lain.
// - a. Administrator di proses A: `/desk/customize-form`, `doc_type` = KT Customize (DocType fixture v5 khusus uji ini),
//   tambah field Data dan Int lewat form builder (`form_builder/components/AddFieldButton.vue`: tombol
//   `.add-new-field-btn button.add-field-btn`, pilih fieldtype di Autocomplete, isi label di panel properti), klik
//   Update (`customize_form.js: set_primary_action` -> `run_doc_method` `save_customization`), alert
//   "KT Customize updated" (`customize_form.py: save_customization` -> `frappe.msgprint(..., alert=True)`). Dua kolom
//   ditambah lewat `updatedb` (`custom_field.py: CustomField.on_update`, `mysqlclient.py: updatedb`).
// - b. Dokumen baru di proses A: field baru terlihat, diisi, disimpan (`savedocs`), nilainya tetap sesudah reload.
// - c. user_limited (KT User, DocPerm read/write KT Customize) di proses B (`secondBrowser`: Karat `KARAT_URL_B`, oracle
//   dan OE satu URL): sebelum a, B sudah memuat meta KT Customize (list view), jadi L1 meta proses B terisi; sesudah a
//   `getdoctype` di B memuat field baru dalam `eventually(2000)` tanpa restart (`clear_cache(doctype)` ->
//   `client_cache.delete_value`; Karat: kanal `<db>|karat:invalidate`, M5-D11 d), lalu B mengisi field baru dan
//   menyimpan, dan A melihat nilai B sesudah reload.
// - d. Nilai di DB: `frappe.client.get_value` (kedua target) dan `dbQuery` (TARGET=karat); tipe field di meta.
// - e. Negatif (selalu, juga oracle hidup karena tidak menulis): user_limited membuka `/desk/customize-form`: Desk
//   tidak mengenal rute itu sebagai DocType yang boleh dibaca, jadi `getpage customize-form` 403 dan dialog
//   "Not permitted" (satu galat console 403 yang diizinkan); `run_doc_method fetch_to_customize` 403 PermissionError
//   "No permission for Customize Form" (bentuk sama dengan oracle, 16 Des 2026).
// Oracle hidup: a-d menjalankan DDL, jadi hanya di run berpemulihan (`requireRestoredRun`, M5-D5 c). Karat dan OE
// selalu. Label field memuat cap unik per run, sehingga run berulang di DB yang sama (OE pengembangan) tidak bentrok.
// Custom Field dan kolomnya sengaja tidak dihapus: hapus Custom Field tidak men-DROP kolom (`CustomField.on_trash`), dan
// `schema-noop` (scripts/roundtrip.sh, H-C4) atas DB E2E Karat sesudah suite membuktikan kolom buatan Karat sama
// dengan DDL Frappe; DB dipulihkan reset sadar-skema sesudahnya (M5-D10 f). Dokumen KT Customize milik spec dihapus di
// afterAll. Sesi login form ditutup walau tes gagal (K-G1-6, K-G2-2).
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
// `custom_field.py: CustomField.set_fieldname`: label, spasi -> `_`, awalan `custom_`, huruf kecil.
const DATA_LABEL = `E2E Acc Data ${stamp}`;
const INT_LABEL = `E2E Acc Int ${stamp}`;
const DATA_FN = `custom_e2e_acc_data_${stamp}`;
const INT_FN = `custom_e2e_acc_int_${stamp}`;
const TITLE = `e2e-s16-acc-${stamp}`;
// OE tanpa proksi socket.io (`E2E_OE_SOCKETIO_PORT`): Desk mencoba socket.io satu origin (gunicorn 404); klien realtime
// mencatat galat koneksi berulang di console (pola sama dengan desk-user-role.spec.ts).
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

/** Field DocType menurut `getdoctype` sesi konteks (meta gabungan dengan Custom Field). */
async function metaFields(context: BrowserContext): Promise<DocField[]> {
  const res = await context.request.get(
    `/api/method/frappe.desk.form.load.getdoctype?doctype=${encodeURIComponent(DT)}`,
    { headers: { Accept: "application/json" } },
  );
  expect(res.status(), "getdoctype KT Customize").toBe(200);
  const body = (await res.json()) as { docs: { name: string; fields: DocField[] }[] };
  const meta = body.docs.find((d) => d.name === DT);
  if (!meta) throw new Error("getdoctype tanpa meta KT Customize");
  return meta.fields;
}

/** Tambah satu field lewat form builder Customize Form: tombol tambah terakhir, fieldtype, label di panel properti. */
async function addField(page: Page, fieldtype: string, label: string) {
  await page.locator(".add-new-field-btn button.add-field-btn").last().click();
  const search = page.locator(".combo-box-options .search-input:visible");
  await expect(search).toHaveCount(1);
  await search.fill(fieldtype);
  const options = page.locator(".combo-box-options:visible [role=option]");
  await options.filter({ hasText: new RegExp(`^${fieldtype}$`) }).click();
  // Field baru otomatis terpilih (`add_new_field` -> `store.form.selected_field`); panel properti menampilkan Label.
  await expect
    .poll(() => page.evaluate(() => frappe.form_builder.store.form.selected_field?.fieldtype))
    .toBe(fieldtype);
  const input = page.locator('.sidebar-container .control-data [data-fieldname="label"] input.form-control');
  await expect(input).toHaveCount(1);
  await input.fill(label);
  await expect.poll(() => page.evaluate(() => frappe.form_builder.store.form.selected_field?.label)).toBe(label);
}

/** Buka form dokumen dan tunggu `cur_frm` memuatnya. */
async function openDoc(page: Page, name: string) {
  await page.goto(`/desk/${SLUG}/${name}`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(name);
}

/** Simpan form terbuka (Ctrl+S) dan kembalikan nama dokumen dari respons `savedocs`. */
async function saveForm(page: Page): Promise<string> {
  const saved = page.waitForResponse(isSave);
  await page.keyboard.press("Control+s");
  const res = await saved;
  expect(res.status(), `savedocs ${(await res.text()).slice(0, 300)}`).toBe(200);
  const name = ((await res.json()) as { docs: { name: string }[] }).docs[0]?.name;
  if (!name) throw new Error("savedocs tanpa nama dokumen");
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.__unsaved ?? 0)).toBe(0);
  return name;
}

// Dokumen yang dibuat spec ini (dihapus di afterAll lewat sesi Administrator A).
const created: { doc?: string } = {};

test.describe("acceptance 1: Custom Field lewat Customize Form", () => {
  test.afterEach(async ({ page }) => {
    await closeSession(page).catch((e: unknown) => console.error(`afterEach: ${String(e)}`));
  });

  test("a-d. Administrator di A menambah field, user_limited di B memakainya tanpa restart", { tag: "@M5" }, async ({
    page,
    browser,
  }) => {
    requireRestoredRun("DDL Customize Form (acceptance 1 a-d)");
    test.setTimeout(240_000);
    const errorsA = watchErrors(page, { allow: ALLOW });
    const b = await secondBrowser(browser, USER_LIMITED);
    const errorsB = watchErrors(b.page, { allow: ALLOW });
    try {
      await test.step("c0. B (user_limited) memuat meta KT Customize sebelum kustomisasi", async () => {
        // List view memuat meta lewat `getdoctype` (`frappe.model.with_doctype`). Rute bisa berawalan modul sidebar
        // (`/desk/karat-fixtures-v5/kt-customize`), jadi URL tidak diperiksa di sini.
        await b.page.goto(`/desk/${SLUG}`);
        await expect(b.page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({
          timeout: 15_000,
        });
        const names = (await metaFields(b.context)).map((f) => f.fieldname);
        expect(names).toContain("title");
        expect(names).not.toContain(DATA_FN);
        expect(names).not.toContain(INT_FN);
      });

      await test.step("a. Customize Form KT Customize: tambah field Data dan Int, Update", async () => {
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
        // `frappe.show_alert` v16 = toast ber-role `status`.
        await expect(page.getByRole("status").getByText(`${DT} updated`, { exact: true })).toBeVisible();
        // Desk memuat ulang kustomisasi (`clear_locals_and_refresh`): kedua field baru tampil di form builder.
        await expect(page.locator(".form-builder-container").getByText(DATA_LABEL)).toBeVisible({ timeout: 30_000 });
        await expect(page.locator(".form-builder-container").getByText(INT_LABEL)).toBeVisible();
      });

      await test.step("b. dokumen baru di A: isi field baru, simpan, reload", async () => {
        await page.goto(`/desk/${SLUG}/new`);
        await expect.poll(() => page.evaluate(() => Boolean(cur_frm?.doc?.__islocal))).toBe(true);
        const dataInput = page.locator(`[data-fieldname="${DATA_FN}"] input`);
        const intInput = page.locator(`[data-fieldname="${INT_FN}"] input`);
        await expect(dataInput).toBeVisible();
        await expect(intInput).toBeVisible();
        await page.locator('[data-fieldname="title"] input').fill(TITLE);
        // `code` wajib lewat Property Setter seed v5 (`KT Customize-code-reqd`).
        await page.locator('[data-fieldname="code"] input').fill(`E2E-${stamp}`);
        await dataInput.fill(`nilai A ${stamp}`);
        await intInput.fill("42");
        await intInput.blur();
        created.doc = await saveForm(page);
        await page.reload();
        await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(created.doc);
        expect(await page.evaluate((f) => cur_frm.doc[f], DATA_FN)).toBe(`nilai A ${stamp}`);
        expect(await page.evaluate((f) => cur_frm.doc[f], INT_FN)).toBe(42);
        await expect(page.locator(`[data-fieldname="${DATA_FN}"] input`)).toHaveValue(`nilai A ${stamp}`);
      });

      await test.step("c. B (user_limited) melihat field baru tanpa restart, mengisi, menyimpan", async () => {
        const name = created.doc ?? "";
        await eventually(
          async () => {
            const fields = await metaFields(b.context);
            const byName = new Map(fields.map((f) => [f.fieldname, f]));
            expect(byName.get(DATA_FN)?.fieldtype).toBe("Data");
            expect(byName.get(INT_FN)?.fieldtype).toBe("Int");
          },
          { timeout: 2000, label: "acceptance1 meta B sesudah save_customization" },
        );
        await openDoc(b.page, name);
        const dataB = b.page.locator(`[data-fieldname="${DATA_FN}"] input`);
        await expect(dataB).toBeVisible();
        await expect(dataB).toHaveValue(`nilai A ${stamp}`);
        await expect(b.page.locator(`[data-fieldname="${INT_FN}"] input`)).toHaveValue("42");
        await dataB.fill(`nilai B ${stamp}`);
        await dataB.blur();
        expect(await saveForm(b.page)).toBe(name);
        await page.reload();
        await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(name);
        await expect(page.locator(`[data-fieldname="${DATA_FN}"] input`)).toHaveValue(`nilai B ${stamp}`);
      });

      await test.step("d. nilai tersimpan di DB dan tipe field di meta", async () => {
        const name = created.doc ?? "";
        const api = await apiAs(page.context());
        const res = await api.call("frappe.client.get_value", {
          doctype: DT,
          filters: { name },
          fieldname: [DATA_FN, INT_FN],
        });
        expect(res.status()).toBe(200);
        expect((await res.json()).message).toEqual({ [DATA_FN]: `nilai B ${stamp}`, [INT_FN]: 42 });
        if (TARGET === "karat") {
          expect(dbQuery(`SELECT \`${DATA_FN}\`, \`${INT_FN}\` FROM \`tab${DT}\` WHERE name = '${name}'`)).toEqual([
            [`nilai B ${stamp}`, "42"],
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
          .catch((e: unknown) => console.error(`hapus ${created.doc}: ${String(e)}`));
      }
      await b.close();
    }
  });

  test("e. user_limited ditolak di Customize Form", { tag: "@M5" }, async ({ page }) => {
    // Desk memperlakukan rute tanpa DocType yang boleh dibaca sebagai Page: satu galat console 403 dari `getpage`.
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
