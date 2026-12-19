// Form Custom Field Desk (FR-DESK-8; docs/m5/plan.md bagian 3.2 S16 dan bagian 5.2, docs/m5/customize.md 7.3):
// Administrator membuat Custom Field baru di `/desk/custom-field/new` untuk KT Customize (DocType fixture v5 khusus uji
// kustomisasi), lalu field itu muncul di form DocType target pada posisi `insert_after`.
// - `custom_field.js`: `dt` lewat kontrol Link (`set_query`: bukan Single, bukan custom, bukan DocType inti), event `dt`
//   memanggil `custom_field.py: get_fields_label` (`type: "QUERY"`) untuk opsi Select `insert_after`; simpan lewat
//   `frappe.desk.form.save.savedocs` (`CustomField.before_insert`, `validate`, `on_update` -> `updatedb`,
//   `clear_cache(doctype)`).
// - Tombol "Rename Fieldname" (`custom_field.js: add_rename_field` -> `custom_field.py: rename_fieldname`, W9):
//   `rename_column` (`ALTER TABLE ... CHANGE COLUMN`), `db_set("fieldname")`, `frappe.clear_cache()`; Karat memvalidasi
//   fieldname baru sebelum DDL (DEV-49), nama yang dipakai di sini lolos di kedua sisi.
// - Form baru KT Customize memuat field dengan fieldname baru sesudah `code` (sebelum `qty`).
// Oracle hidup: menyimpan Custom Field menjalankan DDL, jadi hanya di run berpemulihan (`requireRestoredRun`, M5-D5 c).
// Karat dan OE selalu. Label dan fieldname memuat cap unik per run. Custom Field dan kolomnya tidak dihapus (sama
// dengan desk-customize.spec.ts: hapus Custom Field tidak men-DROP kolom; DB dipulihkan sesudah suite dan
// `schema-noop` memeriksa kolom buatan Karat). Sesi login form ditutup walau tes gagal (K-G1-6, K-G2-2).
import { expect, test, type Page, type Response } from "@playwright/test";
import {
  ADMIN,
  allowSocketIo404,
  apiAs,
  closeSession,
  dbQuery,
  login,
  oeWithoutSocketIo,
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
// `CustomField.set_fieldname`: label, spasi -> `_`, awalan `custom_`, huruf kecil.
const FIELDNAME = `custom_e2e_cf_note_${stamp}`;
const RENAMED = `custom_e2e_cf_renamed_${stamp}`;
const CF_NAME = `${DT}-${FIELDNAME}`;

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;
const isSave = (r: Response) => isMethod(r, "frappe.desk.form.save.savedocs") && r.request().method() === "POST";

/** Pilih nilai Link lewat dropdown awesomplete kontrol `fieldname`. */
async function pickLink(page: Page, fieldname: string, value: string) {
  const input = page.locator(`.frappe-control[data-fieldname="${fieldname}"] input`);
  await input.click();
  await input.fill(value);
  // Opsi awesomplete v16: `div[role=option]` berisi `p[title=<nilai>]` (`form/controls/link.js`).
  const item = page.locator(`.frappe-control[data-fieldname="${fieldname}"] .awesomplete [role=option]`).filter({
    has: page.locator(`p[title="${value}"]`),
  });
  await item.first().click();
  await expect.poll(() => page.evaluate((f) => cur_frm.doc[f], fieldname)).toBe(value);
}

test.afterEach(async ({ page }) => {
  await closeSession(page).catch((e: unknown) => console.error(`afterEach: ${String(e)}`));
});

test("Custom Field baru lewat form, rename fieldname, field muncul di form KT Customize", { tag: "@M5" }, async ({
  page,
}) => {
  requireRestoredRun("DDL Custom Field (form Custom Field)");
  test.setTimeout(180_000);
  // Bug upstream yang terlihat di kedua target (aset JS sama): `custom_field.js: add_rename_field` memanggil
  // `frm.reload()`, padahal Form v16 hanya punya `reload_doc` (`public/js/frappe/form/form.js`), jadi sesudah
  // `rename_fieldname` berhasil muncul pageerror "frm.reload is not a function" dan form tidak dimuat ulang sendiri.
  // OE tanpa proksi socket.io (`E2E_OE_SOCKETIO_PORT`): Desk mencoba socket.io satu origin (gunicorn 404); klien
  // realtime mencatat galat koneksi berulang di console (pola sama dengan desk-user-role.spec.ts).
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io: xhr poll error/] : [];
  const errors = watchErrors(page, { allow: [/frm\.reload is not a function/, ...allowSocketIo404(), ...oeSocket] });
  await login(page, ADMIN);

  await test.step("form Custom Field baru: dt, label, fieldtype, insert_after, simpan", async () => {
    await page.goto("/desk/custom-field/new");
    await expect
      .poll(() => page.evaluate(() => cur_frm?.doctype === "Custom Field" && Boolean(cur_frm.doc.__islocal)))
      .toBe(true);
    const labels = page.waitForResponse((r) =>
      isMethod(r, "frappe.custom.doctype.custom_field.custom_field.get_fields_label"),
    );
    await pickLink(page, "dt", DT);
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
    // Rute bisa berawalan sidebar (`/desk/build/custom-field/...`), jadi yang diperiksa dokumen form.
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
    // Form tidak dimuat ulang (bug di atas): user memuat ulang halaman.
    await page.reload();
    await expect.poll(() => page.evaluate(() => [cur_frm?.doc?.name, cur_frm?.doc?.fieldname])).toEqual([
      CF_NAME,
      RENAMED,
    ]);
  });

  await test.step("form baru KT Customize: field ber-fieldname baru sesudah code", async () => {
    await page.goto(`/desk/${SLUG}/new`);
    await expect.poll(() => page.evaluate(() => Boolean(cur_frm?.doc?.__islocal))).toBe(true);
    await expect(page.locator(`.frappe-control[data-fieldname="${RENAMED}"] input`)).toBeVisible();
    await expect(page.locator(`.frappe-control[data-fieldname="${FIELDNAME}"]`)).toHaveCount(0);
    const order: string[] = await page.evaluate(() =>
      cur_frm.meta.fields.map((f: { fieldname: string }) => f.fieldname),
    );
    // Sesudah `code` dan sebelum field standar berikutnya (`qty`); Custom Field run lain di DB yang sama (OE
    // pengembangan) boleh ikut di antaranya.
    const at = order.indexOf(RENAMED);
    expect(at).toBeGreaterThan(order.indexOf("code"));
    expect(at).toBeLessThan(order.indexOf("qty"));
    await expect(page.locator(`.frappe-control[data-fieldname="${RENAMED}"] .control-label`)).toHaveText(LABEL);
  });

  await test.step("Custom Field tersimpan dengan fieldname baru", async () => {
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
      // Kolom lama sudah diganti nama (CHANGE COLUMN), kolom baru bisa dibaca.
      expect(dbQuery(`SELECT COUNT(\`${RENAMED}\`) FROM \`tab${DT}\``)).toEqual([["0"]]);
    }
  });

  expect(errors).toEqual([]);
});
