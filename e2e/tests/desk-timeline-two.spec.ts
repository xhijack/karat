// Acceptance 4 M5 dua proses (docs/m5/decisions.md M5-D2 butir 4; docs/m5/plan.md bagian 3.2 S19 dan tabel spec
// `desk-timeline-two`; timeline.md 7.3). A = Administrator di URL target, B = user_limited di URL proses kedua
// (`secondBrowser`/`requireSecondProcess()`: oracle satu URL, Karat `KARAT_URL_B`), sehingga event timeline dan
// notifikasi lintas proses lewat Redis `<db>|events` (M4-D10).
// Tes 1 (aman di oracle hidup: dokumen `e2e-` KT Simple ber-nama hash; Comment, ToDo, dan Notification Log ikut
// terhapus bersama dokumen lewat `delete_doc.py:delete_dynamic_links`):
// - comment A lewat Quill muncul di timeline B tanpa reload (`docinfo_update` `comments` `add`,
//   comment.py:Comment.notify_change);
// - B mengetik `@` di kotak komentar: Quill mention memanggil `frappe.desk.search.get_names_for_mentions`
//   (form/controls/text_editor.js get_mention_options, desk/search.py:564-600), daftar mention tampil, mention dipilih
//   (mention diri sendiri: `make_notification_logs` tidak menulis Notification Log bila `for_user == from_user`), dan
//   comment B muncul di timeline A tanpa reload;
// - A meng-assign ke user_limited lewat dialog "Add to ToDo" (`frappe.desk.form.assign_to.add`): baris assignment di
//   timeline B tanpa reload (`docinfo_update` `assignment_logs`), event `notification` ke B (Notification Log dari job
//   `make_notification_logs`) menaikkan hitungan lonceng B (notifications.js setup_notification_listeners), ToDo Open;
// - B menutup assignment-nya dari sidebar (`.complete-btn`, form/sidebar/assign_to.js close_assignment ->
//   `frappe.desk.form.assign_to.close`): ToDo Closed dan baris "removed their assignment" di timeline A tanpa reload.
// Tes 2 (lonceng): B membuka panel lonceng (`set_seen_value`, `trigger_indicator_hide`, `get_notification_logs`,
// `get_events`; notifications.js on_open) lalu "Mark all as read" (`mark_all_as_read`). Langkah ini menulis
// Notification Settings dan Notification Log user seed, jadi di oracle hidup hanya di run berpemulihan
// (`requireRestoredRun()`, M5-D5 c).
// OE (E2E_TARGET_KIND=oe) butuh `scripts/oracle-sandbox.sh socketio` dan `E2E_OE_SOCKETIO_PORT` (proksi socket.io
// helpers.ts routeOeSocketIo, S24) karena timeline dan lonceng bergantung pada realtime.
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

// Dokumen yang dibuat spec ini (dihapus di afterAll lewat sesi Administrator) dan sesi yang ditutup sesudahnya.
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

/** Konteks A (Administrator) di URL target; sesinya ditutup di afterAll sesudah dokumen dihapus. */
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

/** Konteks B (user_limited) di proses kedua. */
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

/** Item timeline form yang terlihat (form/footer/base_timeline.js), tanpa baris tombol aksi. */
function timeline(page: Page) {
  return page.locator(".new-timeline .timeline-items:not(.timeline-actions) > .timeline-item:visible");
}

/** Kirim komentar dari kotak komentar Quill yang sudah berisi teks; kembalikan status `add_comment`. */
async function submitComment(page: Page): Promise<number> {
  const added = page.waitForResponse((r) => r.url().includes("frappe.desk.form.utils.add_comment"));
  await page.locator(".comment-box .btn-comment").click();
  return (await added).status();
}

/** Hitungan lonceng di boot (notifications.js update_count_badge menulis `frappe.boot.notification_unread_count`). */
async function unreadCount(page: Page): Promise<number> {
  return page.evaluate(() => Number(frappe.boot.notification_unread_count || 0));
}

/** A meng-assign dokumen terbuka ke user_limited lewat dialog sidebar "Add to ToDo". */
async function assignToLimited(page: Page) {
  await page.locator(".form-sidebar .add-assignment-btn").first().click();
  await expect(page.locator(".modal:visible .modal-title")).toHaveText("Add to ToDo");
  // `cur_dialog` baru diisi pada `shown.bs.modal` (ui/dialog.js), jadi dialog diambil dari AssignTo milik form.
  await page.evaluate((u) => cur_frm.assign_to.assign_to.dialog.set_value("assign_to", [u]), LIMITED);
  const assigned = page.waitForResponse((r) => r.url().includes("frappe.desk.form.assign_to.add"));
  await page.locator(".modal:visible .modal-footer .btn-modal-primary").click();
  expect((await assigned).status()).toBe(200);
}

test("dua proses: comment, mention @, assign dengan notifikasi dan ToDo, assign_to.close", { tag: "@M5" }, async ({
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

  await test.step("comment A lewat Quill muncul di timeline B tanpa reload", async () => {
    const text = `e2e komentar A ${uniq}`;
    const editor = pageA.locator(".comment-box .ql-editor");
    await editor.click();
    await editor.fill(text);
    expect(await submitComment(pageA)).toBe(200);
    await eventually(() => expect(timeline(pageA).filter({ hasText: text })).toHaveCount(1), {
      timeout: 5000,
      label: "timeline comment A di A",
    });
    await eventually(() => expect(timeline(pageB).filter({ hasText: text })).toHaveCount(1), {
      timeout: 15_000,
      label: "timeline comment A di B",
    });
  });

  await test.step("B mengetik @ di kotak komentar: get_names_for_mentions, pilih mention, comment muncul di A", async () => {
    const editor = pageB.locator(".comment-box .ql-editor");
    await editor.click();
    // `source` mention di-debounce 300 ms (text_editor.js), jadi permintaan memuat istilah lengkap.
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
      label: "timeline comment mention B di A",
    });
    await expect(timeline(pageA).filter({ hasText: text })).toContainText("User Terbatas");
  });

  await test.step("A meng-assign ke B: baris timeline dan notifikasi di B tanpa reload, ToDo Open", async () => {
    const before = await unreadCount(pageB);
    await assignToLimited(pageA);
    await expect(pageA.locator(".form-sidebar .assignments .avatar").first()).toBeVisible();
    await eventually(() => expect(timeline(pageB).filter({ hasText: /assigned/i })).not.toHaveCount(0), {
      timeout: 15_000,
      label: "timeline assignment di B",
    });
    // Notification Log dibuat job `make_notification_logs` (assign_to.py notify_assignment ->
    // enqueue_create_notification); `after_insert` mengirim `notification` ke user B.
    await eventually(async () => expect(await unreadCount(pageB)).toBeGreaterThan(before), {
      timeout: 20_000,
      label: "notifikasi assignment di B",
    });
    await expect(pageB.locator(".notification-count").first()).not.toHaveClass(/hidden/);
    const todo = await apiA.call("frappe.client.get_list", {
      doctype: "ToDo",
      filters: { reference_type: DT, reference_name: name },
      fields: ["allocated_to", "status"],
    });
    expect((await todo.json()).message).toEqual([{ allocated_to: LIMITED, status: "Open" }]);
  });

  await test.step("B menutup assignment-nya dari sidebar (assign_to.close): ToDo Closed, baris di timeline A", async () => {
    // Sidebar assignment B tidak diperbarui lewat realtime (docinfo `assignments` hanya dari getdoc), jadi form B
    // dimuat ulang lebih dulu.
    await openForm(pageB, name);
    const row = pageB.locator(`.form-sidebar .assignments .dialog-assignment-row[data-user="${LIMITED}"]`);
    await expect(row).toBeVisible();
    const closed = pageB.waitForResponse((r) => r.url().includes("frappe.desk.form.assign_to.close"));
    await row.locator(".complete-btn").click();
    expect((await closed).status()).toBe(200);
    await expect(row).toHaveCount(0);
    await eventually(() => expect(timeline(pageA).filter({ hasText: /removed their assignment/ })).toHaveCount(1), {
      timeout: 15_000,
      label: "timeline assignment close di A",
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

test("lonceng B: panel notifikasi (set_seen_value, trigger_indicator_hide, get_events) dan mark all as read", {
  tag: "@M5",
}, async ({ browser }) => {
  requireRestoredRun("lonceng dan mark_all_as_read menulis Notification Settings/Log user seed (M5-D5 c)");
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

  await test.step("assign dari A menaikkan hitungan lonceng B lewat event notification", async () => {
    const before = await unreadCount(pageB);
    await assignToLimited(pageA);
    await eventually(async () => expect(await unreadCount(pageB)).toBeGreaterThan(before), {
      timeout: 20_000,
      label: "notifikasi assignment di B (lonceng)",
    });
    await expect(pageB.locator(".notification-count").first()).not.toHaveClass(/hidden/);
  });

  await test.step("B membuka panel lonceng: set_seen_value, trigger_indicator_hide, get_events, item unread", async () => {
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

  await test.step("Mark all as read: hitungan lonceng hilang, Notification Log dibaca", async () => {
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
