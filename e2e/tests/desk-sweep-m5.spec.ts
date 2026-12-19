// Sapuan A7 M5 (docs/m5/plan.md bagian 3.2 S24 dan 5.2; gaps G7; review G4 M4 A7; review-g0 lensa B): membuka form dan
// list DocType M5 (tabel controller `SPEC.md:411`) dan mengklik tombol custom yang aman, sebagai Administrator dan
// `user_limited`. Syarat: nol 5xx (termasuk 501 `Karat M1:`), nol galat konsol, di kedua target. Baris `Karat M1:` di
// log proses Karat juga menggagalkan H9 `scripts/e2e-karat.sh`, jadi tombol yang menuju jalur M6/M7 TIDAK diklik:
// tombolnya diperiksa ada, lalu didaftar di [`JALUR_M6_M7`] beserta ID stub D-4 dan jangkarnya (tes terakhir
// mencocokkan ID itu dengan `docs/stubs.md`).
//
// Tombol dan muatan upstream (frappe v16.63.1):
// - Form User (`core/doctype/user/user.js`): `refresh` -> `frappe.apps.get_apps`, `get_timezones`/`get_module_profile`
//   (`onload`), `frappe.db.get_single_value("LDAP Settings", "enabled")` (System Manager), grup "Permissions" (Set User
//   Permissions -> list User Permission; View Permitted Documents dan View Doctype Permissions -> `query-report`, M6),
//   grup "Password" (Change Password -> `show_change_password_dialog`; Reset Password -> `user.reset_password`,
//   menulis), Impersonate (`setup_impersonation` -> `frappe.prompt`, kirim = `user.impersonate`, menulis).
// - Form Role (`core/doctype/role/role.js`): tab izin `permission_manager.get_permissions`, grup "View" Role
//   Permissions Manager (page `permission-manager`), grup "Action" Replicate Role (dialog).
// - Customize Form (`custom/doctype/customize_form/customize_form.js`): `fetch_to_customize`, grup "Actions" Reset
//   Layout (`frappe.confirm` "Confirm", "No" = tanpa tulis; "Yes" -> `reset_layout`), Reset All Customizations
//   (`frappe.customize_form.confirm`, dialog "Reset To Defaults"; ditutup = tanpa tulis; "Submit" ->
//   `reset_to_defaults`), Trim Table (`get_orphaned_columns`, baca; DocType tanpa kolom yatim -> toast).
// - Scheduled Job Type (`scheduled_job_type.json` `actions`): grup "Actions" Execute dan Skip Next Execution. Execute
//   dijalankan `desk-jobs-scheduler.spec.ts`; di sini Skip Next Execution (langkah tulis).
// - Error Log: list saja di tes baca (form menulis `seen` + commit di `ErrorLog.onload`, error-log.spec.ts).
// - Panel lonceng (`ui/notifications/notifications.js`): `get_notification_logs`, lalu `toggle_seen(true)` ->
//   `notification_settings.set_seen_value` (menulis), jadi hanya di langkah tulis.
// - Kotak komentar: `@` -> `frappe.desk.search.get_names_for_mentions` (form/controls/text_editor.js).
// - Form KT Queued Submit (`queue_in_background`, F12): `form.js` memanggil
//   `frappe.core.doctype.submission_queue.submission_queue.get_latest_submissions`.
// - Halaman www yang ditautkan `/me` (`www/me.html`, plan bagian 7 baris A7): `/update-password` (M5 S18) dibuka dan
//   indikator kekuatan `test_password_strength` dipicu tanpa kirim; `/third_party_apps` (S-WWW-12 c, M7) dan
//   `/update-profile/<user>` (Web Form, S-WWW-12 d, Permanen) hanya diperiksa ada.
//
// Oracle hidup hanya baca (M5-D5): tes baca berjalan di semua target; tes tulis memanggil `requireRestoredRun()`
// (Karat dan OE selalu; oracle hidup hanya di jendela berpemulihan). Sisa tulisan di DB target yang dipulihkan:
// `reset_password_key`/Error Log "Password reset email could not be sent" User `user_perm@example.com`, `seen`
// Notification Settings, `last_execution` Scheduled Job Type `sync_user_settings`, Property Setter KT Simple (tidak ada di
// snapshot, jadi Reset Layout/Reset All tanpa efek baris).
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";
import {
  ADMIN,
  oeWithoutSocketIo,
  USER_LIMITED,
  allowSocketIo404,
  apiAs,
  login,
  logout,
  requireRestoredRun,
  watchErrors,
  type Allow,
  type Api,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;

/**
 * Tombol M5 yang menuju jalur M6/M7 atau non-goal permanen (K-M5-8: D-4 berjangkar, didaftar spec sapuan, tidak
 * diklik). `stub` = baris `docs/stubs.md` yang menjawabnya di Karat; `jangkar` = milestone dan baris SPEC/keputusan;
 * `kunci` (bila ada) = teks yang wajib ada di baris stub itu.
 */
export const JALUR_M6_M7 = [
  {
    layar: "form User (Administrator)",
    tombol: "Permissions > View Permitted Documents",
    method: "frappe.desk.query_report.get_script (Permitted Documents For User)",
    stub: "S-HTTP-02",
    jangkar: "M6 FR-DESK-12 Query Report (SPEC.md:360)",
  },
  {
    layar: "form User (Administrator)",
    tombol: "Permissions > View Doctype Permissions",
    method: "frappe.desk.query_report.get_script (User Doctype Permissions)",
    stub: "S-HTTP-02",
    jangkar: "M6 FR-DESK-12 Query Report (SPEC.md:360)",
  },
  {
    layar: "menu avatar",
    tombol: "Manage Dock",
    method: "frappe.desk.doctype.dock.dock.get_user_dock_layer",
    stub: "S-HTTP-02",
    jangkar: "M6 editor Dock/sidebar (K-b, M4-D19; review-g0 R0B-3, K-M5-8)",
  },
  {
    layar: "kepala sidebar",
    tombol: "Edit Sidebar",
    method: "frappe.desk.doctype.custom_sidebar.custom_sidebar.get_sidebar_layer",
    stub: "S-HTTP-02",
    jangkar: "M6 editor Dock/sidebar (K-b, M4-D19; review-g0 R0B-3, K-M5-8)",
  },
  {
    layar: "/me (tautan halaman www, plan bagian 7 carry-over A7)",
    tombol: "Manage 3rd party apps",
    method: "TemplatePage www/third_party_apps.html (`third_party_apps.py:get_context`)",
    stub: "S-WWW-12",
    jangkar: "M7 OAuth provider (SPEC.md:81), S-WWW-12 bagian (c)",
    kunci: "/third_party_apps",
  },
  {
    layar: "/me (tautan halaman www)",
    tombol: "Edit Profile",
    method: "WebFormPage `edit-profile` (route `update-profile`)",
    stub: "S-WWW-12",
    jangkar: "Permanen non-goal modul website web form (SPEC.md:74), S-WWW-12 bagian (d)",
    kunci: "WebFormPage",
  },
] as const satisfies readonly {
  layar: string;
  tombol: string;
  method: string;
  stub: string;
  jangkar: string;
  kunci?: string;
}[];

// List DocType M5 (tabel controller `SPEC.md:411` dan DocType pendampingnya) yang dibuka Administrator. Rute v16 bisa
// berprefiks workspace (`/desk/system/error-log`), jadi URL hanya dicocokkan pada slug.
const ADMIN_LISTS = [
  "User",
  "Role",
  "Role Profile",
  "User Permission",
  "DocShare",
  "Custom Field",
  "Property Setter",
  "ToDo",
  "Tag",
  "Comment",
  "Error Log",
  "Scheduled Job Type",
  "Scheduled Job Log",
  "Notification Log",
  "Document Follow",
] as const;

const LIMITED = USER_LIMITED.usr;
// Dokumen fixture: v5 KT Timeline (Comment, Like, ToDo, DocShare, Communication) dan KT Queued Submit draf; v1 KT Simple.
const TIMELINE = { slug: "kt-timeline", name: "kt5-timeline-1" };
const QUEUED = { slug: "kt-queued-submit", name: "kt5-queued-1" };
const SIMPLE = { slug: "kt-simple", name: "kt-simple-seed-1" };
const SJT_METHOD = "frappe.model.utils.user_settings.sync_user_settings";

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

function slugOf(doctype: string): string {
  return doctype.toLowerCase().replace(/ /g, "-");
}

/** Buka list view dan tunggu baris (`.list-row-container`) atau keadaan kosong (`.no-result`). */
async function openList(page: Page, doctype: string) {
  const slug = slugOf(doctype);
  await page.goto(`/desk/${slug}`);
  await expect(page).toHaveURL(new RegExp(`/desk/(?:[a-z-]+/)?${slug}(\\?|/view/list|$)`));
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });
}

/** Buka form `slug/name` dan tunggu `cur_frm` memuat dokumen itu. */
async function openForm(page: Page, slug: string, name: string) {
  await page.goto(`/desk/${slug}/${encodeURIComponent(name)}`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name ?? null), { timeout: 15_000 }).toBe(name);
  await page.waitForLoadState("networkidle");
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

/** Dialog modal yang terlihat berjudul `title`. */
function modal(page: Page, title: string) {
  return page.locator(".modal.show").filter({ has: page.locator(".modal-title", { hasText: title }) });
}

/** Tutup dialog modal yang terlihat tanpa mengirim (tombol silang kepala modal). */
async function closeModal(page: Page, title: string) {
  const m = modal(page, title);
  await expect(m).toBeVisible();
  await m.locator(".modal-header .btn-modal-close").click();
  await expect(m).toBeHidden();
}

/** Dialog `frappe.confirm` (judul "Confirm", `ui/messages.js`): klik "Yes" atau "No" ("No" = tanpa tulis). */
async function answerConfirm(page: Page, label: "Yes" | "No") {
  const m = modal(page, "Confirm");
  await expect(m).toBeVisible();
  await m.locator(".modal-footer button", { hasText: label }).click();
  await expect(m).toBeHidden();
}

/**
 * Ketik `@a` di kotak komentar form yang terbuka: Quill mention (`text_editor.js: get_mention_options`, `source`
 * di-debounce 300 ms) memanggil `get_names_for_mentions` dengan `search_term=a` (pola desk-timeline-two.spec.ts); isi
 * kotak dibuang tanpa dikirim.
 */
async function typeMention(page: Page) {
  const editor = page.locator(".comment-box .ql-editor");
  await editor.click();
  const searched = page.waitForResponse(
    (r) =>
      r.url().includes("frappe.desk.search.get_names_for_mentions") &&
      (r.request().postData() ?? r.url()).includes("search_term=a"),
  );
  await page.keyboard.type("@a");
  expect((await searched).status()).toBe(200);
  // Escape menutup daftar mention dan melepas fokus editor; fokus dikembalikan lalu "@a" dihapus per karakter.
  await page.keyboard.press("Escape");
  await editor.click();
  await page.keyboard.press("End");
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Backspace");
  await expect(editor).toHaveText("");
}

/** Customize Form untuk `doctype` (`fetch_to_customize` lewat `run_doc_method`, pola desk-customize.spec.ts). */
async function openCustomizeForm(page: Page, doctype: string) {
  await page.goto("/desk/customize-form");
  await page.waitForFunction(() => cur_frm?.doctype === "Customize Form", null, { timeout: 30_000 });
  const fetched = page.waitForResponse(
    (r) => r.url().includes("run_doc_method") && (r.request().postData() ?? "").includes("fetch_to_customize"),
  );
  await page.evaluate((dt) => cur_frm.set_value("doc_type", dt), doctype);
  expect((await fetched).status(), "fetch_to_customize").toBe(200);
  await expect(page.locator(".inner-group-button[data-label='Actions']:visible")).toBeVisible({ timeout: 30_000 });
}

async function sjtName(api: Api): Promise<string> {
  const filters = encodeURIComponent(JSON.stringify([["method", "=", SJT_METHOD]]));
  const res = await api.get(`/api/resource/Scheduled Job Type?filters=${filters}`);
  expect(res.status(), await res.text()).toBe(200);
  const rows = ((await res.json()) as { data: { name: string }[] }).data;
  expect(rows, `Scheduled Job Type ${SJT_METHOD}`).toHaveLength(1);
  return (rows[0] as { name: string }).name;
}

test("sapuan A7 Administrator: list dan form DocType M5, tombol aman (baca)", { tag: "@M5" }, async ({
  page,
  context,
}) => {
  test.setTimeout(180_000);
  const errors = watchErrors(page, { allow: oeAllow() });
  await login(page, ADMIN);
  const api = await apiAs(context);

  await test.step("list DocType M5", async () => {
    for (const dt of ADMIN_LISTS) await openList(page, dt);
  });

  await test.step("form User user_limited: Permissions, Password, Impersonate (dialog ditutup)", async () => {
    await openForm(page, "user", LIMITED);
    const perms = await innerGroupItems(page, "Permissions");
    expect(perms).toEqual(["Set User Permissions", "View Permitted Documents", "View Doctype Permissions"]);
    expect(await innerGroupItems(page, "Password")).toEqual(["Change Password", "Reset Password"]);
    await clickInnerGroupItem(page, "Password", "Change Password");
    await closeModal(page, "Change Password");
    await page.locator(".page-actions button", { hasText: "Impersonate" }).click();
    await closeModal(page, `Impersonate as ${LIMITED}`);
    // Set User Permissions: list User Permission berfilter user (baca).
    await clickInnerGroupItem(page, "Permissions", "Set User Permissions");
    await expect(page).toHaveURL(/\/desk\/(?:[a-z-]+\/)?user-permission/);
    await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({
      timeout: 15_000,
    });
  });

  await test.step("form Role KT User: tab izin, Role Permissions Manager, Replicate Role (dialog ditutup)", async () => {
    await openForm(page, "role", "KT User");
    await clickInnerGroupItem(page, "Action", "Replicate Role");
    await closeModal(page, "Replicate Role");
    await clickInnerGroupItem(page, "View", "Role Permissions Manager");
    await expect(page).toHaveURL(/\/desk\/(?:[a-z-]+\/)?permission-manager/);
    await expect(page.locator(".frappe-control[data-fieldname='doctype']:visible, .page-form:visible").first()).toBeVisible({
      timeout: 15_000,
    });
    await page.waitForLoadState("networkidle");
  });

  await test.step("Customize Form KT Simple: Trim Table, Reset Layout dan Reset All tanpa kirim", async () => {
    await openCustomizeForm(page, "KT Simple");
    const items = await innerGroupItems(page, "Actions");
    for (const want of ["Reset Layout", "Reset All Customizations", "Trim Table"]) expect(items).toContain(want);
    const orphans = page.waitForResponse((r) => r.url().includes("get_orphaned_columns"));
    await clickInnerGroupItem(page, "Actions", "Trim Table");
    expect((await orphans).status()).toBe(200);
    await expect(page.getByRole("status").getByText("This doctype has no orphan fields to trim")).toBeVisible();
    await clickInnerGroupItem(page, "Actions", "Reset Layout");
    await answerConfirm(page, "No");
    // `frappe.customize_form.confirm`: dialog "Reset To Defaults" tanpa tombol sekunder; ditutup tanpa kirim.
    await clickInnerGroupItem(page, "Actions", "Reset All Customizations");
    await closeModal(page, "Reset To Defaults");
  });

  await test.step("form Scheduled Job Type: grup Actions Execute dan Skip Next Execution", async () => {
    await openForm(page, "scheduled-job-type", await sjtName(api));
    expect(await innerGroupItems(page, "Actions")).toEqual(["Execute", "Skip Next Execution"]);
  });

  await test.step("kotak komentar KT Timeline: mengetik @", async () => {
    await openForm(page, TIMELINE.slug, TIMELINE.name);
    await typeMention(page);
  });

  await test.step("form KT Queued Submit: get_latest_submissions", async () => {
    const latest = page.waitForResponse((r) =>
      r.url().includes("frappe.core.doctype.submission_queue.submission_queue.get_latest_submissions"),
    );
    await openForm(page, QUEUED.slug, QUEUED.name);
    expect((await latest).status()).toBe(200);
  });

  expect(errors).toEqual([]);
});

test("sapuan A7 user_limited: form User sendiri, Change Password, mention @, ToDo (baca)", { tag: "@M5" }, async ({
  page,
}) => {
  test.setTimeout(120_000);
  const errors = watchErrors(page, { allow: oeAllow() });
  await login(page, USER_LIMITED);

  await test.step("form User sendiri: grup Password, Change Password (dialog ditutup)", async () => {
    await openForm(page, "user", LIMITED);
    // `has_access_to_edit_user()` palsu untuk KT User: tanpa grup Permissions dan tanpa Impersonate (diri sendiri).
    await expect(page.locator(`.inner-group-button[data-label="Permissions"]:visible`)).toHaveCount(0);
    expect(await innerGroupItems(page, "Password")).toEqual(["Change Password", "Reset Password"]);
    await clickInnerGroupItem(page, "Password", "Change Password");
    await closeModal(page, "Change Password");
  });

  await test.step("list ToDo dan Notification Log", async () => {
    await openList(page, "ToDo");
    await openList(page, "Notification Log");
  });

  await test.step("kotak komentar KT Simple: mengetik @", async () => {
    await openForm(page, SIMPLE.slug, SIMPLE.name);
    await typeMention(page);
  });

  await test.step("/me: tautan www, Reset Password -> /update-password dan indikator kekuatan (tanpa kirim)", async () => {
    // `www/me.html`: Edit Profile (`/update-profile/<user>`), Reset Password (`/update-password`), Manage 3rd party
    // apps (`/third_party_apps`). Edit Profile dan Manage 3rd party apps di luar M5: hanya diperiksa ada (`JALUR_M6_M7`).
    const res = await page.goto("/me");
    expect(res?.status()).toBe(200);
    for (const href of ["/update-password", "/third_party_apps", `/update-profile/${LIMITED}`]) {
      await expect(page.locator(`a[href="${href}"]`)).toHaveCount(1);
    }
    await page.locator('a[href="/update-password"]').click();
    await expect(page).toHaveURL(/\/update-password$/);
    await expect(page).toHaveTitle(/Set Password/);
    // `update-password.html`: handler `input` `#new_password` dipasang di `frappe.ready`, lalu `test_password_strength`
    // (setTimeout 200 ms, baca) memanggil `user.test_password_strength`. Di halaman www `frappe.call` mengirim POST
    // ke `frappe.request.url` "/" dengan `cmd` di body (`request.js`), bukan `/api/method/`.
    await page.waitForFunction(() => typeof (window as any).test_password_strength === "function");
    const strength = page.waitForResponse((r) =>
      (r.request().postData() ?? r.url()).includes("cmd=frappe.core.doctype.user.user.test_password_strength"),
    );
    await page.locator("#new_password").fill("Karat#Sapuan-A7x");
    expect((await strength).status()).toBe(200);
  });

  expect(errors).toEqual([]);
});

test("sapuan A7 Administrator: panel lonceng, Reset Password, Customize Form Reset/Trim, SJT Skip (tulis)", {
  tag: "@M5",
}, async ({ page, context }) => {
  requireRestoredRun("panel lonceng (set_seen_value), reset_password, reset_layout, skip_next_execution");
  test.setTimeout(180_000);
  const errors = watchErrors(page, { allow: oeAllow() });
  await login(page, ADMIN);
  const api = await apiAs(context);

  await test.step("panel lonceng: get_notification_logs dan set_seen_value", async () => {
    await openList(page, "KT Simple");
    const logs = page.waitForResponse((r) => r.url().includes("notification_log.get_notification_logs"));
    const seen = page.waitForResponse((r) => r.url().includes("notification_settings.set_seen_value"));
    await page.locator(".notifications-icon:visible, .sidebar-notification:visible").first().click();
    expect((await logs).status()).toBe(200);
    expect((await seen).status()).toBe(200);
    await page.keyboard.press("Escape");
  });

  await test.step("form User user_perm: Reset Password tanpa Email Account keluar", async () => {
    await openForm(page, "user", "user_perm@example.com");
    const reset = page.waitForResponse((r) => r.url().includes("frappe.core.doctype.user.user.reset_password"));
    await clickInnerGroupItem(page, "Password", "Reset Password");
    expect((await reset).status()).toBe(200);
    await closeModal(page, "Password Reset");
  });

  await test.step("Customize Form KT Simple: Reset Layout dan Reset All Customizations dikirim", async () => {
    await openCustomizeForm(page, "KT Simple");
    const layout = page.waitForResponse(
      (r) => r.url().includes("run_doc_method") && (r.request().postData() ?? "").includes("reset_layout"),
    );
    await clickInnerGroupItem(page, "Actions", "Reset Layout");
    await answerConfirm(page, "Yes");
    expect((await layout).status()).toBe(200);
    // `customize_form.js:reset_layout`: alert "Layout Reset", lalu `clear_locals_and_refresh` membangun ulang tombol.
    await expect(page.getByRole("status").filter({ hasText: "Layout Reset" })).toBeVisible();
    await page.waitForLoadState("networkidle");
    await expect(page.locator(".inner-group-button[data-label='Actions']:visible")).toBeVisible();
    const all = page.waitForResponse(
      (r) => r.url().includes("run_doc_method") && (r.request().postData() ?? "").includes("reset_to_defaults"),
    );
    await clickInnerGroupItem(page, "Actions", "Reset All Customizations");
    // `frappe.ui.Dialog` tanpa `primary_action_label`: tombol primer "Submit".
    await modal(page, "Reset To Defaults").getByRole("button", { name: "Submit", exact: true }).click();
    expect((await all).status()).toBe(200);
    await expect(page.getByRole("status").filter({ hasText: "Customizations Reset" })).toBeVisible();
  });

  await test.step("Scheduled Job Type: Skip Next Execution", async () => {
    // `scheduled_job_type.py:skip_next_execution`: `last_execution = next_execution`, lalu `doc.save()`.
    await openForm(page, "scheduled-job-type", await sjtName(api));
    const skip = page.waitForResponse((r) => r.url().includes("scheduled_job_type.skip_next_execution"));
    await clickInnerGroupItem(page, "Actions", "Skip Next Execution");
    expect((await skip).status()).toBe(200);
    await expect(page.getByRole("status").filter({ hasText: "Skip Next Execution Complete" })).toBeVisible();
  });

  expect(errors).toEqual([]);
});

test("sapuan A7 user_limited: panel lonceng (tulis)", { tag: "@M5" }, async ({ page }) => {
  requireRestoredRun("panel lonceng (set_seen_value Notification Settings)");
  const errors = watchErrors(page, { allow: oeAllow() });
  await login(page, USER_LIMITED);
  await openList(page, "KT Simple");
  const logs = page.waitForResponse((r) => r.url().includes("notification_log.get_notification_logs"));
  await page.locator(".notifications-icon:visible, .sidebar-notification:visible").first().click();
  expect((await logs).status()).toBe(200);
  await page.keyboard.press("Escape");
  expect(errors).toEqual([]);
});

test("sapuan A7: tombol jalur M6/M7 terdaftar sebagai D-4 di docs/stubs.md", { tag: "@M5" }, () => {
  const stubs = readFileSync(new URL("../../docs/stubs.md", import.meta.url), "utf8");
  for (const j of JALUR_M6_M7) {
    const row = stubs.split("\n").find((l) => l.startsWith(`| ${j.stub} |`));
    expect(row, `${j.tombol}: baris ${j.stub} di docs/stubs.md`).toBeDefined();
    const cells = (row ?? "").split(" | ");
    expect(cells.at(-2)?.trim(), `${j.stub}: kelas D-4`).toMatch(/^D-4/);
    expect(j.jangkar).toMatch(/^(M[67]|Permanen) /);
    if ("kunci" in j) expect(row, `${j.tombol}: ${j.stub} menyebut ${j.kunci}`).toContain(j.kunci);
  }
});
