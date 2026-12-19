// Acceptance 4 M5 (docs/m5/decisions.md M5-D2 butir 4, U8 a / E-22; docs/m5/plan.md bagian 3.2 S19; timeline.md
// 7.3): timeline form KT Simple di Desk, satu browser Administrator.
// - Comment lewat kotak komentar Quill (`frappe.desk.form.utils.add_comment`, form/footer/footer.js) muncul di
//   timeline tanpa reload: timeline diisi event `docinfo_update` `comments` `add` (comment.py Comment.notify_change),
//   bukan respons xcall, jadi langkah ini juga membuktikan realtime satu proses;
// - Edit comment (`update_comment`, form_timeline.js setup_comment_actions) mengganti isinya;
// - Like dari sidebar (`frappe.desk.like.toggle_like`) -> baris "You Liked" lewat `docinfo_update` `like_logs`;
// - Assign ke user_limited lewat dialog "Add to ToDo" (`frappe.desk.form.assign_to.add`) -> avatar di sidebar, baris
//   assignment di timeline, ToDo Open untuk user_limited;
// - Tag seed `kt4-tag-a` (tanpa master Tag baru, M5-D13 C7) lewat TagEditor sidebar (`add_tag`) -> pill di bagian
//   Tags sidebar dan di kolom tag list view, tetapi tidak di timeline (E-22: upstream tidak menulis Comment/Version
//   untuk tag);
// - Hapus comment dari menu comment (`frappe.client.delete`) -> hilang dari timeline lewat `docinfo_update` `delete`.
// Aman di oracle hidup (dokumen `e2e-` KT Simple ber-nama hash dan Tag seed; ToDo, Comment, Tag Link, dan Notification
// Log assignment ikut terhapus bersama dokumen lewat `delete_dynamic_links`). OE (E2E_TARGET_KIND=oe) butuh
// `scripts/oracle-sandbox.sh socketio` dan `E2E_OE_SOCKETIO_PORT` (proksi socket.io helpers.ts routeOeSocketIo, S24)
// karena timeline bergantung pada realtime.
import { expect, test, type Page } from "@playwright/test";
import { apiAs, eventually, login, logout, watchErrors } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;
declare const cur_frm: any;

const DT = "KT Simple";
const SLUG = "kt-simple";
const TAG = "kt4-tag-a";

const created: string[] = [];
let session: Page | undefined;

test.afterAll(async () => {
  if (session) {
    const api = await apiAs(session.context()).catch(() => undefined);
    for (const d of created.splice(0)) await api?.deleteDoc(DT, d);
    await logout(session);
    await session.context().close().catch(() => undefined);
  }
});

async function openForm(page: Page, name: string) {
  await page.goto(`/desk/${SLUG}/${name}`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(name);
  await page.waitForFunction(() => frappe?.realtime?.socket?.connected === true, null, { timeout: 20_000 });
}

/** Item timeline form yang terlihat (form/footer/base_timeline.js: `.new-timeline .timeline-items .timeline-item`), tanpa
 * baris tombol aksi. */
function timeline(page: Page) {
  return page.locator(".new-timeline .timeline-items:not(.timeline-actions) > .timeline-item:visible");
}

test("timeline: comment, edit, like, assign, tag di sidebar dan list view, hapus comment", { tag: "@M5" }, async ({
  browser,
}) => {
  const uniq = `${Date.now()}`;
  const title = `e2e-${uniq}-timeline`;
  const context = await browser.newContext();
  const page = await context.newPage();
  session = page;
  const errors = watchErrors(page, { allow: [] });
  await login(page);
  const api = await apiAs(context);
  const ins = await api.call("frappe.client.insert", { doc: { doctype: DT, title } });
  expect(ins.status()).toBe(200);
  const name = (await ins.json()).message.name as string;
  created.push(name);

  await openForm(page, name);
  const text = `e2e komentar ${uniq}`;

  await test.step("comment lewat kotak komentar muncul di timeline tanpa reload", async () => {
    const editor = page.locator(".comment-box .ql-editor");
    await editor.click();
    await editor.fill(text);
    const added = page.waitForResponse((r) => r.url().includes("frappe.desk.form.utils.add_comment"));
    await page.locator(".comment-box .btn-comment").click();
    expect((await added).status()).toBe(200);
    await eventually(() => expect(timeline(page).filter({ hasText: text })).toHaveCount(1), {
      timeout: 5000,
      label: "timeline comment add",
    });
    await expect(editor).toHaveText("");
  });

  await test.step("edit comment mengganti isinya", async () => {
    const item = timeline(page).filter({ hasText: text });
    await item.hover();
    await item.locator(".custom-actions .edit").click();
    const box = item.locator(".comment-edit-box .ql-editor");
    await box.fill(`${text} diubah`);
    const updated = page.waitForResponse((r) => r.url().includes("frappe.desk.form.utils.update_comment"));
    await item.locator(".custom-actions .edit").click();
    expect((await updated).status()).toBe(200);
    await expect(item.locator(".content")).toContainText(`${text} diubah`);
  });

  await test.step("like dari sidebar menambah baris Liked di timeline", async () => {
    const liked = page.waitForResponse((r) => r.url().includes("frappe.desk.like.toggle_like"));
    await page.locator(".form-sidebar .form-stats-likes .like-action").first().click();
    expect((await liked).status()).toBe(200);
    await eventually(() => expect(timeline(page).filter({ hasText: /Liked/ })).toHaveCount(1), {
      timeout: 5000,
      label: "timeline like add",
    });
  });

  await test.step("assign ke user_limited lewat dialog: avatar sidebar, baris timeline, ToDo", async () => {
    await page.locator(".form-sidebar .add-assignment-btn").first().click();
    await expect(page.locator(".modal:visible .modal-title")).toHaveText("Add to ToDo");
    // `cur_dialog` baru diisi pada `shown.bs.modal` (ui/dialog.js); dialog diambil dari AssignTo milik form
    // (form/sidebar/assign_to.js: `frm.assign_to.assign_to.dialog`).
    await page.evaluate(() => cur_frm.assign_to.assign_to.dialog.set_value("assign_to", ["user_limited@example.com"]));
    const assigned = page.waitForResponse((r) => r.url().includes("frappe.desk.form.assign_to.add"));
    await page.locator(".modal:visible .modal-footer .btn-modal-primary").click();
    expect((await assigned).status()).toBe(200);
    await expect(page.locator(".form-sidebar .assignments .avatar").first()).toBeVisible();
    await eventually(() => expect(timeline(page).filter({ hasText: /assigned/i })).not.toHaveCount(0), {
      timeout: 5000,
      label: "timeline assignment",
    });
    const todo = await api.call("frappe.client.get_list", {
      doctype: "ToDo",
      filters: { reference_type: DT, reference_name: name },
      fields: ["allocated_to", "status"],
    });
    expect((await todo.json()).message).toEqual([{ allocated_to: "user_limited@example.com", status: "Open" }]);
  });

  await test.step("tag seed di sidebar dan list view, tidak di timeline", async () => {
    const before = await timeline(page).count();
    await page.locator(".form-sidebar .form-tags .add-tags-btn").click();
    const input = page.locator(".form-sidebar .form-tags input.tags-input");
    await input.fill(TAG);
    const tagged = page.waitForResponse((r) => r.url().includes("frappe.desk.doctype.tag.tag.add_tag"));
    await input.press("Enter");
    expect((await tagged).status()).toBe(200);
    await expect(page.locator(".form-sidebar .form-tags .form-tag-row").filter({ hasText: TAG })).toBeVisible();
    // Tidak ada item timeline baru dan tidak ada teks tag di timeline (E-22).
    await page.waitForTimeout(1000);
    expect(await timeline(page).count()).toBe(before);
    await expect(timeline(page).filter({ hasText: TAG })).toHaveCount(0);
    // Sesudah reload pill tetap ada (docinfo `tags`).
    await openForm(page, name);
    await expect(page.locator(".form-sidebar .form-tags .form-tag-row").filter({ hasText: TAG })).toBeVisible();
    await expect(timeline(page).filter({ hasText: TAG })).toHaveCount(0);
    // List view: kolom tag baris dokumen memuat pill `kt4-tag-a` (list_view.js get_tags_html; kolom disembunyikan
    // bila List View Settings `show_tags` mati, jadi diperiksa ada di DOM, bukan terlihat).
    // Router v16 boleh menaruh awalan workspace sidebar terakhir (`/desk/kt-sidebar/kt-simple`), jadi hanya akhir path
    // yang dicocokkan (bukan waitListLoaded).
    await page.goto(`/desk/${SLUG}`);
    await expect(page).toHaveURL(new RegExp(`/${SLUG}(\\?|/view/list|$)`));
    await expect(page.locator(".list-row-container:visible").first()).toBeVisible({ timeout: 15_000 });
    const row = page.locator(".list-row-container").filter({ hasText: title });
    await expect(row).toHaveCount(1);
    await expect(row.locator(`.tag-col .tag-pill[title="${TAG}"]`)).toHaveCount(1);
    await openForm(page, name);
  });

  await test.step("hapus comment dari menu comment", async () => {
    const item = timeline(page).filter({ hasText: `${text} diubah` });
    await item.hover();
    await item.locator(".more-actions .action-btn").click();
    await item.locator(".more-actions .dropdown-item").filter({ hasText: "Delete" }).click();
    const deleted = page.waitForResponse((r) => r.url().includes("frappe.client.delete"));
    await page.locator(".modal:visible").getByRole("button", { name: "Yes" }).click();
    expect((await deleted).status()).toBe(200);
    await eventually(() => expect(timeline(page).filter({ hasText: text })).toHaveCount(0), {
      timeout: 5000,
      label: "timeline comment delete",
    });
  });

  expect(errors).toEqual([]);
});
