import { expect, test, type Page } from "@playwright/test";
import { login, watchErrors } from "./helpers";

// Realtime M1 (docs/m1/misc-realtime.md §2.5-2.7, §5.1): the original Desk client (socketio_client.js) connects to the
// namespace /<boot.sitename>, upgrades to websocket, sends events (doctype_subscribe, doc_subscribe, ping) without
// console errors, and reconnects cleanly. This spec does not check server replies: since M4 (S12, FR-RT-2) the server
// answers `ping` with `pong`, checks the permission of each subscribe, and sends
// `doc_viewers`/`list_update`/`doc_update`; that behaviour is checked by `desk-realtime-two.spec.ts` (@M4),
// `scenarios/desk/realtime/`, and crates/karat-realtime/tests/two_process.rs.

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

test("socket.io: connect, websocket, client event, idle, reconnect without console errors", async ({ page }) => {
  const errors = watchErrors(page);
  const websockets: string[] = [];
  page.on("websocket", (ws) => websockets.push(ws.url()));

  await login(page);
  await waitConnected(page);
  await waitWebsocket(page);

  // Namespace = boot.sitename (misc §2.5 item 2).
  const { nsp, sitename } = await page.evaluate(() => ({
    nsp: frappe.realtime.socket.nsp,
    sitename: frappe.boot.sitename,
  }));
  expect(nsp).toBe(`/${sitename}`);
  expect(websockets.some((u) => u.includes("/socket.io/") && u.includes("transport=websocket"))).toBe(true);

  // The list view sends doctype_subscribe when it opens (list_view.js:setup_realtime_updates).
  await page.goto("/desk/kt-simple");
  await expect(page.locator(".list-row-container").first()).toBeVisible();
  await waitConnected(page);

  // Other client events that Desk uses; without ack (server replies are not checked here).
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

  // Idle: the connection stays alive (the client answers engine.io pings).
  await page.waitForTimeout(5_000);
  expect(await page.evaluate(() => frappe.realtime.socket.connected)).toBe(true);

  // Explicit reconnect (CONNECT again to the same namespace on a new engine).
  await page.evaluate(() => {
    frappe.realtime.socket.disconnect();
    frappe.realtime.socket.connect();
  });
  await waitConnected(page);
  await waitWebsocket(page);

  // Full reload: a new connection from the start (polling, then upgrade).
  await page.reload();
  await expect(page.locator(".list-row-container").first()).toBeVisible();
  await waitConnected(page);
  await page.waitForTimeout(2_000);

  expect(errors).toEqual([]);
});
