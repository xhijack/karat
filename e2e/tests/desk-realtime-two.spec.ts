// Acceptance 2 M4 (docs/m4/plan.md M4-D2 item 2, S12; gaps C6/C7; docs/m4/realtime.md 2.5): two Desk browsers. A =
// Administrator at the target URL, B = user_limited at the URL of the second process (`requireSecondProcess()`: the
// oracle has one URL, Karat `KARAT_URL_B` port 8023), so events cross processes through Redis `<db>|events` (M4-D10):
// - list: B saves a new document, A's list view (`doctype_subscribe`) receives `list_update` and then loads its row;
// - form: B saves a document that is open and clean in A, A receives `doc_update` and then runs `getdoc` again;
// - `doc_viewers` in one process (C6, DEV-33): browser B2 (user_limited) at URL A opens the same form, A and B2
//   receive `users` with both of them;
// - attachment (C7): A uploads an attachment, B receives `docinfo_update` `attachment_logs` and its timeline grows.
// Live oracle (M4-D4 b, d): the hash-named DocType `KT Attach`, title `e2e-<uniq>`, unique file content, everything
// deleted in afterAll (first the File, then the documents). The spec opens no workspace.
import { expect, test, type Browser, type BrowserContext, type Page } from "@playwright/test";
import {
  apiAs,
  baseUrlFor,
  collectSocketFrames,
  login,
  logout,
  requireSecondProcess,
  TARGET,
  USER_LIMITED,
  watchErrors,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;
declare const cur_frm: any;

const DT = "KT Attach";
const SLUG = "kt-attach";

// Documents and files created by this spec (deleted in afterAll through context A).
const created: { docs: string[]; files: string[] } = { docs: [], files: [] };
let cleanup: BrowserContext | undefined;

async function newContext(browser: Browser, baseURL: string): Promise<BrowserContext> {
  return browser.newContext({ baseURL });
}

async function waitSocket(page: Page) {
  await page.waitForFunction(() => frappe?.realtime?.socket?.connected === true, null, { timeout: 20_000 });
}

/** Opens a form, waits for the document and the socket connection (the form sends `doc_subscribe` and `doc_open`). */
async function openForm(page: Page, name: string) {
  await page.goto(`/desk/${SLUG}/${name}`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(name);
  await waitSocket(page);
}

// Logged-in pages; their sessions are closed (POST logout with the CSRF token) in afterAll, also after a failed test
// (K-G2-2, review G1 B-9), before their contexts are closed.
const sessions: Page[] = [];

test.afterAll(async () => {
  if (cleanup) {
    const api = await apiAs(cleanup);
    for (const f of created.files) await api.deleteDoc("File", f);
    for (const d of created.docs) await api.deleteDoc(DT, d);
  }
  for (const p of sessions) await logout(p);
  for (const p of sessions.splice(0)) await p.context().close().catch(() => undefined);
  await cleanup?.close().catch(() => undefined);
});

test("two processes: list_update, doc_update, doc_viewers one process, attachment", { tag: "@M4" }, async ({
  browser,
}) => {
  const urlA = baseUrlFor();
  const urlB = requireSecondProcess();
  const uniq = `${Date.now()}`;

  const ctxA = await newContext(browser, urlA);
  cleanup = ctxA;
  const ctxB = await newContext(browser, urlB);
  const ctxB2 = await newContext(browser, urlA);
  const pageA = await ctxA.newPage();
  const pageB = await ctxB.newPage();
  const pageB2 = await ctxB2.newPage();
  // No allowed console errors in the three browsers (socket.io polling and then websocket are clean on the oracle).
  const errorsA = watchErrors(pageA, { allow: [] });
  const errorsB = watchErrors(pageB, { allow: [] });
  const errorsB2 = watchErrors(pageB2, { allow: [] });
  const framesA = collectSocketFrames(pageA);
  const framesB = collectSocketFrames(pageB);
  const framesB2 = collectSocketFrames(pageB2);
  const hostB = new URL(urlB).host;
  const socketsB: string[] = [];
  pageB.on("request", (r) => {
    if (r.url().includes("/socket.io/")) socketsB.push(new URL(r.url()).host);
  });
  pageB.on("websocket", (ws) => socketsB.push(new URL(ws.url()).host));

  sessions.push(pageA, pageB, pageB2);
  await login(pageA);
  await login(pageB, USER_LIMITED);
  const apiB = await apiAs(ctxB);

  await test.step("list: a new document of B appears in the list view of A through list_update", async () => {
    await pageA.goto(`/desk/${SLUG}`);
    await waitSocket(pageA);
    await framesA.waitFor("doctype_subscribe", { dir: "out", where: (f) => f.args[0] === DT });
    // `doctype_subscribe` is sent by `ListView.setup_events` -> `setup_realtime_updates` before the first list load
    // (`BaseList.refresh`, `frappe.desk.reportview.get`) is done. If that first load starts before B's insert is
    // committed but its answer arrives after `process_document_refreshes` (debounce 2 s) has rendered the new row,
    // `prepare_data` (`start === 0`) replaces `this.data` and the new row is lost
    // (`frappe/public/js/frappe/list/ list_view.js`, `base_list.js`). Flake of the S18b closing run `20261213T005408Z`
    // (`e2e-oracle`, oracle cold after the restore, parallel with the stage `rust`): `list_update` was received, the
    // row never showed. The new insert is sent after the first load has been rendered, as in `desk-realtime.spec.ts`.
    await expect(pageA.locator(".list-row-container, .no-result").first()).toBeVisible({ timeout: 15_000 });
    const title = `e2e-${uniq}-list`;
    const res = await apiB.call("frappe.client.insert", { doc: { doctype: DT, title } });
    expect(res.status()).toBe(200);
    const name = (await res.json()).message.name as string;
    created.docs.push(name);
    await framesA.waitFor("list_update", { where: (f) => (f.args[0] as any)?.name === name, timeout: 15_000 });
    await expect(pageA.locator(".list-row-container").filter({ hasText: title })).toBeVisible({ timeout: 15_000 });
  });

  const title = `e2e-${uniq}-form`;
  const insA = await (await apiAs(ctxA)).call("frappe.client.insert", { doc: { doctype: DT, title } });
  expect(insA.status()).toBe(200);
  const doc = (await insA.json()).message.name as string;
  created.docs.push(doc);

  await test.step("form: a save by B reloads the clean form of A through doc_update", async () => {
    await openForm(pageA, doc);
    await framesA.waitFor("doc_subscribe", { dir: "out", where: (f) => f.args[1] === doc });
    const res = await apiB.call("frappe.client.set_value", {
      doctype: DT,
      name: doc,
      fieldname: "title",
      value: `${title}-b`,
    });
    expect(res.status()).toBe(200);
    await framesA.waitFor("doc_update", { where: (f) => (f.args[0] as any)?.name === doc, timeout: 15_000 });
    await expect.poll(() => pageA.evaluate(() => cur_frm?.doc?.title), { timeout: 15_000 }).toBe(`${title}-b`);
  });

  await test.step("doc_viewers: B2 in the same process as A opens the same form", async () => {
    await login(pageB2, USER_LIMITED);
    await openForm(pageB2, doc);
    const both = (f: { args: unknown[] }) => {
      const users = ((f.args[0] as any)?.users ?? []) as string[];
      return (f.args[0] as any)?.docname === doc && users.includes("Administrator") && users.includes(USER_LIMITED.usr);
    };
    await framesA.waitFor("doc_viewers", { where: both, timeout: 15_000 });
    await framesB2.waitFor("doc_viewers", { where: both, timeout: 15_000 });
  });

  await test.step("attachment: an upload by A shows in the form timeline of B through docinfo_update", async () => {
    await openForm(pageB, doc);
    await framesB.waitFor("doc_subscribe", { dir: "out", where: (f) => f.args[1] === doc });
    const fileName = `e2e-${uniq}-rt.txt`;
    const api = await apiAs(ctxA);
    const res = await ctxA.request.post("/api/method/upload_file", {
      headers: { "X-Frappe-CSRF-Token": api.csrf, Accept: "application/json" },
      multipart: {
        file: { name: fileName, mimeType: "text/plain", buffer: Buffer.from(`e2e ${uniq} realtime two processes\n`) },
        doctype: DT,
        docname: doc,
        is_private: "1",
      },
    });
    expect(res.status()).toBe(200);
    created.files.unshift((await res.json()).message.name as string);
    await framesB.waitFor("docinfo_update", {
      where: (f) => (f.args[0] as any)?.key === "attachment_logs" && JSON.stringify(f.args[0]).includes(fileName),
      timeout: 15_000,
    });
    await expect(pageB.locator(".new-timeline").getByText(fileName).first()).toBeVisible({ timeout: 15_000 });
  });

  if (TARGET === "karat") {
    // B's socket.io requests go to the second process (KARAT_URL_B), not to process A.
    expect(socketsB.length).toBeGreaterThan(0);
    expect(socketsB.every((h) => h === hostB)).toBe(true);
  }
  expect(errorsA).toEqual([]);
  expect(errorsB).toEqual([]);
  expect(errorsB2).toEqual([]);
});
