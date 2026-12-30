// Acceptance 4 M5 (docs/m5/decisions.md M5-D2 item 4, U8 a / E-22; docs/m5/plan.md section 3.2 S19; timeline.md
// 7.3): the timeline of the KT Simple form in Desk, one Administrator browser.
// - A comment through the Quill comment box (`frappe.desk.form.utils.add_comment`, form/footer/footer.js) appears in
//   the timeline without a reload: the timeline is filled by the event `docinfo_update` `comments` `add` (comment.py
//   Comment.notify_change), not by the xcall response, so this step also proves realtime within one process;
// - Edit of a comment (`update_comment`, form_timeline.js setup_comment_actions) replaces its content;
// - Like from the sidebar (`frappe.desk.like.toggle_like`) -> the row "You Liked" through `docinfo_update` `like_logs`;
// - Assign to user_limited through the dialog "Add to ToDo" (`frappe.desk.form.assign_to.add`) -> an avatar in the
//   sidebar, an assignment row in the timeline, an open ToDo for user_limited;
// - The seed tag `kt4-tag-a` (no new master Tag, M5-D13 C7) through the TagEditor of the sidebar (`add_tag`) -> a pill
//   in the Tags section of the sidebar and in the tag column of the list view, but not in the timeline (E-22: upstream
//   writes no Comment/Version for tags);
// - Delete of a comment from the comment menu (`frappe.client.delete`) -> gone from the timeline through
//   `docinfo_update` `delete`.
// Safe on the live oracle (`e2e-` documents of KT Simple with hash names and a seed Tag; the ToDo, Comment, Tag Link
// and Notification Log of the assignment are deleted with the document through `delete_dynamic_links`). OE
// (E2E_TARGET_KIND=oe) needs `scripts/oracle-sandbox.sh socketio` and `E2E_OE_SOCKETIO_PORT` (the socket.io proxy of
// helpers.ts routeOeSocketIo, S24) because the timeline depends on realtime.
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

/** Visible items of the form timeline (form/footer/base_timeline.js: `.new-timeline .timeline-items .timeline-item`),
 * without the row of action buttons. */
function timeline(page: Page) {
  return page.locator(".new-timeline .timeline-items:not(.timeline-actions) > .timeline-item:visible");
}

test("timeline: comment, edit, like, assign, tag in the sidebar and list view, delete comment", { tag: "@M5" }, async ({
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
  const text = `e2e comment ${uniq}`;

  await test.step("a comment from the comment box appears in the timeline without a reload", async () => {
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

  await test.step("editing a comment replaces its content", async () => {
    const item = timeline(page).filter({ hasText: text });
    await item.hover();
    await item.locator(".custom-actions .edit").click();
    const box = item.locator(".comment-edit-box .ql-editor");
    await box.fill(`${text} changed`);
    const updated = page.waitForResponse((r) => r.url().includes("frappe.desk.form.utils.update_comment"));
    await item.locator(".custom-actions .edit").click();
    expect((await updated).status()).toBe(200);
    await expect(item.locator(".content")).toContainText(`${text} changed`);
  });

  await test.step("a like from the sidebar adds a Liked row to the timeline", async () => {
    const liked = page.waitForResponse((r) => r.url().includes("frappe.desk.like.toggle_like"));
    await page.locator(".form-sidebar .form-stats-likes .like-action").first().click();
    expect((await liked).status()).toBe(200);
    await eventually(() => expect(timeline(page).filter({ hasText: /Liked/ })).toHaveCount(1), {
      timeout: 5000,
      label: "timeline like add",
    });
  });

  await test.step("assign to user_limited through the dialog: sidebar avatar, timeline row, ToDo", async () => {
    await page.locator(".form-sidebar .add-assignment-btn").first().click();
    await expect(page.locator(".modal:visible .modal-title")).toHaveText("Add to ToDo");
    // `cur_dialog` is only set at `shown.bs.modal` (ui/dialog.js); the dialog is taken from the AssignTo of the form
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

  await test.step("seed tag in the sidebar and list view, not in the timeline", async () => {
    const before = await timeline(page).count();
    await page.locator(".form-sidebar .form-tags .add-tags-btn").click();
    const input = page.locator(".form-sidebar .form-tags input.tags-input");
    await input.fill(TAG);
    const tagged = page.waitForResponse((r) => r.url().includes("frappe.desk.doctype.tag.tag.add_tag"));
    await input.press("Enter");
    expect((await tagged).status()).toBe(200);
    await expect(page.locator(".form-sidebar .form-tags .form-tag-row").filter({ hasText: TAG })).toBeVisible();
    // No new timeline item and no tag text in the timeline (E-22).
    await page.waitForTimeout(1000);
    expect(await timeline(page).count()).toBe(before);
    await expect(timeline(page).filter({ hasText: TAG })).toHaveCount(0);
    // After a reload the pill is still there (docinfo `tags`).
    await openForm(page, name);
    await expect(page.locator(".form-sidebar .form-tags .form-tag-row").filter({ hasText: TAG })).toBeVisible();
    await expect(timeline(page).filter({ hasText: TAG })).toHaveCount(0);
    // List view: the tag column of the document row has the pill `kt4-tag-a` (list_view.js get_tags_html; the column is
    // hidden if `show_tags` in List View Settings is off, so it is checked for presence in the DOM, not for
    // visibility). The v16 router may add the prefix of the last sidebar workspace (`/desk/kt-sidebar/kt-simple`), so
    // only the end of the path is matched (not waitListLoaded).
    await page.goto(`/desk/${SLUG}`);
    await expect(page).toHaveURL(new RegExp(`/${SLUG}(\\?|/view/list|$)`));
    await expect(page.locator(".list-row-container:visible").first()).toBeVisible({ timeout: 15_000 });
    const row = page.locator(".list-row-container").filter({ hasText: title });
    await expect(row).toHaveCount(1);
    await expect(row.locator(`.tag-col .tag-pill[title="${TAG}"]`)).toHaveCount(1);
    await openForm(page, name);
  });

  await test.step("delete the comment from the comment menu", async () => {
    const item = timeline(page).filter({ hasText: `${text} changed` });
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
