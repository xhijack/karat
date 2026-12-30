// M5 sweep A7 (docs/m5/plan.md section 3.2 S24 and 5.2; gaps G7; review G4 M4 A7; review-g0 lens B): opens the form and
// list of the M5 DocTypes (controller table `SPEC.md:411`) and clicks the custom buttons that are safe, as
// Administrator and `user_limited`. Condition: zero 5xx (including 501 `Karat M1:`), zero console errors, on both
// targets. A `Karat M1:` line in the log of the Karat process also fails H9 of `scripts/e2e-karat.sh`, so buttons that
// lead to M6/M7 paths are NOT clicked: the button is checked for presence and then listed in [`M6_M7_PATHS`] with the
// ID of its D-4 stub and its anchor (the last test matches those IDs with `docs/stubs.md`).
//
// Upstream buttons and loads (frappe v16.63.1):
// - User form (`core/doctype/user/user.js`): `refresh` -> `frappe.apps.get_apps`, `get_timezones`/`get_module_profile`
//   (`onload`), `frappe.db.get_single_value("LDAP Settings", "enabled")` (System Manager), group "Permissions" (Set
//   User Permissions -> list User Permission; View Permitted Documents -> `query-report` filtered by `user`, works
//   since M6 S13; View Doctype Permissions -> a report that is not ported yet, S-DESK-12), group "Password" (Change
//   Password -> `show_change_password_dialog`; Reset Password -> `user.reset_password`, writes), Impersonate
//   (`setup_impersonation` -> `frappe.prompt`, sending = `user.impersonate`, writes).
// - Role form (`core/doctype/role/role.js`): permission tab `permission_manager.get_permissions`, group "View" Role
//   Permissions Manager (page `permission-manager`), group "Action" Replicate Role (dialog).
// - Customize Form (`custom/doctype/customize_form/customize_form.js`): `fetch_to_customize`, group "Actions" Reset
//   Layout (`frappe.confirm` "Confirm", "No" = no write; "Yes" -> `reset_layout`), Reset All Customizations
//   (`frappe.customize_form.confirm`, dialog "Reset To Defaults"; closed = no write; "Submit" ->
//   `reset_to_defaults`), Trim Table (`get_orphaned_columns`, read; a DocType without orphaned columns -> toast).
// - Scheduled Job Type (`scheduled_job_type.json` `actions`): group "Actions" Execute and Skip Next Execution. Execute
//   is run by `desk-jobs-scheduler.spec.ts`; here Skip Next Execution (a writing step).
// - Error Log: only the list in the read test (the form writes `seen` + commit in `ErrorLog.onload`,
//   error-log.spec.ts).
// - The bell panel (`ui/notifications/notifications.js`): `get_notification_logs`, then `toggle_seen(true)` ->
//   `notification_settings.set_seen_value` (writes), so only in the writing step.
// - The comment box: `@` -> `frappe.desk.search.get_names_for_mentions` (form/controls/text_editor.js).
// - KT Queued Submit form (`queue_in_background`, F12): `form.js` calls
//   `frappe.core.doctype.submission_queue.submission_queue.get_latest_submissions`.
// - The www pages that `/me` links to (`www/me.html`, plan section 7 row A7): `/update-password` (M5 S18) is opened and
//   the strength indicator `test_password_strength` is triggered without sending; `/third_party_apps` (S-WWW-12 c, M7)
//   and `/update-profile/<user>` (Web Form, S-WWW-12 d, Permanent) are only checked for presence.
//
// The live oracle is read only (M5-D5): the read tests run on all targets; the writing tests call
// `requireRestoredRun()` (Karat and OE always; the live oracle only in a window with a restore). What stays written in
// the DB of a restored target: `reset_password_key`/Error Log "Password reset email could not be sent" of User
// `user_perm@example.com`, `seen` of Notification Settings, `last_execution` of the Scheduled Job Type
// `sync_user_settings`, the Property Setters of KT Simple (none in the snapshot, so Reset Layout/Reset All have no
// effect on rows).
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
declare const frappe: any;

/**
 * M5 buttons that lead to M6/M7 paths or a permanent non-goal (K-M5-8: D-4 with an anchor, listed by the sweep spec,
 * not clicked). `stub` = the `docs/stubs.md` row that answers it in Karat; `anchor` = milestone and SPEC/decision line;
 * `text` (if present) = text that the stub row must contain.
 */
export const M6_M7_PATHS = [
  {
    screen: "User form (Administrator)",
    button: "Permissions > View Doctype Permissions",
    method: "frappe.desk.query_report.run (User Doctype Permissions)",
    stub: "S-DESK-12",
    anchor: "M7 other frappe Script Reports (SPEC.md:577, E-29), S-DESK-12",
    text: "User Doctype Permissions",
  },
  {
    screen: "avatar menu",
    button: "Manage Dock",
    method: "frappe.desk.doctype.dock.dock.get_user_dock_layer",
    stub: "S-HTTP-02",
    anchor: "M6 Dock/sidebar editor (K-b, M4-D19; review-g0 R0B-3, K-M5-8)",
  },
  {
    screen: "sidebar header",
    button: "Edit Sidebar",
    method: "frappe.desk.doctype.custom_sidebar.custom_sidebar.get_sidebar_layer",
    stub: "S-HTTP-02",
    anchor: "M6 Dock/sidebar editor (K-b, M4-D19; review-g0 R0B-3, K-M5-8)",
  },
  {
    screen: "/me (links of the www page, plan section 7 carry-over A7)",
    button: "Manage 3rd party apps",
    method: "TemplatePage www/third_party_apps.html (`third_party_apps.py:get_context`)",
    stub: "S-WWW-12",
    anchor: "M7 OAuth provider (SPEC.md:81), S-WWW-12 part (c)",
    text: "/third_party_apps",
  },
  {
    screen: "/me (links of the www page)",
    button: "Edit Profile",
    method: "WebFormPage `edit-profile` (route `update-profile`)",
    stub: "S-WWW-12",
    anchor: "Permanent non-goal website module web form (SPEC.md:74), S-WWW-12 part (d)",
    text: "WebFormPage",
  },
] as const satisfies readonly {
  screen: string;
  button: string;
  method: string;
  stub: string;
  anchor: string;
  text?: string;
}[];

// The M5 DocType lists (controller table `SPEC.md:411` and its companion DocTypes) that Administrator opens. The v16
// route can have a workspace prefix (`/desk/system/error-log`), so the URL is only matched on the slug.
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
// Fixture documents: v5 KT Timeline (Comment, Like, ToDo, DocShare, Communication) and a draft KT Queued Submit; v1 KT
// Simple.
const TIMELINE = { slug: "kt-timeline", name: "kt5-timeline-1" };
const QUEUED = { slug: "kt-queued-submit", name: "kt5-queued-1" };
const SIMPLE = { slug: "kt-simple", name: "kt-simple-seed-1" };
const SJT_METHOD = "frappe.model.utils.user_settings.sync_user_settings";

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

function slugOf(doctype: string): string {
  return doctype.toLowerCase().replace(/ /g, "-");
}

/** Opens a list view and waits for rows (`.list-row-container`) or the empty state (`.no-result`). */
async function openList(page: Page, doctype: string) {
  const slug = slugOf(doctype);
  await page.goto(`/desk/${slug}`);
  await expect(page).toHaveURL(new RegExp(`/desk/(?:[a-z-]+/)?${slug}(\\?|/view/list|$)`));
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });
}

/** Opens the form `slug/name` and waits until `cur_frm` holds that document. */
async function openForm(page: Page, slug: string, name: string) {
  await page.goto(`/desk/${slug}/${encodeURIComponent(name)}`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name ?? null), { timeout: 15_000 }).toBe(name);
  await page.waitForLoadState("networkidle");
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

/** The visible modal dialog with the title `title`. */
function modal(page: Page, title: string) {
  return page.locator(".modal.show").filter({ has: page.locator(".modal-title", { hasText: title }) });
}

/** Closes the visible modal dialog without submitting (cross button of the modal header). */
async function closeModal(page: Page, title: string) {
  const m = modal(page, title);
  await expect(m).toBeVisible();
  await m.locator(".modal-header .btn-modal-close").click();
  await expect(m).toBeHidden();
}

/** `frappe.confirm` dialog (title "Confirm", `ui/messages.js`): clicks "Yes" or "No" ("No" = no write). */
async function answerConfirm(page: Page, label: "Yes" | "No") {
  const m = modal(page, "Confirm");
  await expect(m).toBeVisible();
  await m.locator(".modal-footer button", { hasText: label }).click();
  await expect(m).toBeHidden();
}

/**
 * Types `@a` in the comment box of the open form: Quill mention (`text_editor.js: get_mention_options`, `source` with a
 * 300 ms debounce) calls `get_names_for_mentions` with `search_term=a` (the pattern of desk-timeline-two.spec.ts); the
 * content of the box is dropped without being sent.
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
  // Escape closes the mention list and takes the focus off the editor; the focus is given back and "@a" is deleted
  // character by character.
  await page.keyboard.press("Escape");
  await editor.click();
  await page.keyboard.press("End");
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Backspace");
  await expect(editor).toHaveText("");
}

/** Customize Form for `doctype` (`fetch_to_customize` through `run_doc_method`, as in desk-customize.spec.ts). */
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

test("A7 sweep Administrator: M5 DocType lists and forms, safe buttons (read)", { tag: "@M5" }, async ({
  page,
  context,
}) => {
  test.setTimeout(180_000);
  // `query_report.js:get_filter_values` throws this text as long as a mandatory filter is empty, on both targets.
  const errors = watchErrors(page, { allow: [...oeAllow(), /^pageerror: Filter missing$/] });
  await login(page, ADMIN);
  const api = await apiAs(context);

  await test.step("M5 DocType lists", async () => {
    for (const dt of ADMIN_LISTS) await openList(page, dt);
  });

  await test.step("User form of user_limited: Permissions, Password, Impersonate (dialogs closed)", async () => {
    await openForm(page, "user", LIMITED);
    const perms = await innerGroupItems(page, "Permissions");
    expect(perms).toEqual(["Set User Permissions", "View Permitted Documents", "View Doctype Permissions"]);
    expect(await innerGroupItems(page, "Password")).toEqual(["Change Password", "Reset Password"]);
    await clickInnerGroupItem(page, "Password", "Change Password");
    await closeModal(page, "Change Password");
    await page.locator(".page-actions button", { hasText: "Impersonate" }).click();
    await closeModal(page, `Impersonate as ${LIMITED}`);
    // Set User Permissions: the User Permission list filtered by user (read).
    await clickInnerGroupItem(page, "Permissions", "Set User Permissions");
    await expect(page).toHaveURL(/\/desk\/(?:[a-z-]+\/)?user-permission/);
    await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({
      timeout: 15_000,
    });
  });

  await test.step("User form of user_limited: View Permitted Documents, then set the DocType filter", async () => {
    await openForm(page, "user", LIMITED);
    const script = page.waitForResponse((r) => r.url().includes("frappe.desk.query_report.get_script"));
    await clickInnerGroupItem(page, "Permissions", "View Permitted Documents");
    expect((await script).status()).toBe(200);
    await expect(page).toHaveURL(/\/desk\/(?:[a-z-]+\/)?query-report\/Permitted%20Documents%20For%20User/);
    await expect(page.getByText("Please set filters")).toBeVisible();
    expect(await page.evaluate(() => frappe.query_report.get_filter_value("user"))).toBe(LIMITED);
    const run = page.waitForResponse((r) => r.url().includes("/frappe.desk.query_report.run"));
    await page.evaluate(() => frappe.query_report.set_filter_value("doctype", "KT Simple"));
    const res = await run;
    expect(res.status(), (await res.text()).slice(0, 500)).toBe(200);
    const { message } = (await res.json()) as { message: { result: unknown[] } };
    expect(message.result.length).toBeGreaterThan(0);
    await expect(page.locator(".report-wrapper .dt-header .dt-cell__content", { hasText: "Name" })).toBeVisible();
    await page.waitForLoadState("networkidle");
  });

  await test.step("Role form of KT User: permissions tab, Role Permissions Manager, Replicate Role (dialog closed)", async () => {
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

  await test.step("Customize Form of KT Simple: Trim Table, Reset Layout and Reset All without submit", async () => {
    await openCustomizeForm(page, "KT Simple");
    const items = await innerGroupItems(page, "Actions");
    for (const want of ["Reset Layout", "Reset All Customizations", "Trim Table"]) expect(items).toContain(want);
    const orphans = page.waitForResponse((r) => r.url().includes("get_orphaned_columns"));
    await clickInnerGroupItem(page, "Actions", "Trim Table");
    expect((await orphans).status()).toBe(200);
    await expect(page.getByRole("status").getByText("This doctype has no orphan fields to trim")).toBeVisible();
    await clickInnerGroupItem(page, "Actions", "Reset Layout");
    await answerConfirm(page, "No");
    // `frappe.customize_form.confirm`: the dialog "Reset To Defaults" without a secondary button; closed without
    // sending.
    await clickInnerGroupItem(page, "Actions", "Reset All Customizations");
    await closeModal(page, "Reset To Defaults");
  });

  await test.step("Scheduled Job Type form: Actions group with Execute and Skip Next Execution", async () => {
    await openForm(page, "scheduled-job-type", await sjtName(api));
    expect(await innerGroupItems(page, "Actions")).toEqual(["Execute", "Skip Next Execution"]);
  });

  await test.step("comment box of KT Timeline: typing @", async () => {
    await openForm(page, TIMELINE.slug, TIMELINE.name);
    await typeMention(page);
  });

  await test.step("KT Queued Submit form: get_latest_submissions", async () => {
    const latest = page.waitForResponse((r) =>
      r.url().includes("frappe.core.doctype.submission_queue.submission_queue.get_latest_submissions"),
    );
    await openForm(page, QUEUED.slug, QUEUED.name);
    expect((await latest).status()).toBe(200);
  });

  expect(errors).toEqual([]);
});

test("A7 sweep user_limited: own User form, Change Password, @ mention, ToDo (read)", { tag: "@M5" }, async ({
  page,
}) => {
  test.setTimeout(120_000);
  const errors = watchErrors(page, { allow: oeAllow() });
  await login(page, USER_LIMITED);

  await test.step("own User form: Password group, Change Password (dialog closed)", async () => {
    await openForm(page, "user", LIMITED);
    // `has_access_to_edit_user()` is false for KT User: no Permissions group and no Impersonate (own user).
    await expect(page.locator(`.inner-group-button[data-label="Permissions"]:visible`)).toHaveCount(0);
    expect(await innerGroupItems(page, "Password")).toEqual(["Change Password", "Reset Password"]);
    await clickInnerGroupItem(page, "Password", "Change Password");
    await closeModal(page, "Change Password");
  });

  await test.step("ToDo and Notification Log lists", async () => {
    await openList(page, "ToDo");
    await openList(page, "Notification Log");
  });

  await test.step("comment box of KT Simple: typing @", async () => {
    await openForm(page, SIMPLE.slug, SIMPLE.name);
    await typeMention(page);
  });

  await test.step("/me: www links, Reset Password -> /update-password and strength indicator (without submit)", async () => {
    // `www/me.html`: Edit Profile (`/update-profile/<user>`), Reset Password (`/update-password`), Manage 3rd party
    // apps (`/third_party_apps`). Edit Profile and Manage 3rd party apps are outside M5: only checked for presence
    // (`M6_M7_PATHS`).
    const res = await page.goto("/me");
    expect(res?.status()).toBe(200);
    for (const href of ["/update-password", "/third_party_apps", `/update-profile/${LIMITED}`]) {
      await expect(page.locator(`a[href="${href}"]`)).toHaveCount(1);
    }
    await page.locator('a[href="/update-password"]').click();
    await expect(page).toHaveURL(/\/update-password$/);
    await expect(page).toHaveTitle(/Set Password/);
    // `update-password.html`: the `input` handler of `#new_password` is attached in `frappe.ready`, then
    // `test_password_strength` (setTimeout 200 ms, read) calls `user.test_password_strength`. On www pages
    // `frappe.call` sends a POST to `frappe.request.url` "/" with `cmd` in the body (`request.js`), not to
    // `/api/method/`.
    await page.waitForFunction(() => typeof (window as any).test_password_strength === "function");
    const strength = page.waitForResponse((r) =>
      (r.request().postData() ?? r.url()).includes("cmd=frappe.core.doctype.user.user.test_password_strength"),
    );
    await page.locator("#new_password").fill("Karat#Sweep-A7x");
    expect((await strength).status()).toBe(200);
  });

  expect(errors).toEqual([]);
});

test("A7 sweep Administrator: bell panel, Reset Password, Customize Form Reset/Trim, SJT Skip (write)", {
  tag: "@M5",
}, async ({ page, context }) => {
  requireRestoredRun("bell panel (set_seen_value), reset_password, reset_layout, skip_next_execution");
  test.setTimeout(180_000);
  const errors = watchErrors(page, { allow: oeAllow() });
  await login(page, ADMIN);
  const api = await apiAs(context);

  await test.step("bell panel: get_notification_logs and set_seen_value", async () => {
    await openList(page, "KT Simple");
    const logs = page.waitForResponse((r) => r.url().includes("notification_log.get_notification_logs"));
    const seen = page.waitForResponse((r) => r.url().includes("notification_settings.set_seen_value"));
    await page.locator(".notifications-icon:visible, .sidebar-notification:visible").first().click();
    expect((await logs).status()).toBe(200);
    expect((await seen).status()).toBe(200);
    await page.keyboard.press("Escape");
  });

  await test.step("User form of user_perm: Reset Password without an outgoing Email Account", async () => {
    await openForm(page, "user", "user_perm@example.com");
    const reset = page.waitForResponse((r) => r.url().includes("frappe.core.doctype.user.user.reset_password"));
    await clickInnerGroupItem(page, "Password", "Reset Password");
    expect((await reset).status()).toBe(200);
    await closeModal(page, "Password Reset");
  });

  await test.step("Customize Form of KT Simple: Reset Layout and Reset All Customizations are submitted", async () => {
    await openCustomizeForm(page, "KT Simple");
    const layout = page.waitForResponse(
      (r) => r.url().includes("run_doc_method") && (r.request().postData() ?? "").includes("reset_layout"),
    );
    await clickInnerGroupItem(page, "Actions", "Reset Layout");
    await answerConfirm(page, "Yes");
    expect((await layout).status()).toBe(200);
    // `customize_form.js:reset_layout`: alert "Layout Reset", then `clear_locals_and_refresh` rebuilds the buttons.
    await expect(page.getByRole("status").filter({ hasText: "Layout Reset" })).toBeVisible();
    await page.waitForLoadState("networkidle");
    await expect(page.locator(".inner-group-button[data-label='Actions']:visible")).toBeVisible();
    const all = page.waitForResponse(
      (r) => r.url().includes("run_doc_method") && (r.request().postData() ?? "").includes("reset_to_defaults"),
    );
    await clickInnerGroupItem(page, "Actions", "Reset All Customizations");
    // `frappe.ui.Dialog` without `primary_action_label`: the primary button is "Submit".
    await modal(page, "Reset To Defaults").getByRole("button", { name: "Submit", exact: true }).click();
    expect((await all).status()).toBe(200);
    await expect(page.getByRole("status").filter({ hasText: "Customizations Reset" })).toBeVisible();
  });

  await test.step("Scheduled Job Type: Skip Next Execution", async () => {
    // `scheduled_job_type.py:skip_next_execution`: `last_execution = next_execution`, then `doc.save()`.
    await openForm(page, "scheduled-job-type", await sjtName(api));
    const skip = page.waitForResponse((r) => r.url().includes("scheduled_job_type.skip_next_execution"));
    await clickInnerGroupItem(page, "Actions", "Skip Next Execution");
    expect((await skip).status()).toBe(200);
    await expect(page.getByRole("status").filter({ hasText: "Skip Next Execution Complete" })).toBeVisible();
  });

  expect(errors).toEqual([]);
});

test("A7 sweep user_limited: bell panel (write)", { tag: "@M5" }, async ({ page }) => {
  requireRestoredRun("bell panel (set_seen_value Notification Settings)");
  const errors = watchErrors(page, { allow: oeAllow() });
  await login(page, USER_LIMITED);
  await openList(page, "KT Simple");
  const logs = page.waitForResponse((r) => r.url().includes("notification_log.get_notification_logs"));
  await page.locator(".notifications-icon:visible, .sidebar-notification:visible").first().click();
  expect((await logs).status()).toBe(200);
  await page.keyboard.press("Escape");
  expect(errors).toEqual([]);
});

test("A7 sweep: buttons of M6/M7 paths are registered as D-4 in docs/stubs.md", { tag: "@M5" }, () => {
  const stubs = readFileSync(new URL("../../docs/stubs.md", import.meta.url), "utf8");
  for (const j of M6_M7_PATHS) {
    const row = stubs.split("\n").find((l) => l.startsWith(`| ${j.stub} |`));
    expect(row, `${j.button}: row ${j.stub} in docs/stubs.md`).toBeDefined();
    const cells = (row ?? "").split(" | ");
    expect(cells.at(-2)?.trim(), `${j.stub}: class D-4`).toMatch(/^D-4/);
    expect(j.anchor).toMatch(/^(M[67]|Permanent) /);
    if ("text" in j) expect(row, `${j.button}: ${j.stub} mentions ${j.text}`).toContain(j.text);
  }
});
