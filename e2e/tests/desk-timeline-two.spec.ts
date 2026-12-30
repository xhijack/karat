// Acceptance 4 M5 with two processes (docs/m5/decisions.md M5-D2 item 4; docs/m5/plan.md section 3.2 S19 and the spec
// table `desk-timeline-two`; timeline.md 7.3). A = Administrator at the target URL, B = user_limited at the URL of the
// second process (`secondBrowser`/`requireSecondProcess()`: the oracle has one URL, Karat `KARAT_URL_B`), so timeline
// events and notifications cross processes through Redis `<db>|events` (M4-D10). Test 1 (safe on the live oracle:
// `e2e-` documents of KT Simple with hash names; Comment, ToDo and Notification Log are deleted with the document
// through `delete_doc.py:delete_dynamic_links`):
// - A's comment through Quill appears in B's timeline without a reload (`docinfo_update` `comments` `add`,
//   comment.py:Comment.notify_change);
// - B types `@` in the comment box: Quill mention calls `frappe.desk.search.get_names_for_mentions`
//   (form/controls/text_editor.js get_mention_options, desk/search.py:564-600), the mention list shows, a mention is
//   chosen (a mention of oneself: `make_notification_logs` writes no Notification Log if `for_user == from_user`), and
//   B's comment appears in A's timeline without a reload;
// - A assigns to user_limited through the dialog "Add to ToDo" (`frappe.desk.form.assign_to.add`): the assignment row
//   in B's timeline without a reload (`docinfo_update` `assignment_logs`), the `notification` event to B (Notification
//   Log from the job `make_notification_logs`) raises the count on B's bell (notifications.js
//   setup_notification_listeners), ToDo Open;
// - B closes its assignment from the sidebar (`.complete-btn`, form/sidebar/assign_to.js close_assignment ->
//   `frappe.desk.form.assign_to.close`): ToDo Closed and the row "removed their assignment" in A's timeline without a
//   reload.
// Test 2 (bell): B opens the bell panel (`set_seen_value`, `trigger_indicator_hide`, `get_notification_logs`,
// `get_events`; notifications.js on_open) and then "Mark all as read" (`mark_all_as_read`). This step writes the
// Notification Settings and Notification Logs of a seed user, so on the live oracle only in a run with a restore
// (`requireRestoredRun()`, M5-D5 c).
// OE (E2E_TARGET_KIND=oe) needs `scripts/oracle-sandbox.sh socketio` and `E2E_OE_SOCKETIO_PORT` (the socket.io proxy of
// helpers.ts routeOeSocketIo, S24) because the timeline and the bell depend on realtime.
import { expect, test, type Browser, type BrowserContext, type Page } from "@playwright/test";
import {
  apiAs,
  baseUrlFor,
  eventually,
  login,
  logout,
  requireRestoredRun,
  secondBrowser,
  USER_LIMITED,
  watchErrors,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;
declare const cur_frm: any;

const DT = "KT Simple";
const SLUG = "kt-simple";
const LIMITED = USER_LIMITED.usr;

// Documents created by this spec (deleted in afterAll through the Administrator session) and the sessions closed after
// that.
const created: string[] = [];
let admin: BrowserContext | undefined;
const closers: (() => Promise<void>)[] = [];

test.afterAll(async () => {
  if (admin) {
    const api = await apiAs(admin).catch(() => undefined);
    for (const d of created.splice(0)) await api?.deleteDoc(DT, d);
  }
  for (const close of closers.splice(0)) await close().catch((e: unknown) => console.error(`afterAll: ${String(e)}`));
  admin = undefined;
});

/** Context A (Administrator) on the target URL; its session is closed in afterAll after the documents are deleted. */
async function openA(browser: Browser): Promise<Page> {
  const context = await browser.newContext({ baseURL: baseUrlFor() });
  const page = await context.newPage();
  await login(page);
  admin = context;
  closers.push(async () => {
    await logout(page);
    await context.close();
  });
  return page;
}

/** Context B (user_limited) on the second process. */
async function openB(browser: Browser): Promise<Page> {
  const b = await secondBrowser(browser, USER_LIMITED);
  closers.unshift(b.close);
  return b.page;
}

async function openForm(page: Page, name: string) {
  await page.goto(`/desk/${SLUG}/${name}`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(name);
  await page.waitForFunction(() => frappe?.realtime?.socket?.connected === true, null, { timeout: 20_000 });
}

/** Visible items of the form timeline (form/footer/base_timeline.js), without the row of action buttons. */
function timeline(page: Page) {
  return page.locator(".new-timeline .timeline-items:not(.timeline-actions) > .timeline-item:visible");
}

/** Sends the comment from the Quill comment box that already holds text; returns the `add_comment` status. */
async function submitComment(page: Page): Promise<number> {
  const added = page.waitForResponse((r) => r.url().includes("frappe.desk.form.utils.add_comment"));
  await page.locator(".comment-box .btn-comment").click();
  return (await added).status();
}

/** Bell count in the boot (notifications.js update_count_badge writes `frappe.boot.notification_unread_count`). */
async function unreadCount(page: Page): Promise<number> {
  return page.evaluate(() => Number(frappe.boot.notification_unread_count || 0));
}

/** A assigns the open document to user_limited through the sidebar dialog "Add to ToDo". */
async function assignToLimited(page: Page) {
  await page.locator(".form-sidebar .add-assignment-btn").first().click();
  await expect(page.locator(".modal:visible .modal-title")).toHaveText("Add to ToDo");
  // `cur_dialog` is only set at `shown.bs.modal` (ui/dialog.js), so the dialog is taken from the AssignTo of the form.
  await page.evaluate((u) => cur_frm.assign_to.assign_to.dialog.set_value("assign_to", [u]), LIMITED);
  const assigned = page.waitForResponse((r) => r.url().includes("frappe.desk.form.assign_to.add"));
  await page.locator(".modal:visible .modal-footer .btn-modal-primary").click();
  expect((await assigned).status()).toBe(200);
}

test("two processes: comment, @ mention, assign with notification and ToDo, assign_to.close", { tag: "@M5" }, async ({
  browser,
}) => {
  test.setTimeout(120_000);
  const uniq = `${Date.now()}`;
  const pageA = await openA(browser);
  const pageB = await openB(browser);
  const errorsA = watchErrors(pageA, { allow: [] });
  const errorsB = watchErrors(pageB, { allow: [] });
  const apiA = await apiAs(pageA.context());
  const apiB = await apiAs(pageB.context());

  const title = `e2e-${uniq}-two`;
  const ins = await apiA.call("frappe.client.insert", { doc: { doctype: DT, title } });
  expect(ins.status()).toBe(200);
  const name = (await ins.json()).message.name as string;
  created.push(name);
  await openForm(pageA, name);
  await openForm(pageB, name);

  await test.step("a comment by A through Quill appears in the timeline of B without a reload", async () => {
    const text = `e2e comment A ${uniq}`;
    const editor = pageA.locator(".comment-box .ql-editor");
    await editor.click();
    await editor.fill(text);
    expect(await submitComment(pageA)).toBe(200);
    await eventually(() => expect(timeline(pageA).filter({ hasText: text })).toHaveCount(1), {
      timeout: 5000,
      label: "timeline comment A on A",
    });
    await eventually(() => expect(timeline(pageB).filter({ hasText: text })).toHaveCount(1), {
      timeout: 15_000,
      label: "timeline comment A on B",
    });
  });

  await test.step("B types @ in the comment box: get_names_for_mentions, pick the mention, the comment appears on A", async () => {
    const editor = pageB.locator(".comment-box .ql-editor");
    await editor.click();
    // The mention `source` is debounced by 300 ms (text_editor.js), so the request has the complete term.
    const searched = pageB.waitForResponse(
      (r) =>
        r.url().includes("frappe.desk.search.get_names_for_mentions") &&
        (r.request().postData() ?? r.url()).includes("search_term=Terbatas"),
    );
    await pageB.keyboard.type("@Terbatas");
    const res = await searched;
    expect(res.status()).toBe(200);
    const found = ((await res.json()).message ?? []) as { id: string; value: string }[];
    expect(found.map((m) => m.id)).toContain(LIMITED);
    const item = pageB.locator(".ql-mention-list-container .ql-mention-list-item").filter({ hasText: "User Terbatas" });
    await expect(item).toBeVisible();
    await pageB.keyboard.press("Enter");
    await expect(editor.locator(`.mention[data-id="${LIMITED}"]`)).toHaveCount(1);
    const text = `e2e mention B ${uniq}`;
    await pageB.keyboard.type(text);
    expect(await submitComment(pageB)).toBe(200);
    await eventually(() => expect(timeline(pageA).filter({ hasText: text })).toHaveCount(1), {
      timeout: 15_000,
      label: "timeline comment mention B on A",
    });
    await expect(timeline(pageA).filter({ hasText: text })).toContainText("User Terbatas");
  });

  await test.step("A assigns to B: timeline row and notification on B without a reload, ToDo Open", async () => {
    const before = await unreadCount(pageB);
    await assignToLimited(pageA);
    await expect(pageA.locator(".form-sidebar .assignments .avatar").first()).toBeVisible();
    await eventually(() => expect(timeline(pageB).filter({ hasText: /assigned/i })).not.toHaveCount(0), {
      timeout: 15_000,
      label: "timeline assignment on B",
    });
    // The Notification Log is created by the job `make_notification_logs` (assign_to.py notify_assignment ->
    // enqueue_create_notification); `after_insert` sends `notification` to user B.
    await eventually(async () => expect(await unreadCount(pageB)).toBeGreaterThan(before), {
      timeout: 20_000,
      label: "assignment notification on B",
    });
    await expect(pageB.locator(".notification-count").first()).not.toHaveClass(/hidden/);
    const todo = await apiA.call("frappe.client.get_list", {
      doctype: "ToDo",
      filters: { reference_type: DT, reference_name: name },
      fields: ["allocated_to", "status"],
    });
    expect((await todo.json()).message).toEqual([{ allocated_to: LIMITED, status: "Open" }]);
  });

  await test.step("B closes its assignment from the sidebar (assign_to.close): ToDo Closed, row in the timeline of A", async () => {
    // B's assignment sidebar is not updated through realtime (docinfo `assignments` comes only from getdoc), so B's
    // form is reloaded first.
    await openForm(pageB, name);
    const row = pageB.locator(`.form-sidebar .assignments .dialog-assignment-row[data-user="${LIMITED}"]`);
    await expect(row).toBeVisible();
    const closed = pageB.waitForResponse((r) => r.url().includes("frappe.desk.form.assign_to.close"));
    await row.locator(".complete-btn").click();
    expect((await closed).status()).toBe(200);
    await expect(row).toHaveCount(0);
    await eventually(() => expect(timeline(pageA).filter({ hasText: /removed their assignment/ })).toHaveCount(1), {
      timeout: 15_000,
      label: "timeline assignment close on A",
    });
    const todo = await apiB.call("frappe.client.get_list", {
      doctype: "ToDo",
      filters: { reference_type: DT, reference_name: name },
      fields: ["allocated_to", "status"],
    });
    expect((await todo.json()).message).toEqual([{ allocated_to: LIMITED, status: "Closed" }]);
  });

  expect(errorsA).toEqual([]);
  expect(errorsB).toEqual([]);
});

test("bell of B: notification panel (set_seen_value, trigger_indicator_hide, get_events) and mark all as read", {
  tag: "@M5",
}, async ({ browser }) => {
  requireRestoredRun("the bell and mark_all_as_read write Notification Settings/Log of a seed user (M5-D5 c)");
  test.setTimeout(120_000);
  const uniq = `${Date.now()}`;
  const pageA = await openA(browser);
  const pageB = await openB(browser);
  const errorsA = watchErrors(pageA, { allow: [] });
  const errorsB = watchErrors(pageB, { allow: [] });
  const apiA = await apiAs(pageA.context());
  const apiB = await apiAs(pageB.context());

  const title = `e2e-${uniq}-bell`;
  const ins = await apiA.call("frappe.client.insert", { doc: { doctype: DT, title } });
  expect(ins.status()).toBe(200);
  const name = (await ins.json()).message.name as string;
  created.push(name);
  await openForm(pageA, name);
  await openForm(pageB, name);

  await test.step("an assign by A raises the bell count of B through the notification event", async () => {
    const before = await unreadCount(pageB);
    await assignToLimited(pageA);
    await eventually(async () => expect(await unreadCount(pageB)).toBeGreaterThan(before), {
      timeout: 20_000,
      label: "assignment notification on B (bell)",
    });
    await expect(pageB.locator(".notification-count").first()).not.toHaveClass(/hidden/);
  });

  await test.step("B opens the bell panel: set_seen_value, trigger_indicator_hide, get_events, unread item", async () => {
    const seen = pageB.waitForResponse((r) =>
      r.url().includes("frappe.desk.doctype.notification_settings.notification_settings.set_seen_value"),
    );
    const hide = pageB.waitForResponse((r) =>
      r.url().includes("frappe.desk.doctype.notification_log.notification_log.trigger_indicator_hide"),
    );
    const events = pageB.waitForResponse((r) => r.url().includes("frappe.desk.doctype.event.event.get_events"));
    await pageB.locator(".sidebar-notification:visible").first().click();
    expect((await seen).status()).toBe(200);
    expect((await hide).status()).toBe(200);
    expect((await events).status()).toBe(200);
    const item = pageB.locator(".notification-item.unread:visible").filter({ hasText: title });
    await expect(item).toHaveCount(1);
    const settings = await apiB.call("frappe.client.get_value", {
      doctype: "Notification Settings",
      filters: LIMITED,
      fieldname: "seen",
    });
    expect(settings.status()).toBe(200);
    expect((await settings.json()).message).toEqual({ seen: 1 });
  });

  await test.step("Mark all as read: the bell count disappears, the Notification Log is read", async () => {
    const marked = pageB.waitForResponse((r) =>
      r.url().includes("frappe.desk.doctype.notification_log.notification_log.mark_all_as_read"),
    );
    await pageB.locator(".mark-all-read:visible").first().click();
    expect((await marked).status()).toBe(200);
    await expect(pageB.locator(".notification-item.unread:visible")).toHaveCount(0);
    await expect.poll(() => unreadCount(pageB)).toBe(0);
    await expect(pageB.locator(".notification-count").first()).toHaveClass(/hidden/);
    const logs = await apiB.call("frappe.client.get_list", {
      doctype: "Notification Log",
      filters: { for_user: LIMITED, document_type: DT, document_name: name },
      fields: ["type", "read"],
    });
    expect((await logs.json()).message).toEqual([{ type: "Assignment", read: 1 }]);
  });

  expect(errorsA).toEqual([]);
  expect(errorsB).toEqual([]);
});
