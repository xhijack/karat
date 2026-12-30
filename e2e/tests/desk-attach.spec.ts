// Attachments from Desk as user_limited (FR-API-7, FR-DESK-3; docs/m4/acceptance.md 7.2, docs/m4/files.md 7.2
// `desk/attach_sidebar`; plan S10). The tested flow, all through the UI of the KT Attach form:
// - form sidebar (`form/sidebar/attachments.js`): `.add-attachment-btn` opens the FileUploader
//   (`file_uploader/FileUploader.vue`: `google_settings.get_file_picker_settings`, `core.api.file.get_max_file_size`),
//   a private CSV is uploaded (private by default because KT Attach has no `make_attachments_public`), the attachment
//   pill appears;
// - a click on the pill label opens the preview panel; the browser fetches the CSV from `/private/files/<name>`
//   (`render_csv_preview` -> `fetch(file_url)`), while Guest is answered with 403
//   (`utils/response.py: download_private_file`);
// - deleting the pill (`frappe.confirm` -> `frappe.desk.form.utils.remove_attach`, DELETE);
// - the Attach field (`form/controls/attach.js`): upload through the `.btn-attach` button, the form saves itself
//   (`on_upload_complete` -> `frm.save`), then Clear (`clear_attachment` -> `remove_attach` -> `frm.save`);
// - the form of an image File (review G4 A-1): the "Optimize" button (`core/doctype/file/file.js:24-28`, `:119-121`
//   `frm.call("optimize_file")` -> `File.optimize_file`), the alert "Image optimized", the file is rewritten smaller.
// Karat: an upload by a non-Administrator user needs the `has_permission` hook of File and the route `/private/files`
// (S11); before that, steps b-e are answered with D-4 (S-PERM-01, S-HTTP-06) and this spec passes only against the
// oracle. Live oracle rules (M4-D4 b, d): KT Attach with the hash name `e2e-s10-*` belongs to the spec, its attachments
// are deleted with the document (`file_manager.remove_all`) in afterAll through the API key of user_limited (no new
// session); the form login session is closed in afterEach (K-G1-6, review G1 B-9).
import { expect, test, type Page, type Response } from "@playwright/test";
import { apiToken, baseUrlFor, login, logout, USER_LIMITED, watchErrors } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;

const DOCTYPE = "KT Attach";
const stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
const TITLE = `e2e-s10-attach-${stamp}`;
const SIDEBAR_FILE = `e2e-s10-${stamp}-sidebar.csv`;
const FIELD_FILE = `e2e-s10-${stamp}-field.txt`;
const IMAGE_FILE = `e2e-s10-${stamp}-image.jpg`;

// Documents created by this spec, deleted in afterAll.
const created: { name?: string } = {};

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;
const isUpload = (r: Response) => isMethod(r, "upload_file") && r.request().method() === "POST";
const isSave = (r: Response) => isMethod(r, "frappe.desk.form.save.savedocs") && r.request().method() === "POST";
const isRemove = (r: Response) =>
  isMethod(r, "frappe.desk.form.utils.remove_attach") && r.request().method() === "DELETE";
const isRunDocMethod = (r: Response) => isMethod(r, "run_doc_method") && r.request().method() === "POST";

type UploadedFile = { name: string; file_name: string; file_url: string; is_private: number; file_size: number };

/** Picks one file in the open FileUploader dialog, clicks Upload, returns the File document of the response. */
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

/** Answers "Yes" to the open `frappe.confirm`. */
async function confirmYes(page: Page) {
  const modal = page.locator(".modal.show", { hasText: "Are you sure you want to delete the attachment?" });
  await expect(modal).toHaveCount(1);
  await modal.locator(".modal-footer .btn-modal-primary").click();
}

test.describe("attachments of user_limited", () => {
  // K-G1-6 (review G1 B-9): the form login session is closed even if the test fails.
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

  test("sidebar FileUploader, open a private file, delete, Attach field", { tag: "@M4" }, async ({ page, playwright }) => {
    // No allowed console errors: the CSV preview, deleting the pill and the Attach field are clean on the oracle.
    const errors = watchErrors(page, { allow: [] });
    await login(page, USER_LIMITED);

    await test.step("a. save a new KT Attach from the form", async () => {
      await page.goto("/desk/kt-attach/new");
      await page.locator('[data-fieldname="title"] input').fill(TITLE);
      const saved = page.waitForResponse(isSave);
      await page.keyboard.press("Control+s");
      const res = await saved;
      expect(res.status(), "savedocs").toBe(200);
      created.name = ((await res.json()).docs[0] as { name: string }).name;
      // v16 puts the workspace slug in the form route (`/desk/karat-fixtures-v4/kt-attach/<name>`).
      await expect(page).toHaveURL(new RegExp(`/kt-attach/${created.name}$`));
      await expect(page.locator(".form-attachments .add-attachment-btn")).toBeVisible();
    });

    let sidebarFile: UploadedFile | undefined;
    await test.step("b. upload a private CSV from the sidebar", async () => {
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
        body: `code,value\n${stamp},7\n`,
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

    await test.step("c. open the private file: preview for the owner, 403 for Guest", async () => {
      const url = sidebarFile?.file_url ?? "";
      const fetched = page.waitForResponse((r) => new URL(r.url()).pathname === url);
      await page.locator(".form-attachments .attachment-row a.attachment-file-label", { hasText: SIDEBAR_FILE }).click();
      expect((await fetched).status(), "GET private file (owner)").toBe(200);
      const preview = page.locator(".attachment-preview:not(.hidden)");
      await expect(preview.locator(".attachment-preview-title")).toContainText(SIDEBAR_FILE);
      await expect(preview.locator(".attachment-preview-body")).toContainText(stamp);
      await preview.locator(".attachment-preview-close").click();
      await expect(page.locator(".attachment-preview:not(.hidden)")).toHaveCount(0);

      const guest = await playwright.request.newContext({ baseURL: baseUrlFor() });
      try {
        const res = await guest.get(url);
        expect(res.status(), "GET private file (Guest)").toBe(403);
      } finally {
        await guest.dispose();
      }
    });

    await test.step("d. delete the attachment from its pill", async () => {
      const pill = page.locator(".form-attachments .attachment-row", { hasText: SIDEBAR_FILE });
      await pill.locator(".remove-btn").click();
      const removed = page.waitForResponse(isRemove);
      await confirmYes(page);
      expect((await removed).status(), "remove_attach").toBe(200);
      await expect(pill).toHaveCount(0);
    });

    await test.step("e. Attach field: upload, automatic save, Clear", async () => {
      const control = page.locator('.frappe-control[data-fieldname="attach"]');
      const saved = page.waitForResponse(isSave);
      await control.locator("button.btn-attach").click();
      const fieldFile = await uploadInDialog(page, { name: FIELD_FILE, mimeType: "text/plain", body: `content ${stamp}\n` });
      expect(fieldFile).toMatchObject({ file_name: FIELD_FILE, file_url: `/private/files/${FIELD_FILE}`, is_private: 1 });
      expect((await saved).status(), "savedocs after the Attach field upload").toBe(200);
      await expect(control.locator("a.attached-file-link")).toHaveAttribute("href", fieldFile.file_url);
      expect(await page.evaluate(() => cur_frm.doc.attach)).toBe(fieldFile.file_url);
      await expect(page.locator(".form-attachments .attachment-row", { hasText: FIELD_FILE })).toHaveCount(1);

      const removed = page.waitForResponse(isRemove);
      const cleared = page.waitForResponse(isSave);
      await control.locator('[data-action="clear_attachment"]').click();
      await confirmYes(page);
      expect((await removed).status(), "remove_attach of the Attach field").toBe(200);
      expect((await cleared).status(), "savedocs after Clear").toBe(200);
      // Oracle: the field value after Clear and save is an empty string (not null).
      expect(await page.evaluate(() => cur_frm.doc.attach)).toBe("");
      await expect(control.locator("button.btn-attach")).toBeVisible();
      await expect(control.locator("a.attached-file-link")).toBeHidden();
      await expect(page.locator(".form-attachments .attachment-row", { hasText: FIELD_FILE })).toHaveCount(0);
    });

    await test.step("f. form of an image File: Optimize button (File.optimize_file, review G4 A-1)", async () => {
      // JPEG 320x240 gradient, quality 0.95, from a browser canvas; `optimize_image` (thumbnail to 256x192, quality 85)
      // gives a smaller file on both targets (different bytes, DEV-35).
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

      // `file.js:24-28`: the Optimize button for a raster file with `file_size > 0`; `:119-121`
      // `frm.call("optimize_file")`.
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
      expect(doc.file_url, "rewritten in place").toBe(image.file_url);
      expect(doc.file_size, "the file is smaller after the optimization").toBeLessThan(image.file_size);
    });

    expect(errors).toEqual([]);
  });
});
