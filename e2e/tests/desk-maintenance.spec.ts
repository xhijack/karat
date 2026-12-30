// Acceptance 6 M6 (docs/m6/migrate.md 7.10; docs/m6/plan.md S18): Desk on a site that is held because the new binary
// has not been migrated yet. Run by scripts/m6-acceptance6.sh against `serve` v2 between replacing the binary and
// `karat migrate`:
// - the read-only banner shows (`frappe/public/js/frappe/ui/site_banners.js: setup_site_banners`,
//   `frappe.boot.read_only`);
// - the ToDo form opens without a Save button and its fields cannot be changed (`form/form.js: disable_form`);
// - the Close button (`desk/doctype/todo/todo.js`) is still there as in upstream and saves through `savedocs`: 503 with
//   the dialog of `database/database.py: Database.sql`, and the document on the server does not change.
// The session exists before the site is held (E2E_HELD_SID, created while v1 runs) because a login is a write. Without
// that env the target has no held site (e2e-oracle and e2e-karat runs), so the test is skipped; the evidence is the
// report `release.json`.
import { expect, test } from "@playwright/test";
import { watchErrors } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;

const SID = process.env.E2E_HELD_SID ?? "";
const SAVE = "/api/method/frappe.desk.form.save.savedocs";

test("held site: Desk opens read-only, saving a ToDo is rejected with the read-only message", { tag: "@M6" }, async ({
  context,
  page,
  baseURL,
}) => {
  test.skip(!SID, "needs a held site (E2E_HELD_SID from scripts/m6-acceptance6.sh)");
  await context.addCookies([{ name: "sid", value: SID, url: baseURL ?? "" }]);
  const errors = watchErrors(page, { allow: [/savedocs/, /InReadOnlyMode/] });
  const todo = async (path: string) => {
    const res = await context.request.get(`/api/resource/ToDo${path}`);
    expect(res.status(), `ToDo${path}`).toBe(200);
    return (await res.json()).data;
  };
  const [{ name }] = await todo('?filters=[["status","=","Open"]]&limit_page_length=1');

  await page.goto(`/desk/todo/${name}`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(name);
  await expect(page.locator(".site-banners")).toHaveText(
    "This site is in read-only mode - it is undergoing maintenance or being updated.",
  );
  await expect(page.locator(".page-head:visible .primary-action:visible")).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => cur_frm.fields_dict.priority.disp_status)).toBe("Read");

  const saved = page.waitForResponse((r) => new URL(r.url()).pathname === SAVE);
  await page.locator(".page-head:visible").getByRole("button", { name: "Close", exact: true }).click();
  expect((await saved).status()).toBe(503);
  await expect(page.locator(".modal:visible .modal-title")).toHaveText("In Read Only Mode");
  await expect(page.locator(".modal:visible .modal-body")).toContainText(
    "Site is running in read only mode for maintenance or site update, this action can not be performed right now. Please try again later.",
  );
  expect((await todo(`/${name}`)).status).toBe("Open");
  // The only failure is that save: opening Desk on a held site triggers no other write.
  expect(errors).toEqual([expect.stringMatching(/^503 .*savedocs$/)]);
});
