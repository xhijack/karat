// Lampiran dari Desk sebagai user_limited (FR-API-7, FR-DESK-3; docs/m4/acceptance.md 7.2, docs/m4/files.md 7.2
// `desk/attach_sidebar`; plan S10). Alur yang diuji, semuanya lewat UI form KT Attach:
// - sidebar form (`form/sidebar/attachments.js`): `.add-attachment-btn` membuka FileUploader
//   (`file_uploader/FileUploader.vue`: `google_settings.get_file_picker_settings`, `core.api.file.get_max_file_size`),
//   unggah CSV privat (bawaan privat karena KT Attach tanpa `make_attachments_public`), pill lampiran muncul;
// - klik label pill membuka panel pratinjau; CSV diambil browser dari `/private/files/<nama>`
//   (`render_csv_preview` -> `fetch(file_url)`), sedangkan Guest dijawab 403
//   (`utils/response.py: download_private_file`);
// - hapus pill (`frappe.confirm` -> `frappe.desk.form.utils.remove_attach`, DELETE);
// - field Attach (`form/controls/attach.js`): unggah lewat tombol `.btn-attach`, form tersimpan otomatis
//   (`on_upload_complete` -> `frm.save`), lalu Clear (`clear_attachment` -> `remove_attach` -> `frm.save`);
// - form File gambar (review G4 A-1): tombol "Optimize" (`core/doctype/file/file.js:24-28`, `:119-121`
//   `frm.call("optimize_file")` -> `File.optimize_file`), alert "Image optimized", berkas ditulis ulang lebih kecil.
// Karat: unggah oleh user non-Administrator butuh hook `has_permission` File dan rute `/private/files` (S11); sebelum
// itu langkah b-e dijawab D-4 (S-PERM-01, S-HTTP-06) dan spec ini hanya lulus terhadap oracle.
// Aturan oracle hidup (M4-D4 b, d): KT Attach bernama hash `e2e-s10-*` milik spec, lampirannya ikut terhapus saat
// dokumen dihapus (`file_manager.remove_all`) di afterAll lewat API key user_limited (tanpa sesi baru); sesi login
// form ditutup di afterEach (K-G1-6, review G1 B-9).
import { expect, test, type Page, type Response } from "@playwright/test";
import { apiToken, baseUrlFor, login, logout, USER_LIMITED, watchErrors } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;

const DOCTYPE = "KT Attach";
const stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
const TITLE = `e2e-s10-attach-${stamp}`;
const SIDEBAR_FILE = `e2e-s10-${stamp}-sidebar.csv`;
const FIELD_FILE = `e2e-s10-${stamp}-field.txt`;
const IMAGE_FILE = `e2e-s10-${stamp}-gambar.jpg`;

// Dokumen yang dibuat spec ini, dihapus di afterAll.
const created: { name?: string } = {};

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;
const isUpload = (r: Response) => isMethod(r, "upload_file") && r.request().method() === "POST";
const isSave = (r: Response) => isMethod(r, "frappe.desk.form.save.savedocs") && r.request().method() === "POST";
const isRemove = (r: Response) =>
  isMethod(r, "frappe.desk.form.utils.remove_attach") && r.request().method() === "DELETE";
const isRunDocMethod = (r: Response) => isMethod(r, "run_doc_method") && r.request().method() === "POST";

type UploadedFile = { name: string; file_name: string; file_url: string; is_private: number; file_size: number };

/** Pilih satu berkas di dialog FileUploader yang terbuka, klik Upload, kembalikan dokumen File dari respons. */
async function uploadInDialog(page: Page, file: { name: string; mimeType: string; body: string | Buffer }) {
  const dialog = page.locator(".modal.show").filter({ has: page.locator('input[type="file"]') });
  await expect(dialog).toHaveCount(1);
  await dialog.locator('input[type="file"]').setInputFiles({
    name: file.name,
    mimeType: file.mimeType,
    buffer: typeof file.body === "string" ? Buffer.from(file.body) : file.body,
  });
  await expect(dialog.locator(".file-preview-area")).toContainText(file.name);
  const uploaded = page.waitForResponse(isUpload);
  await dialog.locator(".modal-footer .btn-modal-primary", { hasText: "Upload" }).click();
  const res = await uploaded;
  expect(res.status(), `upload_file ${file.name}`).toBe(200);
  await expect(dialog).toHaveCount(0);
  return (await res.json()).message as UploadedFile;
}

/** Jawab "Yes" pada `frappe.confirm` yang terbuka. */
async function confirmYes(page: Page) {
  const modal = page.locator(".modal.show", { hasText: "Are you sure you want to delete the attachment?" });
  await expect(modal).toHaveCount(1);
  await modal.locator(".modal-footer .btn-modal-primary").click();
}

test.describe("lampiran user_limited", () => {
  // K-G1-6 (review G1 B-9): sesi login form ditutup walau tes gagal.
  test.afterEach(async ({ page }) => {
    await logout(page);
  });

  test.afterAll(async () => {
    if (!created.name) return;
    const api = await apiToken(USER_LIMITED);
    try {
      await api.deleteDoc(DOCTYPE, created.name);
    } finally {
      await api.dispose();
    }
  });

  test("sidebar FileUploader, buka berkas privat, hapus, field Attach", { tag: "@M4" }, async ({ page, playwright }) => {
    // Tanpa error console yang diizinkan: pratinjau CSV, hapus pill, dan field Attach bersih di oracle.
    const errors = watchErrors(page, { allow: [] });
    await login(page, USER_LIMITED);

    await test.step("a. simpan KT Attach baru dari form", async () => {
      await page.goto("/desk/kt-attach/new");
      await page.locator('[data-fieldname="title"] input').fill(TITLE);
      const saved = page.waitForResponse(isSave);
      await page.keyboard.press("Control+s");
      const res = await saved;
      expect(res.status(), "savedocs").toBe(200);
      created.name = ((await res.json()).docs[0] as { name: string }).name;
      // v16 menaruh slug workspace di route form (`/desk/karat-fixtures-v4/kt-attach/<name>`).
      await expect(page).toHaveURL(new RegExp(`/kt-attach/${created.name}$`));
      await expect(page.locator(".form-attachments .add-attachment-btn")).toBeVisible();
    });

    let sidebarFile: UploadedFile | undefined;
    await test.step("b. unggah CSV privat dari sidebar", async () => {
      const picker = page.waitForResponse((r) =>
        isMethod(r, "frappe.integrations.doctype.google_settings.google_settings.get_file_picker_settings"),
      );
      const maxSize = page.waitForResponse((r) => isMethod(r, "frappe.core.api.file.get_max_file_size"));
      await page.locator(".form-attachments .add-attachment-btn").click();
      expect((await picker).status(), "get_file_picker_settings").toBe(200);
      expect((await maxSize).status(), "get_max_file_size").toBe(200);
      sidebarFile = await uploadInDialog(page, {
        name: SIDEBAR_FILE,
        mimeType: "text/csv",
        body: `kode,nilai\n${stamp},7\n`,
      });
      expect(sidebarFile).toMatchObject({
        file_name: SIDEBAR_FILE,
        file_url: `/private/files/${SIDEBAR_FILE}`,
        is_private: 1,
      });
      const pill = page.locator(".form-attachments .attachment-row", { hasText: SIDEBAR_FILE });
      await expect(pill).toHaveCount(1);
      await expect(pill.locator("a.attachment-file-label")).toHaveAttribute("href", sidebarFile.file_url);
    });

    await test.step("c. buka berkas privat: pratinjau pemilik, Guest 403", async () => {
      const url = sidebarFile?.file_url ?? "";
      const fetched = page.waitForResponse((r) => new URL(r.url()).pathname === url);
      await page.locator(".form-attachments .attachment-row a.attachment-file-label", { hasText: SIDEBAR_FILE }).click();
      expect((await fetched).status(), "GET berkas privat (pemilik)").toBe(200);
      const preview = page.locator(".attachment-preview:not(.hidden)");
      await expect(preview.locator(".attachment-preview-title")).toContainText(SIDEBAR_FILE);
      await expect(preview.locator(".attachment-preview-body")).toContainText(stamp);
      await preview.locator(".attachment-preview-close").click();
      await expect(page.locator(".attachment-preview:not(.hidden)")).toHaveCount(0);

      const guest = await playwright.request.newContext({ baseURL: baseUrlFor() });
      try {
        const res = await guest.get(url);
        expect(res.status(), "GET berkas privat (Guest)").toBe(403);
      } finally {
        await guest.dispose();
      }
    });

    await test.step("d. hapus lampiran dari pill", async () => {
      const pill = page.locator(".form-attachments .attachment-row", { hasText: SIDEBAR_FILE });
      await pill.locator(".remove-btn").click();
      const removed = page.waitForResponse(isRemove);
      await confirmYes(page);
      expect((await removed).status(), "remove_attach").toBe(200);
      await expect(pill).toHaveCount(0);
    });

    await test.step("e. field Attach: unggah, simpan otomatis, Clear", async () => {
      const control = page.locator('.frappe-control[data-fieldname="attach"]');
      const saved = page.waitForResponse(isSave);
      await control.locator("button.btn-attach").click();
      const fieldFile = await uploadInDialog(page, { name: FIELD_FILE, mimeType: "text/plain", body: `isi ${stamp}\n` });
      expect(fieldFile).toMatchObject({ file_name: FIELD_FILE, file_url: `/private/files/${FIELD_FILE}`, is_private: 1 });
      expect((await saved).status(), "savedocs sesudah unggah field Attach").toBe(200);
      await expect(control.locator("a.attached-file-link")).toHaveAttribute("href", fieldFile.file_url);
      expect(await page.evaluate(() => cur_frm.doc.attach)).toBe(fieldFile.file_url);
      await expect(page.locator(".form-attachments .attachment-row", { hasText: FIELD_FILE })).toHaveCount(1);

      const removed = page.waitForResponse(isRemove);
      const cleared = page.waitForResponse(isSave);
      await control.locator('[data-action="clear_attachment"]').click();
      await confirmYes(page);
      expect((await removed).status(), "remove_attach field Attach").toBe(200);
      expect((await cleared).status(), "savedocs sesudah Clear").toBe(200);
      // Oracle: nilai field sesudah Clear dan simpan adalah string kosong (bukan null).
      expect(await page.evaluate(() => cur_frm.doc.attach)).toBe("");
      await expect(control.locator("button.btn-attach")).toBeVisible();
      await expect(control.locator("a.attached-file-link")).toBeHidden();
      await expect(page.locator(".form-attachments .attachment-row", { hasText: FIELD_FILE })).toHaveCount(0);
    });

    await test.step("f. form File gambar: tombol Optimize (File.optimize_file, review G4 A-1)", async () => {
      // JPEG 320x240 gradien kualitas 0.95 dari canvas browser; `optimize_image` (thumbnail ke 256x192, kualitas 85)
      // menghasilkan berkas lebih kecil di kedua target (byte berbeda, DEV-35).
      const b64 = await page.evaluate(() => {
        const c = document.createElement("canvas");
        c.width = 320;
        c.height = 240;
        const g = c.getContext("2d") as CanvasRenderingContext2D;
        const img = g.createImageData(c.width, c.height);
        for (let i = 0; i < c.width * c.height; i++) {
          const x = i % c.width;
          const y = Math.floor(i / c.width);
          img.data.set([Math.floor((x * 255) / c.width), Math.floor((y * 255) / c.height), ((x + y) * 3) % 256, 255], 4 * i);
        }
        g.putImageData(img, 0, 0);
        return c.toDataURL("image/jpeg", 0.95).split(",")[1];
      });
      await page.locator(".form-attachments .add-attachment-btn").click();
      const image = await uploadInDialog(page, { name: IMAGE_FILE, mimeType: "image/jpeg", body: Buffer.from(b64, "base64") });
      expect(image).toMatchObject({ file_name: IMAGE_FILE, is_private: 1 });
      expect(image.file_size).toBeGreaterThan(0);

      // `file.js:24-28`: tombol Optimize untuk berkas raster `file_size > 0`; `:119-121` `frm.call("optimize_file")`.
      await page.goto(`/desk/file/${image.name}`);
      const optimize = page.getByRole("button", { name: "Optimize", exact: true });
      await expect(optimize).toBeVisible();
      const called = page.waitForResponse(isRunDocMethod);
      await optimize.click();
      const res = await called;
      expect(res.status(), "run_doc_method optimize_file").toBe(200);
      await expect(page.getByRole("status").filter({ hasText: "Image optimized" })).toBeVisible();
      const doc = ((await res.json()).docs as { name: string; file_size: number; file_url: string }[])[0];
      expect(doc.name).toBe(image.name);
      expect(doc.file_url, "ditulis ulang di tempat").toBe(image.file_url);
      expect(doc.file_size, "berkas lebih kecil sesudah optimasi").toBeLessThan(image.file_size);
    });

    expect(errors).toEqual([]);
  });
});
