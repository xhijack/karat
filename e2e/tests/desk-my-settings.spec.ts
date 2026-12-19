// K-G2-8 (Keputusan Gate 2 M4, K-M5-3; docs/m5/plan.md bagian 3.2 S18; users.md 2.1 F dan 2.10): dialog My Settings
// v16 dan form User diri sendiri untuk user terbatas (KT User). Menu user sidebar "My Settings"
// (`ui/sidebar/sidebar.js: user_menu_options` -> `frappe.ui.open_user_settings`) memuat `user_settings_dialog.js`:
// `get_timezones` (GET, sekali per sesi browser) dan `frappe.client.get_value` User sesi (25 field).
// - Tes 1 (aman di oracle hidup, tanpa tulis): user_limited membuka dialog, tab Profile (nilai dari `get_value`,
//   tombol `.change-password-btn` membuka dialog "Change Password" yang ditutup tanpa kirim), Appearance (tiga kartu
//   tema), Session Defaults (field Link dari Session Default Settings fixture v5 `kt5-session-default-1` KT Simple), lalu
//   "View Full Profile" -> form `/desk/user/<self>`: tab Sessions, tabel virtual `active_sessions` (`User.
//   active_sessions`, hanya untuk dirinya sendiri) memuat tepat satu sesi `is_current`.
// - Tes 2 (menulis User, DefaultValue, dan Sessions user baru: di oracle hidup hanya di run berpemulihan,
//   `requireRestoredRun`, M5-D5 c): Administrator membuat user KT User lewat API; user itu punya sesi lain (login API) dan
//   sesi browser. Profile disimpan (`frappe.client.set_value` dict, toast "Saved"), satu switch Forms disimpan otomatis,
//   tema Dark (`user.py: switch_theme`), Session Defaults (`session_default_settings.py: set_session_default_values` ->
//   `frappe.sessions.clear` + reload; default user terbaca di boot), "View Full Profile" -> "Sign Out" baris sesi lain
//   (`user.js: User Session Display.sign_out` -> `user.py: clear_session`, toast "Successfully signed out"; sesi lain
//   berakhir), lalu "Change Password" dari dialog (`utils/user.js: show_change_password_dialog` ->
//   `user.py: change_password`, `logout_all_sessions` 1 mempertahankan sesi sekarang): password baru berlaku, lama tidak.
// Sesi login ditutup walau tes gagal (K-G1-6, K-G2-2); user tes 2 dinonaktifkan di afterEach (hapus User D-4 di
// Karat, S-DOC-21; DB dipulihkan sesudah run).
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
  USER_LIMITED,
  watchErrors,
  type User,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;
declare const frappe: any;

const OE_TANPA_SOCKET = oeWithoutSocketIo();
// OE tanpa proksi socket.io (`E2E_OE_SOCKETIO_PORT` kosong, helpers.ts routeOeSocketIo): Desk mencoba socket.io satu
// origin (gunicorn 404); klien realtime mencatat galat koneksi berulang di console.
const ALLOW = [...allowSocketIo404(), ...(OE_TANPA_SOCKET ? [/Error connecting to socket\.io: xhr poll error/] : [])];
const USER_PY = "frappe.core.doctype.user.user";

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;

/**
 * Buka dialog My Settings dari menu user sidebar dan tunggu panel Profile terisi. Sidebar disembunyikan sampai halaman
 * mengizinkannya (`sidebar.js`: `.hide()` sampai `page_allows_sidebar`), dan halaman awal `/desk` sesudah login tidak
 * menampilkannya, jadi list KT Simple dibuka dulu (pola `www-user-limited.spec.ts: userMenu`). Router v16 boleh menaruh
 * awalan workspace sidebar terakhir (`/desk/kt-sidebar/kt-simple`), jadi hanya akhir path yang dicocokkan (pola
 * `desk-timeline.spec.ts`, bukan `waitListLoaded`).
 */
async function openMySettings(page: Page) {
  await page.goto("/desk/kt-simple");
  await expect(page).toHaveURL(/\/kt-simple(\?|\/view\/list|$)/);
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });
  const loaded = page.waitForResponse((r) => isMethod(r, "frappe.client.get_value"));
  // Pemicu menu user: kepala sidebar (`.dropdown-navbar-user`) atau dock (`dock.js: setup_user_menu`), mana yang tampil.
  await page.locator(".dropdown-navbar-user:visible, .dock-user:visible .dock-user-button").first().click();
  await page.getByRole("menuitem", { name: "My Settings", exact: true }).click();
  const res = await loaded;
  expect(res.status()).toBe(200);
  const dialog = page.locator(".modal.show").filter({ has: page.locator(".settings-dialog") });
  await expect(dialog).toBeVisible();
  await expect(dialog.locator('input[data-fieldname="first_name"]')).toBeVisible();
  return { dialog, data: ((await res.json()) as { message: Record<string, unknown> }).message };
}

/** Pindah tab dialog My Settings (`settings_dialog.js`: tombol `.settings-dialog-tab-item[data-tab-id]`). */
async function openTab(dialog: ReturnType<Page["locator"]>, id: string) {
  await dialog.locator(`.settings-dialog-tab-item[data-tab-id="${id}"]`).click();
}

/** Tombol aksi panel aktif dialog My Settings (header panel, `SettingsPanel.make_action`). */
function panelAction(dialog: ReturnType<Page["locator"]>, label: string) {
  return dialog.locator(".settings-dialog-panel:visible .settings-dialog-panel-actions button", { hasText: label });
}

/** "View Full Profile" -> form User diri sendiri, tab Sessions; kembalikan baris `active_sessions`. */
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

test("user_limited: dialog My Settings, Change Password tanpa kirim, View Full Profile dan tabel sesi", { tag: "@M5" }, async ({
  page,
}) => {
  const errors = watchErrors(page, { allow: ALLOW });
  await login(page, USER_LIMITED);
  const { dialog, data } = await openMySettings(page);

  await test.step("Profile: nilai dari get_value, tombol Change Password", async () => {
    // `client.py: get_value` -> `get_list(fields=...)`: role `Desk User` hanya punya `select` atas User (user.json), jadi
    // dari 25 field dialog hanya `full_name` (field cari/judul) yang diizinkan; panel Profile dan switch tampil kosong
    // (perilaku oracle dan OE, juga untuk dirinya sendiri).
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

  await test.step("Appearance dan Session Defaults tampil", async () => {
    await openTab(dialog, "appearance");
    await expect(dialog.locator(".theme-card-label")).toHaveText(["Automatic", "Light", "Dark", "Compact", "Full Width", "Pinned", "Floating"]);
    await openTab(dialog, "session-defaults");
    await expect(dialog.locator('.frappe-control[data-fieldname="kt_simple"] input')).toBeVisible();
  });

  await test.step("View Full Profile: form User sendiri, satu sesi current", async () => {
    const rows = await openFullProfile(page, dialog, USER_LIMITED.usr);
    expect(rows.filter((r) => r.is_current === 1)).toHaveLength(1);
    // Tabel permlevel 1 (`roles`) dikosongkan untuk user tanpa akses permlevel itu (`load.py: getdoc` ->
    // `Document.apply_fieldlevel_read_permissions`): oracle mengirim daftar kosong.
    expect(await page.evaluate(() => cur_frm.doc.roles)).toEqual([]);
  });

  expect(errors).toEqual([]);
});

test.describe("user baru: simpan pengaturan, Sign Out sesi lain, Change Password", () => {
  // Nama unik per percobaan (bukan per muatan modul) supaya `--repeat-each` dan retry membuat user baru.
  let stamp = "";
  let USER: User = { usr: "", pwd: "" };
  let NEW_PWD = "";
  let admin: BrowserContext | undefined;
  let other: BrowserContext | undefined;

  // Per percobaan: user tes dinonaktifkan, sesi Administrator API dan sesi lain (bila Sign Out gagal) ditutup.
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
    if (res && res.status() !== 200) console.error(`nonaktifkan ${USER.usr}: ${res.status()}`);
    const page = await admin.newPage().catch(() => undefined);
    if (page) await logout(page);
    await admin.close();
    admin = undefined;
  });

  test("Profile, switch, tema, Session Defaults, Sign Out sesi lain, Change Password", { tag: "@M5" }, async ({
    page,
    browser,
  }) => {
    requireRestoredRun("menulis User, DefaultValue, dan Sessions user baru (K-G2-8)");
    test.setTimeout(180_000);
    stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
    USER = { usr: `e2e-s18-set-${stamp}@example.com`, pwd: `Kunci-Set3#${stamp}-Awal` };
    NEW_PWD = `Kunci-Set3#${stamp}-Baru`;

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

    // Sesi lain user yang sama (login API), yang nanti di-Sign Out dari tabel sesi.
    other = await browser.newContext({ baseURL: baseUrlFor() });
    await loginApi(other, USER);
    expect(await loggedUser(other)).toBe(USER.usr);

    const errors = watchErrors(page, { allow: ALLOW });
    await login(page, USER);
    let { dialog } = await openMySettings(page);

    await test.step("Profile: simpan nama (set_value dict), toast Saved", async () => {
      const first = `E2E S18 Ubah ${stamp}`;
      await dialog.locator('input[data-fieldname="first_name"]').fill(first);
      await dialog.locator('input[data-fieldname="last_name"]').fill("Pengaturan");
      const saved = page.waitForResponse((r) => isMethod(r, "frappe.client.set_value"));
      await panelAction(dialog, "Save").click();
      const res = await saved;
      expect(res.status(), `set_value ${(await res.text()).slice(0, 300)}`).toBe(200);
      const sent = new URLSearchParams(res.request().postData() ?? "");
      expect(JSON.parse(sent.get("fieldname") ?? "{}")).toEqual({
        first_name: first,
        middle_name: "",
        last_name: "Pengaturan",
        username: "",
      });
      const doc = (await res.json()).message as { first_name: string; last_name: string; full_name: string };
      expect([doc.first_name, doc.last_name, doc.full_name]).toEqual([first, "Pengaturan", `${first} Pengaturan`]);
      await expect(page.getByRole("status").getByText("Saved", { exact: true }).first()).toBeVisible();
    });

    await test.step("Forms: switch Show timeline disimpan otomatis", async () => {
      await openTab(dialog, "forms");
      const sw = dialog.locator('input[data-fieldname="timeline"]');
      // Nilai switch dari `get_value` dialog, yang untuk user `Desk User` tanpa `read` User tidak memuat `timeline`
      // (lihat tes 1), jadi switch mulai mati walau kolom User bernilai 1 (bawaan user.json).
      await expect(sw).not.toBeChecked();
      const saved = page.waitForResponse((r) => isMethod(r, "frappe.client.set_value"));
      // Checkbox asli tersembunyi di dalam `<label class="switch-control">` (`controls/switch.js: make_wrapper`), jadi
      // yang diklik visual switch-nya.
      await dialog.locator('label.switch-control:has(input[data-fieldname="timeline"]) .switch-visual').click();
      const res = await saved;
      await expect(sw).toBeChecked();
      expect(res.status(), `set_value ${(await res.text()).slice(0, 300)}`).toBe(200);
      const sent = new URLSearchParams(res.request().postData() ?? "");
      expect([sent.get("fieldname"), sent.get("value")]).toEqual(["timeline", "1"]);
      expect(((await res.json()).message as { timeline: number }).timeline).toBe(1);
    });

    await test.step("Appearance: tema Dark (switch_theme)", async () => {
      await openTab(dialog, "appearance");
      const switched = page.waitForResponse((r) => isMethod(r, `${USER_PY}.switch_theme`));
      await dialog.locator(".theme-card", { has: page.locator(".theme-card-label", { hasText: /^Dark$/ }) }).click();
      const res = await switched;
      expect(res.status()).toBe(200);
      expect(new URLSearchParams(res.request().postData() ?? "").get("theme")).toBe("Dark");
      await expect(page.locator("html")).toHaveAttribute("data-theme-mode", "dark");
    });

    await test.step("Session Defaults: set_session_default_values lalu reload", async () => {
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

    await test.step("View Full Profile: Sign Out sesi lain", async () => {
      ({ dialog } = await openMySettings(page));
      const rows = await openFullProfile(page, dialog, USER.usr);
      expect(rows.map((r) => r.is_current).sort()).toEqual([0, 1]);
      const target = rows.find((r) => r.is_current === 0);
      if (!target) throw new Error("baris sesi lain tidak ada");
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

    await test.step("Change Password dari dialog My Settings", async () => {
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
      // `clear_sessions(keep_current=True)`: sesi sekarang tetap berlaku.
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
