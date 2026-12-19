// Acceptance 3 sisi Desk M5 (docs/m5/plan.md bagian 3.2 S20 butir "Spec" dan bagian 5.2; K-M5-35: nama berawalan
// desk- supaya masuk proyek `desk`; FR-JOB-3, FR-CLI-10, M5-D9 d dan f, U8 b): Scheduled Job Type, Scheduled Job Log,
// dan indikator scheduler di daftar RQ Job, satu browser Administrator.
// - Form Scheduled Job Type: `scheduled_job_type.json` `actions` (Server Action "Execute" ->
//   `scheduled_job_type.execute_event`, "Skip Next Execution" -> `skip_next_execution`, grup "Actions") dipasang
//   `form.js: setup_doctype_actions`; `execute_action` memanggil `frappe.xcall(action, {doc})`, menyinkronkan dokumen
//   yang dikembalikan, lalu alert "Execute Complete". `execute_event` (`scheduled_job_type.py:197-202`):
//   `frappe.only_for("System Manager")`, `enqueue(force=True)` ke antrean `get_queue_name()`; worker menjalankan
//   `run_scheduled_job` -> `ScheduledJobType.execute` -> `log_status("Start")` (Scheduled Job Log baru bila
//   `create_log`, `last_execution` diisi) lalu `log_status("Complete")`.
// - Daftar Scheduled Job Log: `scheduled_job_log_list.js` `onload` -> `logtypes.js: show_log_retention_message`
//   (`frappe.db.get_value("Logs To Clear", {ref_doctype}, "days", null, "Log Settings")`, pesan ke sidebar daftar yang
//   tersembunyi di v16); indikator baris dari `status` (`model/indicator.js: frappe.get_indicator`, `status,=,<status>`).
// - Daftar RQ Job: `rq_job_list.js` `onload` (Administrator/System Manager): `get_scheduler_status`
//   (`utils/scheduler.py:259-262`) -> indikator "Scheduler: Active" hijau atau "Scheduler: Inactive" merah + tombol
//   "Enable Scheduler" di grup "Actions" -> `frappe.confirm` -> `activate_scheduler` (`utils/scheduler.py:244-255`) ->
//   alert "Enabled Scheduler".
// Langkah tulis (Execute, Enable Scheduler) hanya Karat dan OE (`E2E_TARGET_KIND=oe`, tanpa proses scheduler);
// oracle hidup hanya baca (plan 5.2), juga di jendela gerbang: `activate_scheduler` di oracle hidup akan membangunkan
// container scheduler-nya, yang meng-enqueue semua Scheduled Job Type yang jatuh tempo.
// Data daftar RQ Job (`frappe.desk.reportview.get`/`get_count` DocType virtual, `RQJob.get_list` membaca Redis RQ)
// di luar cakupan spec ini: Karat menjawabnya D-4 S-QUERY-04 (M7 Virtual DocType `SPEC.md:83`), dan baris `Karat M1:`
// di log proses menggagalkan H9 `scripts/e2e-karat.sh`. Request itu dijawab spec sendiri dengan daftar kosong di KEDUA
// target (bukan hanya Karat), jadi yang dibandingkan sama: onload, indikator, menu, dan method scheduler server.
// Sisa tulisan di DB target yang dipulihkan (Karat, OE): `last_execution` Scheduled Job Type `sync_user_settings`,
// `modified` System Settings dan DefaultValue `enable_scheduler` 0 dari pemulihan lewat `frappe.client.set_value`
// (`SystemSettings.on_update` -> `set_defaults`); Scheduled Job Log yang dibuat dihapus.
import { expect, test, type Page, type Route } from "@playwright/test";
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

// Scheduled Job Type yang dipakai: `hooks.py` `scheduler_events` `hourly_maintenance`, `create_log` 1 di snapshot,
// handler di-port Karat (S-META-02 dihapus S20), antrean `long` (`get_queue_name`: frekuensi "Maintenance"), tanpa
// efek di luar `__UserSettings`. Nama hash berbeda per site, jadi dicari lewat `method`.
const METHOD = "frappe.model.utils.user_settings.sync_user_settings";

test.afterEach(async ({ page }) => {
  await logout(page);
});

/**
 * Kelonggaran error konsol hanya untuk OE tanpa proksi socket.io (`E2E_OE_SOCKETIO_PORT`, helpers.ts routeOeSocketIo):
 * socket.io OE di port terpisah tanpa nginx (pola error-log.spec.ts).
 */
function oeAllow(): Allow[] {
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io/] : [];
  return [...allowSocketIo404(), ...oeSocket];
}

/** `doctype` request reportview: query string (GET) atau body JSON/form (QUERY/POST, `frappe.call` v16). */
function reportviewDoctype(url: URL, body: string): string | null {
  const q = url.searchParams.get("doctype");
  if (q !== null) return q;
  try {
    const parsed: unknown = JSON.parse(body);
    if (parsed && typeof parsed === "object" && "doctype" in parsed) return String((parsed as any).doctype);
  } catch {
    // bukan JSON: body form.
  }
  return new URLSearchParams(body).get("doctype");
}

/**
 * Jawab data daftar RQ Job (`reportview.get` -> `[]`, `reportview.get_count` -> `0`, bentuk respons oracle untuk daftar
 * kosong: `reportview.py: compress` mengembalikan data kosong apa adanya) di kedua target; request DocType lain
 * diteruskan. Lihat kepala berkas.
 */
async function answerRqJobListData(page: Page) {
  await page.route(/\/api\/method\/frappe\.desk\.reportview\.(get|get_count)(\?|$)/, async (route: Route) => {
    const req = route.request();
    const url = new URL(req.url());
    if (reportviewDoctype(url, req.postData() ?? "") !== "RQ Job") return route.continue();
    const message = url.pathname.endsWith("get_count") ? 0 : [];
    await route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ message }) });
  });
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

/** Item menu grup tombol `label` di kepala halaman (`page.js: add_inner_button(..., group)`), lalu tutup menunya. */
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

/** Daftar RQ Job selesai dimuat: rute v16 berprefiks workspace (`/desk/system/rq-job`), baris atau keadaan kosong. */
async function openRqJobList(page: Page, { open = true }: { open?: boolean } = {}) {
  if (open) await page.goto("/desk/rq-job");
  await expect(page).toHaveURL(/\/desk\/(system\/)?rq-job(\?|\/view\/list|$)/);
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });
}

function schedulerIndicator(page: Page) {
  return page.locator(".title-area .page-indicator-pill:visible");
}

/** Alert `frappe.show_alert` (`msgprint({alert: true})`): wadah `role="status"` di Desk v16. */
function alert(page: Page, text: string) {
  return page.getByRole("status").filter({ hasText: text });
}

test("Scheduled Job Type, Scheduled Job Log, dan RQ Job: tombol Actions dan indikator scheduler (baca)", {
  tag: "@M5",
}, async ({ page, context }) => {
  await answerRqJobListData(page);
  const errors = watchErrors(page, { allow: oeAllow() });
  await login(page);
  const api = await apiAs(context);
  const sjt = await sjtByMethod(api, METHOD);

  // Form Scheduled Job Type: method, frekuensi, dan dua Server Action di grup "Actions".
  await openSjtForm(page, sjt.name);
  await expect(page.locator('.frappe-control[data-fieldname="method"]:visible')).toContainText(METHOD);
  await expect(page.locator('.frappe-control[data-fieldname="frequency"]:visible')).toContainText(sjt.frequency);
  expect(await innerGroupItems(page, "Actions")).toEqual(["Execute", "Skip Next Execution"]);

  // Daftar Scheduled Job Log ber-filter Scheduled Job Type. Pesan retensi `show_log_retention_message` ditempel ke
  // `cur_list.page.sidebar` yang tersembunyi di tata letak Desk v16 (sidebar workspace), jadi hanya request-nya yang
  // ikut diperiksa lewat `watchErrors`.
  await page.goto(`/desk/scheduled-job-log?scheduled_job_type=${encodeURIComponent(sjt.name)}`);
  await expect(page).toHaveURL(/\/desk\/(system\/)?scheduled-job-log/);
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });

  // Daftar RQ Job: snapshot `enable_scheduler` 0 -> "Scheduler: Inactive" merah dan tombol Enable Scheduler.
  await openRqJobList(page);
  await expect(schedulerIndicator(page)).toHaveText("Scheduler: Inactive");
  await expect(schedulerIndicator(page)).toHaveAttribute("data-theme", "red");
  expect(await innerGroupItems(page, "Actions")).toEqual(["Remove Failed Jobs", "Enable Scheduler"]);
  expect(await schedulerStatus(api)).toBe("inactive");
  expect(errors).toEqual([]);
});

test("Scheduled Job Type: Execute, job dikerjakan worker, Scheduled Job Log Complete", { tag: "@M5" }, async ({
  page,
  context,
}) => {
  test.skip(isLiveOracle(), "oracle hidup hanya baca (plan 5.2): Execute meng-enqueue job dan menulis Scheduled Job Log");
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

    // Worker (`karat worker`/`bench worker`) menjalankan `run_scheduled_job`: tepat satu Scheduled Job Log baru,
    // berakhir Complete (status antara "Start" ditulis `db_set` tanpa validasi opsi).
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

    // Daftar Scheduled Job Log ber-filter Scheduled Job Type: baris log baru berindikator Complete.
    await page.goto(`/desk/scheduled-job-log?scheduled_job_type=${encodeURIComponent(sjt.name)}`);
    const row = page.locator(".list-row-container:visible", { has: page.locator(`a[data-name="${log.name}"]`) });
    await expect(row).toHaveCount(1, { timeout: 15_000 });
    await expect(row.locator('.filterable[data-filter^="status,"]:visible').first()).toHaveText("Complete");

    // Form Scheduled Job Type sesudah job: `last_execution` diisi `log_status("Start")`.
    await openSjtForm(page, sjt.name);
    await expect(page.locator('.frappe-control[data-fieldname="last_execution"]:visible .control-value')).not.toHaveText(
      "",
    );
    expect(errors).toEqual([]);
  } finally {
    // Juga log yang dibuat run yang gagal sebelum poll (job mungkin sudah dikerjakan worker).
    const left = (await sjlRows(api, sjt.name)).filter((r) => !before.has(r.name)).map((r) => r.name);
    for (const n of new Set([...created, ...left])) await api.deleteDoc("Scheduled Job Log", n);
  }
});

test("RQ Job: Enable Scheduler mengaktifkan scheduler, indikator menjadi Scheduler: Active", { tag: "@M5" }, async ({
  page,
  context,
}) => {
  test.skip(
    isLiveOracle(),
    "oracle hidup hanya baca (plan 5.2): activate_scheduler membangunkan container scheduler oracle hidup",
  );
  await answerRqJobListData(page);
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

    // Muat ulang: indikator hijau, tombol Enable Scheduler tidak dipasang lagi.
    await page.reload();
    await openRqJobList(page, { open: false });
    await expect(schedulerIndicator(page)).toHaveText("Scheduler: Active");
    await expect(schedulerIndicator(page)).toHaveAttribute("data-theme", "green");
    expect(await innerGroupItems(page, "Actions")).toEqual(["Remove Failed Jobs"]);
    expect(errors).toEqual([]);
  } finally {
    // Pulihkan `enable_scheduler` 0 (scheduler snapshot), supaya spec lain di DB yang sama (antrean Submission Queue
    // `queue_in_background` hanya bila scheduler aktif) tidak terpengaruh.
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
