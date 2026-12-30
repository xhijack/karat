// K-G2-8 (Gate 2 decision of M4, K-M5-3; docs/m5/plan.md section 3.2 S18; users.md 2.1 F and 2.10): the My Settings
// dialog of v16 and the own User form for a limited user (KT User). The user menu of the sidebar, "My Settings"
// (`ui/sidebar/sidebar.js: user_menu_options` -> `frappe.ui.open_user_settings`), loads `user_settings_dialog.js`:
// `get_timezones` (GET, once per browser session) and `frappe.client.get_value` of the session User (25 fields).
// - Test 1 (safe on the live oracle, no writes): user_limited opens the dialog, the tab Profile (values from
//   `get_value`, the button `.change-password-btn` opens the dialog "Change Password", which is closed without
//   sending), Appearance (three theme cards), Session Defaults (Link field from the Session Default Settings of fixture
//   v5 `kt5-session-default-1` KT Simple), then "View Full Profile" -> the form `/desk/user/<self>`: the tab Sessions,
//   the virtual table `active_sessions` (`User. active_sessions`, only for the user itself) has exactly one
//   `is_current` session.
// - Test 2 (writes User, DefaultValue and Sessions of a new user: on the live oracle only in a run with a restore,
//   `requireRestoredRun`, M5-D5 c): Administrator creates a KT User user through the API; that user has another session
//   (API login) and a browser session. The profile is saved (`frappe.client.set_value` dict, toast "Saved"), one Forms
//   switch saves automatically, the Dark theme (`user.py: switch_theme`), Session Defaults
//   (`session_default_settings.py: set_session_default_values` -> `frappe.sessions.clear` + reload; the user default is
//   read in the boot), "View Full Profile" -> "Sign Out" on the row of the other session
//   (`user.js: User Session Display.sign_out` -> `user.py: clear_session`, toast "Successfully signed out"; the other
//   session ends), then "Change Password" from the dialog (`utils/user.js: show_change_password_dialog` ->
//   `user.py: change_password`, `logout_all_sessions` 1 keeps the current session): the new password works, the old one
//   does not.
// Login sessions are closed even if a test fails (K-G1-6, K-G2-2); the user of test 2 is disabled in afterEach
// (deleting a User is D-4 in Karat, S-DOC-21; the DB is restored after the run).
import { expect, test, type BrowserContext, type Page, type Response } from "@playwright/test";
import {
  ADMIN,
  allowSocketIo404,
  apiAs,
  baseUrlFor,
  closeSession,
  loggedUser,
  login,
  loginApi,
  logout,
  oeWithoutSocketIo,
  requireRestoredRun,
  TARGET,
  USER_LIMITED,
  watchErrors,
  type User,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;
declare const frappe: any;

const OE_WITHOUT_SOCKET = oeWithoutSocketIo();
// OE without a socket.io proxy (`E2E_OE_SOCKETIO_PORT` empty, helpers.ts routeOeSocketIo): Desk tries socket.io on the
// same origin (gunicorn 404); the realtime client logs repeated connection errors in the console.
const ALLOW = [...allowSocketIo404(), ...(OE_WITHOUT_SOCKET ? [/Error connecting to socket\.io: xhr poll error/] : [])];
const USER_PY = "frappe.core.doctype.user.user";

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;

/**
 * Opens the My Settings dialog from the user menu of the sidebar and waits until the Profile panel is filled. The
 * sidebar is hidden until the page allows it (`sidebar.js`: `.hide()` until `page_allows_sidebar`), and the first page
 * `/desk` after login does not show it, so the KT Simple list is opened first (the pattern of
 * `www-user-limited.spec.ts: userMenu`). The v16 router may put in the prefix of the last sidebar workspace
 * (`/desk/kt-sidebar/kt-simple`), so only the end of the path is matched (the pattern of `desk-timeline.spec.ts`, not
 * `waitListLoaded`).
 */
async function openMySettings(page: Page) {
  await page.goto("/desk/kt-simple");
  await expect(page).toHaveURL(/\/kt-simple(\?|\/view\/list|$)/);
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });
  const loaded = page.waitForResponse((r) => isMethod(r, "frappe.client.get_value"));
  // What opens the user menu: the sidebar header (`.dropdown-navbar-user`) or the dock (`dock.js: setup_user_menu`),
  // whichever is shown.
  await page.locator(".dropdown-navbar-user:visible, .dock-user:visible .dock-user-button").first().click();
  await page.getByRole("menuitem", { name: "My Settings", exact: true }).click();
  const res = await loaded;
  expect(res.status()).toBe(200);
  const dialog = page.locator(".modal.show").filter({ has: page.locator(".settings-dialog") });
  await expect(dialog).toBeVisible();
  await expect(dialog.locator('input[data-fieldname="first_name"]')).toBeVisible();
  return { dialog, data: ((await res.json()) as { message: Record<string, unknown> }).message };
}

/** Switches the My Settings dialog tab (`settings_dialog.js`: button `.settings-dialog-tab-item[data-tab-id]`). */
async function openTab(dialog: ReturnType<Page["locator"]>, id: string) {
  await dialog.locator(`.settings-dialog-tab-item[data-tab-id="${id}"]`).click();
}

/** Action button of the active My Settings dialog panel (panel header, `SettingsPanel.make_action`). */
function panelAction(dialog: ReturnType<Page["locator"]>, label: string) {
  return dialog.locator(".settings-dialog-panel:visible .settings-dialog-panel-actions button", { hasText: label });
}

/** "View Full Profile" -> the user's own User form, Sessions tab; returns the `active_sessions` rows. */
async function openFullProfile(page: Page, dialog: ReturnType<Page["locator"]>, user: string) {
  await openTab(dialog, "profile");
  await panelAction(dialog, "View Full Profile").click();
  await expect(dialog).toBeHidden();
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(user);
  await expect.poll(() => page.evaluate(() => cur_frm?.doctype)).toBe("User");
  await page.evaluate(() => cur_frm.fields_dict.active_sessions?.tab?.set_active?.());
  await expect(page.locator('.frappe-control[data-fieldname="active_sessions"]')).toBeVisible();
  return sessionRows(page);
}

type SessionRow = { name: string; is_current: number; ip_address?: string };

async function sessionRows(page: Page): Promise<SessionRow[]> {
  return page.evaluate(() =>
    (cur_frm.doc.active_sessions ?? []).map((r: SessionRow) => ({ name: r.name, is_current: r.is_current })),
  );
}

test.afterEach(async ({ page }) => {
  await closeSession(page).catch((e: unknown) => console.error(`afterEach: ${String(e)}`));
});

test("user_limited: My Settings dialog, Change Password without submit, View Full Profile and sessions table", {
  tag: "@M5",
}, async ({
  page,
}) => {
  const errors = watchErrors(page, { allow: ALLOW });
  await login(page, USER_LIMITED);
  const { dialog, data } = await openMySettings(page);

  await test.step("Profile: values from get_value, Change Password button", async () => {
    // `client.py: get_value` -> `get_list(fields=...)`: the role `Desk User` only has `select` on User (user.json), so
    // of the 25 dialog fields only `full_name` (search/title field) is allowed; the Profile panel and the switches show
    // empty (behaviour of the oracle and OE, also for the user itself).
    expect(Object.keys(data)).toEqual(["full_name"]);
    await expect(dialog.locator('input[data-fieldname="first_name"]')).toHaveValue(String(data.first_name ?? ""));
    await expect(dialog.locator('input[data-fieldname="last_name"]')).toHaveValue(String(data.last_name ?? ""));
    await expect(panelAction(dialog, "Save")).toBeVisible();

    await dialog.locator(".change-password-btn").click();
    const pwd = page
      .locator(".modal.show")
      .filter({ has: page.locator(".modal-title", { hasText: "Change Password" }) });
    await expect(pwd).toBeVisible();
    await expect(pwd.locator('input[data-fieldname="new_password"]')).toBeVisible();
    await expect(pwd.locator('input[data-fieldname="logout_all_sessions"]')).toBeChecked();
    await page.keyboard.press("Escape");
    await expect(pwd).toBeHidden();
  });

  await test.step("Appearance and Session Defaults are shown", async () => {
    await openTab(dialog, "appearance");
    await expect(dialog.locator(".theme-card-label")).toHaveText([
      "Automatic", "Light", "Dark",
      // Karat's look (DEV-122).
      ...(TARGET === "karat" ? ["Graphite", "White Paper"] : []),
      "Compact", "Full Width", "Pinned", "Floating",
    ]);
    await openTab(dialog, "session-defaults");
    await expect(dialog.locator('.frappe-control[data-fieldname="kt_simple"] input')).toBeVisible();
  });

  await test.step("View Full Profile: own User form, one current session", async () => {
    const rows = await openFullProfile(page, dialog, USER_LIMITED.usr);
    expect(rows.filter((r) => r.is_current === 1)).toHaveLength(1);
    // A permlevel 1 table (`roles`) is emptied for a user without access to that permlevel (`load.py: getdoc` ->
    // `Document.apply_fieldlevel_read_permissions`): the oracle sends an empty list.
    expect(await page.evaluate(() => cur_frm.doc.roles)).toEqual([]);
  });

  expect(errors).toEqual([]);
});

test.describe("new user: save settings, Sign Out of other session, Change Password", () => {
  // A name unique per attempt (not per module load) so that `--repeat-each` and retries create a new user.
  let stamp = "";
  let USER: User = { usr: "", pwd: "" };
  let NEW_PWD = "";
  let admin: BrowserContext | undefined;
  let other: BrowserContext | undefined;

  // Per attempt: the test user is disabled, the Administrator API session and the other session (if Sign Out failed)
  // are closed.
  test.afterEach(async () => {
    if (other) {
      const p = await other.newPage().catch(() => undefined);
      if (p && (await loggedUser(other).catch(() => null))) await logout(p);
      await other.close();
      other = undefined;
    }
    if (!admin) return;
    const api = await apiAs(admin).catch(() => undefined);
    const res = await api
      ?.call("frappe.client.set_value", { doctype: "User", name: USER.usr, fieldname: "enabled", value: 0 })
      .catch(() => undefined);
    if (res && res.status() !== 200) console.error(`disable ${USER.usr}: ${res.status()}`);
    const page = await admin.newPage().catch(() => undefined);
    if (page) await logout(page);
    await admin.close();
    admin = undefined;
  });

  test("Profile, switch, theme, Session Defaults, Sign Out of other session, Change Password", { tag: "@M5" }, async ({
    page,
    browser,
  }) => {
    requireRestoredRun("writes the User, DefaultValue, and Sessions of a new user (K-G2-8)");
    test.setTimeout(180_000);
    stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
    USER = { usr: `e2e-s18-set-${stamp}@example.com`, pwd: `Key-Set3#${stamp}-First` };
    NEW_PWD = `Key-Set3#${stamp}-Second`;

    admin = await browser.newContext({ baseURL: baseUrlFor() });
    await loginApi(admin, ADMIN);
    const api = await apiAs(admin);
    const ins = await api.call("frappe.client.insert", {
      doc: {
        doctype: "User",
        email: USER.usr,
        first_name: `E2E S18 Set ${stamp}`,
        send_welcome_email: 0,
        new_password: USER.pwd,
        roles: [{ role: "KT User" }],
      },
    });
    expect(ins.status(), `insert User ${(await ins.text()).slice(0, 300)}`).toBe(200);

    // Another session of the same user (API login), which is signed out later from the session table.
    other = await browser.newContext({ baseURL: baseUrlFor() });
    await loginApi(other, USER);
    expect(await loggedUser(other)).toBe(USER.usr);

    const errors = watchErrors(page, { allow: ALLOW });
    await login(page, USER);
    let { dialog } = await openMySettings(page);

    await test.step("Profile: save the name (set_value dict), Saved toast", async () => {
      const first = `E2E S18 Changed ${stamp}`;
      await dialog.locator('input[data-fieldname="first_name"]').fill(first);
      await dialog.locator('input[data-fieldname="last_name"]').fill("Surname");
      const saved = page.waitForResponse((r) => isMethod(r, "frappe.client.set_value"));
      await panelAction(dialog, "Save").click();
      const res = await saved;
      expect(res.status(), `set_value ${(await res.text()).slice(0, 300)}`).toBe(200);
      const sent = new URLSearchParams(res.request().postData() ?? "");
      expect(JSON.parse(sent.get("fieldname") ?? "{}")).toEqual({
        first_name: first,
        middle_name: "",
        last_name: "Surname",
        username: "",
      });
      const doc = (await res.json()).message as { first_name: string; last_name: string; full_name: string };
      expect([doc.first_name, doc.last_name, doc.full_name]).toEqual([first, "Surname", `${first} Surname`]);
      await expect(page.getByRole("status").getByText("Saved", { exact: true }).first()).toBeVisible();
    });

    await test.step("Forms: the Show timeline switch is saved automatically", async () => {
      await openTab(dialog, "forms");
      const sw = dialog.locator('input[data-fieldname="timeline"]');
      // The switch values come from `get_value` of the dialog, which has no `timeline` for a `Desk User` user without
      // `read` on User (see test 1), so the switch starts off although the User column is 1 (default of user.json).
      await expect(sw).not.toBeChecked();
      const saved = page.waitForResponse((r) => isMethod(r, "frappe.client.set_value"));
      // The real checkbox is hidden inside `<label class="switch-control">` (`controls/switch.js: make_wrapper`), so
      // the click goes to the visual switch.
      await dialog.locator('label.switch-control:has(input[data-fieldname="timeline"]) .switch-visual').click();
      const res = await saved;
      await expect(sw).toBeChecked();
      expect(res.status(), `set_value ${(await res.text()).slice(0, 300)}`).toBe(200);
      const sent = new URLSearchParams(res.request().postData() ?? "");
      expect([sent.get("fieldname"), sent.get("value")]).toEqual(["timeline", "1"]);
      expect(((await res.json()).message as { timeline: number }).timeline).toBe(1);
    });

    await test.step("Appearance: Dark theme (switch_theme)", async () => {
      await openTab(dialog, "appearance");
      const switched = page.waitForResponse((r) => isMethod(r, `${USER_PY}.switch_theme`));
      await dialog.locator(".theme-card", { has: page.locator(".theme-card-label", { hasText: /^Dark$/ }) }).click();
      const res = await switched;
      expect(res.status()).toBe(200);
      expect(new URLSearchParams(res.request().postData() ?? "").get("theme")).toBe("Dark");
      await expect(page.locator("html")).toHaveAttribute("data-theme-mode", "dark");
    });

    await test.step("Session Defaults: set_session_default_values, then reload", async () => {
      await openTab(dialog, "session-defaults");
      const input = dialog.locator('.frappe-control[data-fieldname="kt_simple"] input');
      await input.fill("kt-simple-seed-1");
      await input.blur();
      await expect(input).toHaveValue("kt-simple-seed-1");
      const saved = page.waitForResponse((r) =>
        isMethod(r, "frappe.core.doctype.session_default_settings.session_default_settings.set_session_default_values"),
      );
      const reloaded = page.waitForEvent("load", { timeout: 30_000 });
      await panelAction(dialog, "Save").click();
      const res = await saved;
      expect(res.status(), `set_session_default_values ${(await res.text()).slice(0, 300)}`).toBe(200);
      expect((await res.json()).message).toBe("success");
      // `frappe.ui.toolbar.clear_cache` -> `frappe.sessions.clear` -> `location.reload(true)`.
      await reloaded;
      await page.waitForFunction(() => Boolean(frappe?.boot?.user), null, { timeout: 30_000 });
      expect(await page.evaluate(() => frappe.defaults.get_user_default("kt_simple"))).toBe("kt-simple-seed-1");
      expect(await page.evaluate(() => frappe.boot.user.desk_theme)).toBe("Dark");
    });

    await test.step("View Full Profile: Sign Out of the other session", async () => {
      ({ dialog } = await openMySettings(page));
      const rows = await openFullProfile(page, dialog, USER.usr);
      expect(rows.map((r) => r.is_current).sort()).toEqual([0, 1]);
      const target = rows.find((r) => r.is_current === 0);
      if (!target) throw new Error("there is no row for the other session");
      const row = page.locator(`.frappe-control[data-fieldname="active_sessions"] .grid-row[data-name="${target.name}"]`);
      await row.hover();
      await row.locator(".btn-open-row").click();
      const signOut = page.locator('.grid-row-open .frappe-control[data-fieldname="sign_out"] button');
      await expect(signOut).toBeVisible();
      const cleared = page.waitForResponse((r) => isMethod(r, `${USER_PY}.clear_session`));
      await signOut.click();
      const res = await cleared;
      expect(res.status(), `clear_session ${(await res.text()).slice(0, 300)}`).toBe(200);
      expect(new URLSearchParams(res.request().postData() ?? "").get("sid_hash")).toBe(target.name);
      await expect(page.getByRole("status").getByText("Successfully signed out", { exact: true })).toBeVisible();
      await expect.poll(async () => (await sessionRows(page)).map((r) => r.is_current)).toEqual([1]);
      expect(await loggedUser(other as BrowserContext)).toBeNull();
      expect(await loggedUser(page.context())).toBe(USER.usr);
    });

    await test.step("Change Password from the My Settings dialog", async () => {
      ({ dialog } = await openMySettings(page));
      await dialog.locator(".change-password-btn").click();
      const pwd = page
        .locator(".modal.show")
        .filter({ has: page.locator(".modal-title", { hasText: "Change Password" }) });
      await expect(pwd).toBeVisible();
      await pwd.locator('input[data-fieldname="new_password"]').fill(NEW_PWD);
      const changed = page.waitForResponse((r) => isMethod(r, `${USER_PY}.change_password`));
      await pwd.locator(".modal-footer .btn-modal-primary").click();
      const res = await changed;
      expect(res.status(), `change_password ${(await res.text()).slice(0, 300)}`).toBe(200);
      const sent = new URLSearchParams(res.request().postData() ?? "");
      expect([sent.get("user"), sent.get("logout_all_sessions")]).toEqual([USER.usr, "1"]);
      await expect(pwd).toBeHidden();
      await expect(page.getByRole("status").getByText("Password changed", { exact: true })).toBeVisible();
      // `clear_sessions(keep_current=True)`: the current session stays valid.
      expect(await loggedUser(page.context())).toBe(USER.usr);

      const fresh = await browser.newContext({ baseURL: baseUrlFor() });
      try {
        const old = await fresh.request.post("/api/method/login", { form: USER });
        expect(old.status()).toBe(401);
        await loginApi(fresh, { usr: USER.usr, pwd: NEW_PWD });
        expect(await loggedUser(fresh)).toBe(USER.usr);
        const p = await fresh.newPage();
        await logout(p);
      } finally {
        await fresh.close();
      }
    });

    expect(errors).toEqual([]);
  });
});
