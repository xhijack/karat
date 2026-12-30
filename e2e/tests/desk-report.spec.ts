// Query Report in Desk (FR-DESK-12; docs/m6/plan.md section 5.2, S13): Administrator opens a Query Report made on the
// site at `/desk/query-report/<name>`, and then the Report Builder of KT Types still opens as before.
// - `query_report.js: load` -> `query_report.get_script` (without a JS file: `frappe.query_reports[..]={}`, filters
//   from the `filters` table of the Report document) and `query_report.run` (filter values are bound, the total row is
//   the last row);
// - the Export menu -> dialog `report_utils.get_export_dialog` -> `make_access_log`, then `query_report.export_query`
//   through `open_url_post` (CSV download). The sort order of the DataTable is sent as `visible_idx`.
// Live oracle: creates a Report and Access Logs, so only in a run with a restore (`requireRestoredRun`, M5-D5 c). Karat
// and OE always. The report name carries a stamp unique per run; it is deleted at the end of the test.
import { readFileSync } from "node:fs";
import { expect, test, type Page, type Response } from "@playwright/test";
import {
  ADMIN,
  allowSocketIo404,
  apiAs,
  closeSession,
  login,
  oeWithoutSocketIo,
  requireRestoredRun,
  watchErrors,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;
declare const cur_list: any;

const stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
const REPORT = `E2E Query Report ${stamp}`;
const QUERY =
  "select name, count, posting_date from `tabKT Types` " +
  "where name in ('ktt-002', 'ktt-004', 'ktt-007', 'ktt-008') and count >= %(minimum)s order by name";

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;
const RUN = "frappe.desk.query_report.run";

type Run = { message: { result: (Record<string, unknown> | unknown[])[]; columns: { fieldname: string }[] } };

/** Cell texts of the column `fieldname` in the display order of the DataTable (without the total row). */
async function shown(page: Page, fieldname: string): Promise<string[]> {
  return page.evaluate((f) => {
    const { datatable } = frappe.query_report;
    const rows: number[] = datatable.bodyRenderer.visibleRowIndices;
    return rows.map((i) => String(frappe.query_report.data[i][f]));
  }, fieldname);
}

test.afterEach(async ({ page }) => {
  await closeSession(page).catch((e: unknown) => console.error(`afterEach: ${String(e)}`));
});

test("Query Report: filter, columns, total, CSV export; Report Builder works", { tag: "@M6" }, async ({ page }) => {
  requireRestoredRun("new Report and export Access Log");
  test.setTimeout(120_000);
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io: xhr poll error/] : [];
  const errors = watchErrors(page, { allow: [...allowSocketIo404(), ...oeSocket] });
  await login(page, ADMIN);
  const api = await apiAs(page.context());

  await test.step("Report document with filter, columns, and total row", async () => {
    const doc = {
      doctype: "Report",
      report_name: REPORT,
      ref_doctype: "KT Types",
      report_type: "Query Report",
      is_standard: "No",
      add_total_row: 1,
      query: QUERY,
      filters: [{ fieldname: "minimum", label: "Minimum", fieldtype: "Int", mandatory: 1, default: "1" }],
      columns: [
        { fieldname: "name", label: "Document", fieldtype: "Link", options: "KT Types", width: "200" },
        { fieldname: "count", label: "Count", fieldtype: "Int", width: "120" },
        { fieldname: "posting_date", label: "Date", fieldtype: "Date", width: "120" },
      ],
    };
    const res = await api.call("frappe.client.insert", { doc });
    expect(res.status(), (await res.text()).slice(0, 500)).toBe(200);
  });

  await test.step("open the report: default filter, columns, rows, total", async () => {
    const script = page.waitForResponse((r) => isMethod(r, "frappe.desk.query_report.get_script"));
    const run = page.waitForResponse((r) => isMethod(r, RUN));
    await page.goto(`/desk/query-report/${encodeURIComponent(REPORT)}`);
    const meta = (await (await script).json()) as { message: { script: string; filters: { fieldname: string }[] } };
    expect(meta.message.filters.map((f) => f.fieldname)).toEqual(["minimum"]);
    expect(meta.message.script).toContain(`frappe.query_reports["${REPORT}"]={}`);
    const res = await run;
    expect(res.status(), (await res.text()).slice(0, 500)).toBe(200);
    const { message } = (await res.json()) as Run;
    expect(message.columns.map((c) => c.fieldname)).toEqual(["name", "count", "posting_date"]);
    expect(message.result.at(-1)).toEqual(["Total", 109, ""]);
    await expect(page.locator(".report-wrapper .dt-header .dt-cell__content", { hasText: "Document" })).toBeVisible();
    await expect.poll(() => shown(page, "name")).toEqual(["ktt-002", "ktt-004", "ktt-007", "ktt-008"]);
    await expect(page.locator(".report-wrapper .dt-footer")).toContainText("109");
  });

  await test.step("a changed filter value runs the report again", async () => {
    const run = page.waitForResponse((r) => isMethod(r, RUN));
    const input = page.locator('.page-form .frappe-control[data-fieldname="minimum"] input');
    await input.fill("5");
    await input.press("Tab");
    const { message } = (await (await run).json()) as Run;
    expect(message.result).toHaveLength(3);
    await expect.poll(() => shown(page, "name")).toEqual(["ktt-004", "ktt-007"]);
    await expect(page.locator(".report-wrapper .dt-footer")).toContainText("107");
  });

  await test.step("the CSV export follows the sort order on screen", async () => {
    await page.evaluate(() => {
      const { datatable } = frappe.query_report;
      const col = datatable.getColumns().find((c: any) => c.fieldname === "count");
      return datatable.sortColumn(col.colIndex, "desc");
    });
    await expect.poll(() => shown(page, "name")).toEqual(["ktt-007", "ktt-004"]);
    await page.evaluate(() => frappe.query_report.export_report());
    const dialog = page.locator(".modal.show").filter({ hasText: "Export Report" });
    await dialog.locator('.frappe-control[data-fieldname="file_format"] select').selectOption("CSV");
    const log = page.waitForResponse((r) =>
      isMethod(r, "frappe.core.doctype.access_log.access_log.make_access_log"),
    );
    const download = page.waitForEvent("download");
    await dialog.locator(".btn-modal-primary").click();
    expect((await log).status(), "make_access_log").toBe(200);
    const file = await download;
    expect(file.suggestedFilename()).toBe(`${REPORT}.csv`);
    const lines = readFileSync(await file.path(), "utf8").trimEnd().split("\r\n");
    expect(lines[0]).toBe('"Document","Count","Date"');
    expect(lines.slice(1).map((l) => l.split(",").slice(0, 2))).toEqual([
      ['"ktt-007"', "100"],
      ['"ktt-004"', "7"],
      ['"Total"', "107.0"],
    ]);
  });

  await test.step("Report Builder of KT Types still works", async () => {
    const get = page.waitForResponse((r) => isMethod(r, "frappe.desk.reportview.get"));
    await page.goto("/desk/kt-types/view/report");
    expect((await get).status(), "reportview.get").toBe(200);
    await expect.poll(() => page.evaluate(() => cur_list?.view_name === "Report" && cur_list.data.length > 0)).toBe(true);
    await expect(page.locator(".report-wrapper .dt-row, .frappe-list .dt-row").first()).toBeVisible();
  });

  await api.deleteDoc("Report", REPORT);
  expect(errors, "console errors").toEqual([]);
});
