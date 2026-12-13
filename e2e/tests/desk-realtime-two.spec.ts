// Acceptance 2 M4 (docs/m4/plan.md M4-D2 butir 2, S12; gaps C6/C7; docs/m4/realtime.md 2.5): dua browser Desk.
// A = Administrator di URL target, B = user_limited di URL proses kedua (`requireSecondProcess()`: oracle satu URL,
// Karat `KARAT_URL_B` port 8023), sehingga event lintas proses lewat Redis `<db>|events` (M4-D10):
// - list: B menyimpan dokumen baru, list view A (`doctype_subscribe`) menerima `list_update` lalu memuat barisnya;
// - form: B menyimpan dokumen yang terbuka bersih di A, A menerima `doc_update` lalu `getdoc` ulang;
// - `doc_viewers` satu proses (C6, DEV-33): browser B2 (user_limited) di URL A membuka form yang sama, A dan B2
//   menerima `users` berisi keduanya;
// - lampiran (C7): A mengunggah lampiran, B menerima `docinfo_update` `attachment_logs` dan timeline-nya bertambah.
// Oracle hidup (M4-D4 b, d): DocType bernama hash `KT Attach`, judul `e2e-<uniq>`, isi berkas unik, semua dihapus di
// afterAll (File dulu, lalu dokumen). Spec tidak membuka workspace.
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

// Dokumen dan berkas yang dibuat spec ini (dihapus di afterAll lewat konteks A).
const created: { docs: string[]; files: string[] } = { docs: [], files: [] };
let cleanup: BrowserContext | undefined;

async function newContext(browser: Browser, baseURL: string): Promise<BrowserContext> {
  return browser.newContext({ baseURL });
}

async function waitSocket(page: Page) {
  await page.waitForFunction(() => frappe?.realtime?.socket?.connected === true, null, { timeout: 20_000 });
}

/** Buka form dan tunggu dokumen termuat serta socket tersambung (form mengirim `doc_subscribe` dan `doc_open`). */
async function openForm(page: Page, name: string) {
  await page.goto(`/desk/${SLUG}/${name}`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(name);
  await waitSocket(page);
}

// Halaman yang sudah login; ditutup sesinya (POST logout bertoken CSRF) di afterAll, juga sesudah tes yang gagal
// (K-G2-2, review G1 B-9), sebelum konteksnya ditutup.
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

test("dua proses: list_update, doc_update, doc_viewers satu proses, lampiran", { tag: "@M4" }, async ({ browser }) => {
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
  // Tanpa error console yang diizinkan di ketiga browser (socket.io polling lalu websocket bersih di oracle).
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

  await test.step("list: dokumen baru B muncul di list view A lewat list_update", async () => {
    await pageA.goto(`/desk/${SLUG}`);
    await waitSocket(pageA);
    await framesA.waitFor("doctype_subscribe", { dir: "out", where: (f) => f.args[0] === DT });
    // `doctype_subscribe` dikirim `ListView.setup_events` -> `setup_realtime_updates` sebelum muatan list pertama
    // (`BaseList.refresh`, `frappe.desk.reportview.get`) selesai. Bila muatan pertama itu dimulai sebelum insert B
    // ter-commit tetapi jawabannya tiba sesudah `process_document_refreshes` (debounce 2 dtk) merender baris baru,
    // `prepare_data` (`start === 0`) mengganti `this.data` dan baris baru hilang (`frappe/public/js/frappe/list/
    // list_view.js`, `base_list.js`). Flake run penutupan S18b `20261213T005408Z` (`e2e-oracle`, oracle dingin sesudah
    // pemulihan, paralel dengan tahap `rust`): `list_update` diterima, baris tidak pernah tampil. Insert baru dikirim
    // sesudah muatan pertama dirender, seperti `desk-realtime.spec.ts`.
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

  await test.step("form: simpan oleh B memuat ulang form bersih A lewat doc_update", async () => {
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

  await test.step("doc_viewers: B2 di proses yang sama dengan A membuka form yang sama", async () => {
    await login(pageB2, USER_LIMITED);
    await openForm(pageB2, doc);
    const both = (f: { args: unknown[] }) => {
      const users = ((f.args[0] as any)?.users ?? []) as string[];
      return (f.args[0] as any)?.docname === doc && users.includes("Administrator") && users.includes(USER_LIMITED.usr);
    };
    await framesA.waitFor("doc_viewers", { where: both, timeout: 15_000 });
    await framesB2.waitFor("doc_viewers", { where: both, timeout: 15_000 });
  });

  await test.step("lampiran: unggahan A terlihat di timeline form B lewat docinfo_update", async () => {
    await openForm(pageB, doc);
    await framesB.waitFor("doc_subscribe", { dir: "out", where: (f) => f.args[1] === doc });
    const fileName = `e2e-${uniq}-rt.txt`;
    const api = await apiAs(ctxA);
    const res = await ctxA.request.post("/api/method/upload_file", {
      headers: { "X-Frappe-CSRF-Token": api.csrf, Accept: "application/json" },
      multipart: {
        file: { name: fileName, mimeType: "text/plain", buffer: Buffer.from(`e2e ${uniq} realtime dua proses\n`) },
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
    // Request socket.io B menuju proses kedua (KARAT_URL_B), bukan proses A.
    expect(socketsB.length).toBeGreaterThan(0);
    expect(socketsB.every((h) => h === hostB)).toBe(true);
  }
  expect(errorsA).toEqual([]);
  expect(errorsB).toEqual([]);
  expect(errorsB2).toEqual([]);
});
