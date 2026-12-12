import { expect, test, type Page } from "@playwright/test";
import { login, watchErrors } from "./helpers";

// Realtime M1 (docs/m1/misc-realtime.md §2.5-2.7, §5.1): client Desk asli (socketio_client.js) konek ke
// namespace /<boot.sitename>, upgrade ke websocket, mengirim event (doctype_subscribe, doc_subscribe, ping)
// tanpa error console, dan reconnect bersih. Spec ini tidak memeriksa balasan server: sejak M4 (S12, FR-RT-2) server
// membalas `ping` dengan `pong`, memeriksa izin tiap subscribe, dan mengirim `doc_viewers`/`list_update`/`doc_update`;
// perilaku itu diperiksa `desk-realtime-two.spec.ts` (@M4), `scenarios/desk/realtime/`, dan
// crates/karat-realtime/tests/two_process.rs.

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;

async function waitConnected(page: Page) {
  await page.waitForFunction(() => frappe?.realtime?.socket?.connected === true, null, {
    timeout: 20_000,
  });
}

async function waitWebsocket(page: Page) {
  await page.waitForFunction(
    () => frappe.realtime.socket.io.engine?.transport?.name === "websocket",
    null,
    { timeout: 20_000 },
  );
}

test("socket.io: konek, websocket, event client, idle, reconnect tanpa error console", async ({ page }) => {
  const errors = watchErrors(page);
  const websockets: string[] = [];
  page.on("websocket", (ws) => websockets.push(ws.url()));

  await login(page);
  await waitConnected(page);
  await waitWebsocket(page);

  // Namespace = boot.sitename (misc §2.5 butir 2).
  const { nsp, sitename } = await page.evaluate(() => ({
    nsp: frappe.realtime.socket.nsp,
    sitename: frappe.boot.sitename,
  }));
  expect(nsp).toBe(`/${sitename}`);
  expect(websockets.some((u) => u.includes("/socket.io/") && u.includes("transport=websocket"))).toBe(true);

  // List view mengirim doctype_subscribe saat dibuka (list_view.js:setup_realtime_updates).
  await page.goto("/desk/kt-simple");
  await expect(page.locator(".list-row-container").first()).toBeVisible();
  await waitConnected(page);

  // Event client lain yang dipakai Desk; tanpa ack (balasan server tidak diperiksa di sini).
  await page.evaluate(() => {
    frappe.realtime.doc_subscribe("KT Simple", "kt-simple-seed-1");
    frappe.realtime.doc_open("KT Simple", "kt-simple-seed-1");
    frappe.realtime.doc_close("KT Simple", "kt-simple-seed-1");
    frappe.realtime.doc_unsubscribe("KT Simple", "kt-simple-seed-1");
    frappe.realtime.doctype_unsubscribe("KT Simple");
    frappe.realtime.task_subscribe("e2e-task");
    frappe.realtime.task_unsubscribe("e2e-task");
    frappe.realtime.emit("ping");
  });

  // Idle: koneksi tetap hidup (ping engine.io dibalas client).
  await page.waitForTimeout(5_000);
  expect(await page.evaluate(() => frappe.realtime.socket.connected)).toBe(true);

  // Reconnect eksplisit (CONNECT ulang ke namespace yang sama pada engine baru).
  await page.evaluate(() => {
    frappe.realtime.socket.disconnect();
    frappe.realtime.socket.connect();
  });
  await waitConnected(page);
  await waitWebsocket(page);

  // Full reload: koneksi baru dari awal (polling lalu upgrade).
  await page.reload();
  await expect(page.locator(".list-row-container").first()).toBeVisible();
  await waitConnected(page);
  await page.waitForTimeout(2_000);

  expect(errors).toEqual([]);
});
