// Acceptance 2 M5 (SPEC.md:559, FR-DESK-9; docs/m5/decisions.md M5-D2 item 2, interpretation U8 d; docs/m5/plan.md
// section 3.2 S18; acceptance.md 2.2; users.md 2.1 A-E): a user and a role are created through Desk, permissions apply
// without a new login and without a restart in another process. A = Administrator at the target URL, B = the new user
// in the second process (`secondBrowser`: Karat `KARAT_URL_B`, oracle and OE one URL).
// - a. A new role through Quick Entry from the Role list (`form/quick_entry.js: QuickEntryForm.insert` ->
//   `frappe.client.save`, role.json `quick_entry` 1, `autoname` `field:role_name`).
// - b. A rule in the Role Permission Manager `/desk/permission-manager/KT Restricted` (a fixture v4 DocType that only
//   System Manager may read): "Add A New Rule" -> `permission_manager.add` (`permissions.py: add_permission`, Custom
//   DocPerm `read` 1 after `setup_custom_perms` has copied the standard DocPerms).
// - c. A new user through Quick Entry from the User list (email, first name; no role = Website User), the new role and
//   `KT User` ticked in the RoleEditor of the form (`roles_editor.js`, `savedocs`; `user_type` becomes System User),
//   password through the dialog "Change Password" (`utils/user.js: show_change_password_dialog` ->
//   `user.py: change_password`, gaps C17). `KT User` keeps the user a System User after the new role is taken away
//   (acceptance.md finding 2).
// - d. The new user logs in on B; Administrator on A takes `read` away and gives it back (Permission Manager checkbox
//   -> `permission_manager.update`, `frappe.clear_cache(doctype)` after-commit) and takes the new role away in the User
//   form (`savedocs`, `frappe.clear_cache(user)`); B's next request to `/api/resource/KT Restricted` follows within
//   `eventually(2000 ms)` (the latency is recorded in the annotation `eventually`, M5-D11 e).
// - e. The User Permission KT Simple = `kt-simple-seed-1` is created through the Desk form on A (`user_permission.py:
//   UserPermission.on_update` -> `hdel user_permissions` + realtime `update_user_permissions`): B receives the event,
//   Desk on B calls `get_current_user_permissions` (`desk.js` 366-374, `defaults.js: update_user_permissions`), and
//   B's KT Simple list has only `kt-simple-seed-1`. OE without a socket.io proxy (`E2E_OE_SOCKETIO_PORT`,
//   helpers.ts routeOeSocketIo) has no socket.io on the same origin (gunicorn 404, handoff-s19), so there the realtime
//   part is skipped with the annotation `note`; the API part always runs.
// - f. Administrator disables the user through the form (`user.py: User.on_update` -> `LoginManager.logout(user)` ->
//   `clear_sessions`): B's session ends within `eventually(2000 ms)`.
// Live oracle: the whole test writes Role, User, Custom DocPerm and User Permission, so only in a run with a restore
// (`requireRestoredRun`, M5-D5 c). Names carry a stamp unique per attempt. Cleanup (`finally`): the User Permission is
// deleted, the permissions of KT Restricted go back to standard (`permission_manager.reset`); the Role and the
// (disabled) User are left because deleting a User is D-4 in Karat (S-DOC-21) and the DB is restored after the run.
// Login sessions are closed even if the test fails (K-G2-2).
import { expect, test, type BrowserContext, type Page, type Response } from "@playwright/test";
import {
  allowSocketIo404,
  apiAs,
  closeSession,
  collectSocketFrames,
  eventually,
  login,
  oeWithoutSocketIo,
  requireRestoredRun,
  requireSecondProcess,
  secondBrowser,
  watchErrors,
  type User,
  type WatchedErrors,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;
declare const frappe: any;

const DT = "KT Restricted";
const SEED = "kt4-restricted-1";
// Names unique per attempt (not per module load), so that `--repeat-each` and retries do not collide with the Role and
// User of an earlier attempt in the same DB; set by `freshNames()` at the start of the test.
let ROLE = "";
let EMAIL = "";
let FIRST = "";
// Passes the password policy of the fixture (System Settings `enable_password_policy`, `minimum_password_score` 2).
let NEW_USER: User = { usr: "", pwd: "" };
function freshNames() {
  const stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
  ROLE = `e2e-s18-role-${stamp}`;
  EMAIL = `e2e-s18-${stamp}@example.com`;
  FIRST = `E2E S18 ${stamp}`;
  NEW_USER = { usr: EMAIL, pwd: `Key-Acc2#${stamp}-Desk` };
}
const OE_WITHOUT_SOCKET = oeWithoutSocketIo();
const PM = "frappe.core.page.permission_manager.permission_manager";

// OE without a socket.io proxy (`E2E_OE_SOCKETIO_PORT` empty, helpers.ts routeOeSocketIo): Desk tries socket.io on the
// same origin (gunicorn 404); the realtime client logs repeated connection errors in the console.
const ALLOW = [...allowSocketIo404(), ...(OE_WITHOUT_SOCKET ? [/Error connecting to socket\.io: xhr poll error/] : [])];

const isMethod = (r: Response, method: string) =>
  new URL(r.url()).pathname === `/api/method/${method}` && r.request().method() === "POST";
const isSave = (r: Response) => isMethod(r, "frappe.desk.form.save.savedocs");

/** Status and document names of the REST list of `doctype` for the context session. */
async function listAs(context: BrowserContext, doctype: string): Promise<{ status: number; names: string[] }> {
  const res = await context.request.get(
    `/api/resource/${encodeURIComponent(doctype)}?limit_page_length=100&order_by=name%20asc`,
    { headers: { Accept: "application/json" } },
  );
  if (res.status() !== 200) return { status: res.status(), names: [] };
  const body = (await res.json()) as { data: { name: string }[] };
  return { status: 200, names: body.data.map((d) => d.name) };
}

/**
 * A realtime/server msgprint dialog that is still open takes the focus (the pattern of desk-password.spec.ts
 * `closeDialogs`); close it before typing.
 */
async function closeDialogs(page: Page) {
  const modal = page.locator(".modal.show");
  for (let i = 0; i < 3 && (await modal.count()) > 0; i++) {
    await page.keyboard.press("Escape");
    await modal
      .first()
      .waitFor({ state: "hidden", timeout: 2_000 })
      .catch(() => {});
  }
}

/** Clicks the primary list view button (`list_view.js: set_primary_action` "Add <DocType>"), waits for Quick Entry. */
async function openQuickEntry(page: Page, slug: string, title: string) {
  await page.goto(`/desk/${slug}`);
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({
    timeout: 15_000,
  });
  await closeDialogs(page);
  await page.locator(".page-actions .primary-action:visible").first().click();
  const dialog = page.locator(".modal.show").filter({ has: page.locator(".modal-title", { hasText: title }) });
  await expect(dialog).toBeVisible();
  return dialog;
}

/** Saves the Quick Entry (dialog button "Save") and returns the `frappe.client.save` response. */
async function saveQuickEntry(page: Page, dialog: ReturnType<Page["locator"]>) {
  const saved = page.waitForResponse((r) => isMethod(r, "frappe.client.save"));
  await dialog.locator(".modal-footer .btn-modal-primary").click();
  const res = await saved;
  expect(res.status(), `frappe.client.save ${(await res.text()).slice(0, 500)}`).toBe(200);
  return res;
}

/** Opens the Permission Manager for the test DocType and waits until its rule table is visible. */
async function openPermissionManager(page: Page) {
  await page.goto(`/desk/permission-manager/${encodeURIComponent(DT)}`);
  await expect(page.locator('input[data-ptype="read"][data-role="System Manager"]').first()).toBeVisible({
    timeout: 30_000,
  });
}

/** Permission Manager checkbox for the test role, level 0. */
function permCheck(page: Page, ptype: string) {
  return page.locator(`input[data-ptype="${ptype}"][data-role="${ROLE}"][data-permlevel="0"]`);
}

/** Clicks the `ptype` checkbox of the test role and waits until `permission_manager.update` is done. */
async function togglePerm(page: Page, ptype: string, value: 0 | 1) {
  const box = permCheck(page, ptype);
  await expect(box).toBeChecked({ checked: value === 0 });
  const updated = page.waitForResponse((r) => isMethod(r, `${PM}.update`));
  await box.click();
  const res = await updated;
  expect(res.status(), `permission_manager.update ${(await res.text()).slice(0, 300)}`).toBe(200);
  const sent = new URLSearchParams(res.request().postData() ?? "");
  expect([sent.get("ptype"), sent.get("value"), sent.get("role"), sent.get("doctype")]).toEqual([
    ptype,
    String(value),
    ROLE,
    DT,
  ]);
  await expect(box).toBeChecked({ checked: value === 1 });
}

/** Opens the new User form and waits until the RoleEditor (first `frm.reload_doc` in user.js refresh) is ready. */
async function openUserForm(page: Page) {
  await page.goto(`/desk/user/${encodeURIComponent(EMAIL)}`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(EMAIL);
  await page.waitForFunction(() => Boolean(cur_frm?.roles_editor), null, { timeout: 30_000 });
  await closeDialogs(page);
}

/** Switches to the form tab with the field `fieldname` (form/layout.js: tab with the tab break's `data-fieldname`). */
async function showTabOf(page: Page, fieldname: string) {
  await page.evaluate((f) => {
    const field = cur_frm.fields_dict[f];
    field?.tab?.set_active?.();
  }, fieldname);
}

/** Checks or unchecks a role in the RoleEditor. */
async function setRole(page: Page, role: string, checked: boolean) {
  await showTabOf(page, "roles_html");
  const box = page.locator(`.frappe-control[data-fieldname="roles"] input[type="checkbox"][data-unit="${role}"]`);
  await expect(box).toBeVisible();
  await box.setChecked(checked);
}

/** Saves the open form (Ctrl+S), waits for `savedocs` 200 and until the form is no longer dirty. */
async function saveForm(page: Page) {
  const saved = page.waitForResponse(isSave);
  await page.keyboard.press("Control+s");
  const res = await saved;
  expect(res.status(), `savedocs ${(await res.text()).slice(0, 500)}`).toBe(200);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.__unsaved ?? 0)).toBe(0);
  return res;
}

// Documents created by this attempt that must be cleaned up in `finally` through the session of Administrator A.
let created: { userPermission?: string; customPerm?: boolean } = {};

test.describe("acceptance 2: user and role through Desk, permissions apply in the other process", () => {
  test.afterEach(async ({ page }) => {
    await closeSession(page).catch((e: unknown) => console.error(`afterEach: ${String(e)}`));
  });

  test("a-f. Role, rule, user, grant/revoke read, remove role, User Permission, disable", { tag: "@M5" }, async ({
    page,
    browser,
  }) => {
    requireRestoredRun("writes Role, User, Custom DocPerm, User Permission (acceptance 2)");
    test.setTimeout(300_000);
    freshNames();
    created = {};
    const errorsA = watchErrors(page, { allow: ALLOW });
    let b: Awaited<ReturnType<typeof secondBrowser>> | undefined;
    let errorsB: WatchedErrors | undefined;
    try {
      await login(page);

      await test.step("a. new Role through Quick Entry", async () => {
        const dialog = await openQuickEntry(page, "role", "New Role");
        await dialog.locator('[data-fieldname="role_name"] input').fill(ROLE);
        const res = await saveQuickEntry(page, dialog);
        const doc = ((await res.json()) as { message: Record<string, unknown> }).message;
        expect([doc.name, doc.role_name, doc.desk_access]).toEqual([ROLE, ROLE, 1]);
        await expect(dialog).toBeHidden();
        // `quick_entry.js`: alert "{name} saved" 500 ms after the dialog closes (a toast with the role `status`).
        await expect(page.getByRole("status").getByText(`${ROLE} saved`)).toBeVisible();
      });

      await test.step("b. Role Permission Manager rule: Add A New Rule for KT Restricted", async () => {
        await openPermissionManager(page);
        await expect(permCheck(page, "read")).toHaveCount(0);
        await page.locator(".page-actions .primary-action:visible", { hasText: "Add A New Rule" }).click();
        const dialog = page
          .locator(".modal.show")
          .filter({ has: page.locator(".modal-title", { hasText: "Add New Permission Rule" }) });
        await expect(dialog).toBeVisible();
        await expect(dialog.locator('[data-fieldname="parent"] select')).toHaveValue(DT);
        await dialog.locator('[data-fieldname="role"] select').selectOption(ROLE);
        const added = page.waitForResponse((r) => isMethod(r, `${PM}.add`));
        await dialog.locator(".modal-footer .btn-modal-primary").click();
        const res = await added;
        expect(res.status(), `permission_manager.add ${(await res.text()).slice(0, 300)}`).toBe(200);
        created.customPerm = true;
        await expect(permCheck(page, "read")).toBeChecked();
        await expect(permCheck(page, "write")).not.toBeChecked();
      });

      await test.step("c. new user through Quick Entry, role through RoleEditor, password through dialog", async () => {
        const dialog = await openQuickEntry(page, "user", "New User");
        await dialog.locator('[data-fieldname="email"] input').fill(EMAIL);
        await dialog.locator('[data-fieldname="first_name"] input').fill(FIRST);
        const res = await saveQuickEntry(page, dialog);
        const doc = ((await res.json()) as { message: Record<string, unknown> }).message;
        // Without a desk role `user_type` = Website User (`user.py: set_system_user`), so `check_roles_added` is
        // silent.
        expect([doc.name, doc.first_name, doc.user_type, doc.enabled]).toEqual([EMAIL, FIRST, "Website User", 1]);
        await expect(dialog).toBeHidden();

        await openUserForm(page);
        await setRole(page, ROLE, true);
        await setRole(page, "KT User", true);
        const saved = await saveForm(page);
        const user = ((await saved.json()) as { docs: { roles: { role: string }[]; user_type: string }[] }).docs[0];
        expect((user?.roles ?? []).map((r) => r.role).sort()).toEqual(["KT User", ROLE].sort());
        expect(user?.user_type).toBe("System User");

        await page.locator('.inner-group-button[data-label="Password"] button').first().click();
        await page.getByRole("menuitem", { name: "Change Password", exact: true }).click();
        const pwd = page.locator(".modal.show").filter({ has: page.locator(".modal-title", { hasText: "Change Password" }) });
        await expect(pwd).toBeVisible();
        await expect(pwd.locator('input[data-fieldname="logout_all_sessions"]')).toBeChecked();
        await pwd.locator('input[data-fieldname="new_password"]').fill(NEW_USER.pwd);
        const changed = page.waitForResponse((r) => isMethod(r, "frappe.core.doctype.user.user.change_password"));
        await pwd.locator(".modal-footer .btn-modal-primary").click();
        const cres = await changed;
        expect(cres.status(), `change_password ${(await cres.text()).slice(0, 300)}`).toBe(200);
        await expect(pwd).toBeHidden();
        await expect(page.getByRole("status").getByText("Password changed", { exact: true })).toBeVisible();
      });

      await test.step("d. B logs in as the new user; revoke/grant read and role removal are visible within 2 s", async () => {
        b = await secondBrowser(browser, NEW_USER);
        errorsB = watchErrors(b.page, { allow: ALLOW });
        const bc = b.context;
        // The grant (b) happens before B logs in: the first request may already read KT Restricted.
        expect(await listAs(bc, DT)).toEqual({ status: 200, names: [SEED] });
        await b.page.goto(`/desk/${DT.toLowerCase().replace(/ /g, "-")}`);
        await expect(b.page.locator(".list-row-container:visible", { hasText: SEED }).first()).toBeVisible({
          timeout: 15_000,
        });

        await openPermissionManager(page);
        await togglePerm(page, "read", 0);
        await eventually(async () => expect((await listAs(bc, DT)).status).toBe(403), {
          timeout: 2000,
          label: "acceptance2 revoke read Custom DocPerm on B",
        });

        await togglePerm(page, "read", 1);
        await eventually(async () => expect(await listAs(bc, DT)).toEqual({ status: 200, names: [SEED] }), {
          timeout: 2000,
          label: "acceptance2 grant read Custom DocPerm on B",
        });

        await openUserForm(page);
        await setRole(page, ROLE, false);
        const saved = await saveForm(page);
        const roles = ((await saved.json()) as { docs: { roles: { role: string }[] }[] }).docs[0]?.roles ?? [];
        expect(roles.map((r) => r.role)).toEqual(["KT User"]);
        await eventually(async () => expect((await listAs(bc, DT)).status).toBe(403), {
          timeout: 2000,
          label: "acceptance2 remove role (Has Role) on B",
        });
        // Still a System User (KT User): B's session stays valid, KT Simple can still be read.
        expect((await listAs(bc, "KT Simple")).status).toBe(200);
      });

      await test.step("e. User Permission through the form: realtime update_user_permissions, list of B", async () => {
        if (!b) throw new Error("B is not logged in yet");
        const bp = b.page;
        const bc = b.context;
        const frames = collectSocketFrames(bp);
        await bp.goto("/desk/kt-simple");
        await expect(bp.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({
          timeout: 15_000,
        });
        if (!OE_WITHOUT_SOCKET) await bp.waitForFunction(() => frappe?.realtime?.socket?.connected === true, null, { timeout: 20_000 });
        const before = await listAs(bc, "KT Simple");
        expect(before.status).toBe(200);
        expect(before.names.length).toBeGreaterThan(1);
        expect(before.names).toContain("kt-simple-seed-1");
        const permsCalled = OE_WITHOUT_SOCKET
          ? undefined
          : bp.waitForResponse(
              (r) =>
                new URL(r.url()).pathname ===
                "/api/method/frappe.core.doctype.user_permission.user_permission.get_current_user_permissions",
              { timeout: 10_000 },
            );

        await page.goto("/desk/user-permission/new");
        await expect.poll(() => page.evaluate(() => Boolean(cur_frm?.doc?.__islocal))).toBe(true);
        await closeDialogs(page);
        await page.evaluate((u) => cur_frm.set_value("user", u), EMAIL);
        await page.evaluate(() => cur_frm.set_value("allow", "KT Simple"));
        await expect(page.locator('[data-fieldname="for_value"] input')).toBeVisible();
        await page.evaluate(() => cur_frm.set_value("for_value", "kt-simple-seed-1"));
        await expect.poll(() => page.evaluate(() => cur_frm.doc.for_value)).toBe("kt-simple-seed-1");
        const saved = await saveForm(page);
        const up = ((await saved.json()) as { docs: Record<string, unknown>[] }).docs[0] ?? {};
        created.userPermission = String(up.name);
        expect([up.user, up.allow, up.for_value, up.apply_to_all_doctypes]).toEqual([
          EMAIL,
          "KT Simple",
          "kt-simple-seed-1",
          1,
        ]);

        // Redis `user_permissions` is dropped synchronously (`on_update` -> `hdel`): B's REST list follows.
        await eventually(async () => expect(await listAs(bc, "KT Simple")).toEqual({ status: 200, names: ["kt-simple-seed-1"] }), {
          timeout: 2000,
          label: "acceptance2 User Permission REST list on B",
        });
        if (OE_WITHOUT_SOCKET) {
          test.info().annotations.push({
            type: "note",
            description: "OE without same-origin socket.io: realtime update_user_permissions is not checked",
          });
          return;
        }
        await eventually(
          async () => {
            const ev = frames.events("update_user_permissions");
            expect(ev.length).toBeGreaterThan(0);
          },
          { timeout: 2000, label: "acceptance2 realtime update_user_permissions on B" },
        );
        expect((await permsCalled)?.status()).toBe(200);
        await eventually(
          async () => {
            const docs = await bp.evaluate(() =>
              (frappe.defaults.get_user_permissions()["KT Simple"] ?? []).map((p: { doc: string }) => p.doc),
            );
            expect(docs).toEqual(["kt-simple-seed-1"]);
          },
          { timeout: 2000, label: "acceptance2 frappe.defaults user permissions Desk B" },
        );
      });

      // After f, B does lose its session (the 401/403 errors in B's Desk are not part of the test), so B's errors are
      // checked here.
      expect(errorsA).toEqual([]);
      expect(errorsB ?? []).toEqual([]);

      await test.step("f. disabling the user in the form on A ends the session of B", async () => {
        if (!b) throw new Error("B is not logged in yet");
        const bc = b.context;
        await openUserForm(page);
        await showTabOf(page, "enabled");
        const enabled = page.locator('input[data-fieldname="enabled"][type="checkbox"]');
        await expect(enabled).toBeChecked();
        await enabled.setChecked(false);
        const saved = await saveForm(page);
        expect(((await saved.json()) as { docs: { enabled: number }[] }).docs[0]?.enabled).toBe(0);
        await eventually(
          async () => {
            const res = await bc.request.get("/api/method/frappe.auth.get_logged_user", {
              headers: { Accept: "application/json" },
            });
            expect([401, 403]).toContain(res.status());
          },
          { timeout: 2000, label: "acceptance2 disabling the user ends the session of B" },
        );
        // A new login of a disabled user is rejected (`auth.py: LoginManager.check_if_enabled` -> 401).
        const fresh = await browser.newContext({ baseURL: requireSecondProcess() });
        try {
          const res = await fresh.request.post("/api/method/login", { form: NEW_USER });
          expect(res.status()).toBe(401);
        } finally {
          await fresh.close();
        }
      });
      expect(errorsA).toEqual([]);
    } finally {
      if (created.userPermission || created.customPerm) {
        const api = await apiAs(page.context()).catch(() => undefined);
        if (created.userPermission) {
          await api
            ?.deleteDoc("User Permission", created.userPermission)
            .catch((e: unknown) => console.error(`delete User Permission: ${String(e)}`));
        }
        if (created.customPerm) {
          const res = await api?.call(`${PM}.reset`, { doctype: DT }).catch(() => undefined);
          if (res && res.status() !== 200) console.error(`permission_manager.reset ${DT}: ${res.status()}`);
        }
      }
      await b?.close();
    }
  });
});
