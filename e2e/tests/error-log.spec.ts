// FR-JOB-2 (M5 S9, M5-D16 a, docs/m5/plan.md section 5.2): form and list of Error Log.
// - List: `core/doctype/error_log/error_log_list.js` `get_indicator` (`seen` -> green "Seen" `seen,=,1`, otherwise
//   red "Not Seen" `seen,=,0`), `add_fields: ["seen"]`.
// - Form: `ErrorLog.onload` (`error_log.py`:
//   `if not self.seen and not frappe.flags.read_only: self.db_set("seen", 1, update_modified=0); frappe.db.commit()`)
//   through `getdoc`; `error_log.js` `refresh`: the button "Show Similar Errors"
//   (`frappe.set_route("List", "Error Log", {fingerprint})`) and `render_fingerprint_stats` (GET
//   `get_fingerprint_stats`, the cards Occurrences/First Seen/Last Seen and a 30-day timeline).
// Two `e2e-<uniq>` Error Logs with the same fingerprint are created through the Administrator API and then deleted.
// Oracle (live and OE): the resulting Deleted Documents are deleted too (M5-D5 b: an `e2e-` Error Log only if it is
// deleted together with its Deleted Document, a MyISAM table). Karat: Deleted Document is `Internal` (delete is D-4)
// and the `e2e-karat` DB is restored in every run, so they are left. The file name follows plan section 5.2; the
// Playwright project that includes it was added by the integration owner (S24) in `playwright.config.ts` (the project
// `desk` only has `desk-*.spec.ts`).
import { expect, test, type Page } from "@playwright/test";
import { TARGET, allowSocketIo404, apiAs, login, logout, oeWithoutSocketIo, watchErrors, type Api } from "./helpers";

test.afterEach(async ({ page }) => {
  await logout(page);
});

async function insertErrorLog(api: Api, method: string, fingerprint: string): Promise<string> {
  const res = await api.call("frappe.client.insert", {
    doc: { doctype: "Error Log", method, error: `content of ${method}`, fingerprint },
  });
  expect(res.status(), await res.text()).toBe(200);
  const body = (await res.json()) as { message: { name: string } };
  return body.message.name;
}

/**
 * The Error Log list is loaded. Desk v16 rewrites the route to `/desk/system/error-log` (prefix of the module
 * workspace), so `waitListLoaded` (`/desk/<slug>`) is not used; waits for rows (`.list-row-container`) or the empty
 * state.
 */
async function waitErrorLogList(page: Page) {
  await expect(page).toHaveURL(/\/desk\/(system\/)?error-log(\?|\/view\/list|$)/);
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });
}

/** Deletes the Error Logs, then (oracle) their Deleted Documents; 404 = already gone. */
async function cleanup(api: Api, names: string[]) {
  for (const n of names) await api.deleteDoc("Error Log", n);
  if (TARGET === "karat" || names.length === 0) return;
  const filters = JSON.stringify([
    ["deleted_doctype", "=", "Error Log"],
    ["deleted_name", "in", names],
  ]);
  const res = await api.get(
    `/api/resource/Deleted Document?filters=${encodeURIComponent(filters)}&fields=${encodeURIComponent('["name"]')}`,
  );
  expect(res.status()).toBe(200);
  const rows = ((await res.json()) as { data: { name: string }[] }).data;
  for (const r of rows) await api.deleteDoc("Deleted Document", r.name);
}

test("Error Log: Not Seen, then Seen, Show Similar Errors, statistics panel", { tag: "@M5" }, async ({ page, context }) => {
  // OE (`E2E_TARGET_KIND=oe`) without a socket.io proxy (`E2E_OE_SOCKETIO_PORT`, helpers.ts routeOeSocketIo): the
  // socket.io of OE runs on a separate port (without nginx), so Desk's realtime client cannot connect; an OE artifact,
  // not behaviour of the target. The live oracle, Karat and OE with a proxy do not get this leniency.
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io/] : [];
  const errors = watchErrors(page, { allow: [...allowSocketIo404(), ...oeSocket] });
  await login(page);
  const api = await apiAs(context);
  const uniq = `e2e-${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}-els`;
  const fingerprint = `${uniq}-fp`;
  const names: string[] = [];
  try {
    names.push(await insertErrorLog(api, `${uniq}-a`, fingerprint));
    names.push(await insertErrorLog(api, `${uniq}-b`, fingerprint));

    // The list filtered by fingerprint: both are "Not Seen".
    await page.goto(`/desk/error-log?fingerprint=${encodeURIComponent(fingerprint)}`);
    await waitErrorLogList(page);
    const row = (suffix: string) => page.locator(".list-row-container", { hasText: `${uniq}-${suffix}` });
    // The indicator `frappe.ui.badge.html` (`list_view.js:get_indicator_html`) with `data-filter` from `get_indicator`;
    // a row renders the badge twice (subject column and status column), both the same.
    const indicator = (suffix: string) => row(suffix).locator('.filterable[data-filter^="seen,"]:visible').first();
    await expect(indicator("a")).toHaveText("Not Seen");
    await expect(indicator("b")).toHaveText("Not Seen");

    // The form of Error Log a: onload marks it as seen; the fingerprint statistics panel (2 occurrences).
    await page.goto(`/desk/error-log/${names[0]}`);
    const stats = page.locator(".fingerprint-stats");
    await expect(stats).toBeVisible({ timeout: 15_000 });
    const card = stats.locator(".fingerprint-stat-card").filter({ hasText: "Occurrences" });
    await expect(card.locator(".fingerprint-stat-value")).toHaveText("2");
    await expect(stats.locator(".fingerprint-stat-label", { hasText: "First Seen" })).toBeVisible();
    await expect(stats.locator(".fingerprint-stat-label", { hasText: "Last Seen" })).toBeVisible();
    await expect(stats.locator(".fingerprint-timeline")).toBeVisible();

    // "Show Similar Errors": the list filtered by fingerprint, a is now "Seen", b is still "Not Seen".
    await page.getByRole("button", { name: "Show Similar Errors" }).click();
    await waitErrorLogList(page);
    // Only the two Error Logs with this fingerprint (other row containers on the page, e.g. placeholders, do not
    // contain `uniq`).
    await expect(page.locator(".list-row-container:visible", { hasText: uniq })).toHaveCount(2);
    await expect(indicator("a")).toHaveText("Seen");
    await expect(indicator("b")).toHaveText("Not Seen");
    expect(errors).toEqual([]);
  } finally {
    await cleanup(api, names);
  }
});
