// Acceptance 3 of M5, Desk side (docs/m5/plan.md section 3.2 S20 item "Spec" and section 5.2; K-M5-35: the name starts
// with desk- so that it is in the project `desk`; FR-JOB-3, FR-CLI-10, M5-D9 d and f, U8 b): Scheduled Job Type,
// Scheduled Job Log, and the scheduler indicator in the RQ Job list, one Administrator browser.
// - The Scheduled Job Type form: `scheduled_job_type.json` `actions` (Server Action "Execute" ->
//   `scheduled_job_type.execute_event`, "Skip Next Execution" -> `skip_next_execution`, group "Actions") are set up by
//   `form.js: setup_doctype_actions`; `execute_action` calls `frappe.xcall(action, {doc})`, syncs the returned
//   document, then the alert "Execute Complete". `execute_event` (`scheduled_job_type.py:197-202`):
//   `frappe.only_for("System Manager")`, `enqueue(force=True)` to the queue `get_queue_name()`; the worker runs
//   `run_scheduled_job` -> `ScheduledJobType.execute` -> `log_status("Start")` (a new Scheduled Job Log if
//   `create_log`, `last_execution` is set) and then `log_status("Complete")`.
// - The Scheduled Job Log list: `scheduled_job_log_list.js` `onload` -> `logtypes.js: show_log_retention_message`
//   (`frappe.db.get_value("Logs To Clear", {ref_doctype}, "days", null, "Log Settings")`, a message in the list sidebar
//   that is hidden in v16); the row indicator from `status` (`model/indicator.js: frappe.get_indicator`,
//   `status,=,<status>`).
// - The RQ Job list: `rq_job_list.js` `onload` (Administrator/System Manager): `get_scheduler_status`
//   (`utils/scheduler.py:259-262`) -> a green indicator "Scheduler: Active" or a red "Scheduler: Inactive" + the button
//   "Enable Scheduler" in the group "Actions" -> `frappe.confirm` -> `activate_scheduler`
//   (`utils/scheduler.py:244-255`) -> alert "Enabled Scheduler".
// The writing steps (Execute, Enable Scheduler) only on Karat and OE (`E2E_TARGET_KIND=oe`, without a scheduler
// process); the live oracle is read only (plan 5.2), also in the gate window: `activate_scheduler` on the live oracle
// would wake up its scheduler container, which enqueues every Scheduled Job Type that is due. The rows of the
// RQ Job list differ per target (each server has its own queue), so this spec only checks that the list loads without an
// error; the rows are tested in `crates/karat-cli/tests/m7_rq_job_db.rs` (K-M7-5). What stays written in the DB of a
// restored target (Karat, OE): `last_execution` of the Scheduled Job Type `sync_user_settings`, `modified` of System
// Settings and the DefaultValue `enable_scheduler` 0 from the reset through `frappe.client.set_value`
// (`SystemSettings.on_update` -> `set_defaults`); the Scheduled Job Logs created are deleted.
import { expect, test, type Page } from "@playwright/test";
import {
  allowSocketIo404,
  apiAs,
  isLiveOracle,
  login,
  logout,
  oeWithoutSocketIo,
  watchErrors,
  type Allow,
  type Api,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;

// The Scheduled Job Type used: `hooks.py` `scheduler_events` `hourly_maintenance`, `create_log` 1 in the snapshot,
// handler ported to Karat (S-META-02 removed in S20), queue `long` (`get_queue_name`: frequency "Maintenance"), no
// effect outside `__UserSettings`. The hash name differs per site, so it is looked up through `method`.
const METHOD = "frappe.model.utils.user_settings.sync_user_settings";

test.afterEach(async ({ page }) => {
  await logout(page);
});

/**
 * Console error leniency only for an OE without a socket.io proxy (`E2E_OE_SOCKETIO_PORT`, helpers.ts routeOeSocketIo):
 * the socket.io of OE is on a separate port without nginx (the pattern of error-log.spec.ts).
 */
function oeAllow(): Allow[] {
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io/] : [];
  return [...allowSocketIo404(), ...oeSocket];
}

type Sjt = { name: string; create_log: number; frequency: string };

async function sjtByMethod(api: Api, method: string): Promise<Sjt> {
  const filters = encodeURIComponent(JSON.stringify([["method", "=", method]]));
  const fields = encodeURIComponent(JSON.stringify(["name", "create_log", "frequency"]));
  const res = await api.get(`/api/resource/Scheduled Job Type?filters=${filters}&fields=${fields}`);
  expect(res.status(), await res.text()).toBe(200);
  const rows = ((await res.json()) as { data: Sjt[] }).data;
  expect(rows, `Scheduled Job Type ${method}`).toHaveLength(1);
  const sjt = rows[0] as Sjt;
  expect(sjt.create_log, "create_log snapshot").toBe(1);
  return sjt;
}

type Sjl = { name: string; status: string };

async function sjlRows(api: Api, sjt: string): Promise<Sjl[]> {
  const filters = encodeURIComponent(JSON.stringify([["scheduled_job_type", "=", sjt]]));
  const fields = encodeURIComponent(JSON.stringify(["name", "status"]));
  const res = await api.get(`/api/resource/Scheduled Job Log?filters=${filters}&fields=${fields}&limit_page_length=0`);
  expect(res.status(), await res.text()).toBe(200);
  return ((await res.json()) as { data: Sjl[] }).data;
}

async function schedulerStatus(api: Api): Promise<string> {
  const res = await api.get("/api/method/frappe.utils.scheduler.get_scheduler_status");
  expect(res.status(), await res.text()).toBe(200);
  return ((await res.json()) as { message: { status: string } }).message.status;
}

async function openSjtForm(page: Page, name: string) {
  await page.goto(`/desk/scheduled-job-type/${name}`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name ?? null), { timeout: 15_000 }).toBe(name);
}

/** Menu items of button group `label` in the page head (`page.js: add_inner_button(..., group)`), then closes it. */
async function innerGroupItems(page: Page, label: string): Promise<string[]> {
  await page.locator(`.inner-group-button[data-label="${label}"]:visible`).getByRole("button").click();
  const items = page.getByRole("menuitem");
  await expect(items.first()).toBeVisible();
  const texts = (await items.allInnerTexts()).map((t) => t.trim());
  await page.keyboard.press("Escape");
  await expect(items).toHaveCount(0);
  return texts;
}

async function clickInnerGroupItem(page: Page, label: string, item: string) {
  await page.locator(`.inner-group-button[data-label="${label}"]:visible`).getByRole("button").click();
  await page.getByRole("menuitem", { name: item, exact: true }).click();
}

/** The RQ Job list is loaded: v16 route with the workspace prefix (`/desk/system/rq-job`), rows or the empty state. */
async function openRqJobList(page: Page, { open = true }: { open?: boolean } = {}) {
  if (open) await page.goto("/desk/rq-job");
  await expect(page).toHaveURL(/\/desk\/(system\/)?rq-job(\?|\/view\/list|$)/);
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });
}

function schedulerIndicator(page: Page) {
  return page.locator(".title-area .page-indicator-pill:visible");
}

/** `frappe.show_alert` alert (`msgprint({alert: true})`): the `role="status"` container in Desk v16. */
function alert(page: Page, text: string) {
  return page.getByRole("status").filter({ hasText: text });
}

test("Scheduled Job Type, Scheduled Job Log, and RQ Job: Actions buttons and scheduler indicator (read)", {
  tag: "@M5",
}, async ({ page, context }) => {
  const errors = watchErrors(page, { allow: oeAllow() });
  await login(page);
  const api = await apiAs(context);
  const sjt = await sjtByMethod(api, METHOD);

  // The Scheduled Job Type form: method, frequency, and two Server Actions in the group "Actions".
  await openSjtForm(page, sjt.name);
  await expect(page.locator('.frappe-control[data-fieldname="method"]:visible')).toContainText(METHOD);
  await expect(page.locator('.frappe-control[data-fieldname="frequency"]:visible')).toContainText(sjt.frequency);
  expect(await innerGroupItems(page, "Actions")).toEqual(["Execute", "Skip Next Execution"]);

  // The Scheduled Job Log list filtered by Scheduled Job Type. The retention message of `show_log_retention_message` is
  // put into `cur_list.page.sidebar`, which is hidden in the Desk v16 layout (workspace sidebar), so only its request
  // is checked too, through `watchErrors`.
  await page.goto(`/desk/scheduled-job-log?scheduled_job_type=${encodeURIComponent(sjt.name)}`);
  await expect(page).toHaveURL(/\/desk\/(system\/)?scheduled-job-log/);
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });

  // The RQ Job list: snapshot `enable_scheduler` 0 -> a red "Scheduler: Inactive" and the button Enable Scheduler.
  await openRqJobList(page);
  await expect(schedulerIndicator(page)).toHaveText("Scheduler: Inactive");
  await expect(schedulerIndicator(page)).toHaveAttribute("data-theme", "red");
  expect(await innerGroupItems(page, "Actions")).toEqual(["Remove Failed Jobs", "Enable Scheduler"]);
  expect(await schedulerStatus(api)).toBe("inactive");
  expect(errors).toEqual([]);
});

test("Scheduled Job Type: Execute, the worker runs the job, Scheduled Job Log Complete", { tag: "@M5" }, async ({
  page,
  context,
}) => {
  test.skip(
    isLiveOracle(),
    "the live oracle is read only (plan 5.2): Execute enqueues a job and writes a Scheduled Job Log",
  );
  const errors = watchErrors(page, { allow: oeAllow() });
  await login(page);
  const api = await apiAs(context);
  const sjt = await sjtByMethod(api, METHOD);
  const before = new Set((await sjlRows(api, sjt.name)).map((r) => r.name));
  const created: string[] = [];
  try {
    await openSjtForm(page, sjt.name);
    await clickInnerGroupItem(page, "Actions", "Execute");
    await expect(alert(page, "Execute Complete")).toBeVisible();

    // The worker (`karat worker`/`bench worker`) runs `run_scheduled_job`: exactly one new Scheduled Job Log,
    // which ends as Complete (the intermediate status "Start" is written by `db_set` without option validation).
    let fresh: Sjl[] = [];
    await expect
      .poll(
        async () => {
          fresh = (await sjlRows(api, sjt.name)).filter((r) => !before.has(r.name));
          created.splice(0, created.length, ...fresh.map((r) => r.name));
          return fresh.map((r) => r.status);
        },
        { timeout: 30_000, intervals: [250, 500, 1000] },
      )
      .toEqual(["Complete"]);
    const log = fresh[0] as Sjl;

    // The Scheduled Job Log list filtered by Scheduled Job Type: the new log row has the indicator Complete.
    await page.goto(`/desk/scheduled-job-log?scheduled_job_type=${encodeURIComponent(sjt.name)}`);
    const row = page.locator(".list-row-container:visible", { has: page.locator(`a[data-name="${log.name}"]`) });
    await expect(row).toHaveCount(1, { timeout: 15_000 });
    await expect(row.locator('.filterable[data-filter^="status,"]:visible').first()).toHaveText("Complete");

    // The Scheduled Job Type form after the job: `last_execution` is set by `log_status("Start")`.
    await openSjtForm(page, sjt.name);
    await expect(page.locator('.frappe-control[data-fieldname="last_execution"]:visible .control-value')).not.toHaveText(
      "",
    );
    expect(errors).toEqual([]);
  } finally {
    // Also the logs of a run that failed before the poll (a worker may have done the job already).
    const left = (await sjlRows(api, sjt.name)).filter((r) => !before.has(r.name)).map((r) => r.name);
    for (const n of new Set([...created, ...left])) await api.deleteDoc("Scheduled Job Log", n);
  }
});

test("RQ Job: Enable Scheduler turns the scheduler on, indicator becomes Scheduler: Active", { tag: "@M5" }, async ({
  page,
  context,
}) => {
  test.skip(
    isLiveOracle(),
    "the live oracle is read only (plan 5.2): activate_scheduler wakes the scheduler container of the live oracle",
  );
  const errors = watchErrors(page, { allow: oeAllow() });
  await login(page);
  const api = await apiAs(context);
  expect(await schedulerStatus(api), "scheduler snapshot").toBe("inactive");
  try {
    await openRqJobList(page);
    await expect(schedulerIndicator(page)).toHaveText("Scheduler: Inactive");
    await clickInnerGroupItem(page, "Actions", "Enable Scheduler");
    const modal = page.locator(".modal:visible", { hasText: "Are you sure you want to re-enable scheduler?" });
    await modal.getByRole("button", { name: "Yes" }).click();
    await expect(alert(page, "Enabled Scheduler")).toBeVisible();
    expect(await schedulerStatus(api)).toBe("active");

    // Reload: a green indicator, the button Enable Scheduler is not added any more.
    await page.reload();
    await openRqJobList(page, { open: false });
    await expect(schedulerIndicator(page)).toHaveText("Scheduler: Active");
    await expect(schedulerIndicator(page)).toHaveAttribute("data-theme", "green");
    expect(await innerGroupItems(page, "Actions")).toEqual(["Remove Failed Jobs"]);
    expect(errors).toEqual([]);
  } finally {
    // Resets `enable_scheduler` to 0 (the scheduler of the snapshot), so that other specs on the same DB (the
    // Submission Queue `queue_in_background` only when the scheduler is active) are not affected.
    const res = await api.call("frappe.client.set_value", {
      doctype: "System Settings",
      name: "System Settings",
      fieldname: "enable_scheduler",
      value: 0,
    });
    expect(res.status(), await res.text()).toBe(200);
    expect(await schedulerStatus(api)).toBe("inactive");
  }
});
