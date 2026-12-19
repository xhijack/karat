// Acceptance 2 M5 (SPEC.md:559, FR-DESK-9; docs/m5/decisions.md M5-D2 butir 2, tafsir U8 d; docs/m5/plan.md bagian
// 3.2 S18; acceptance.md 2.2; users.md 2.1 A-E): user dan role dibuat lewat Desk, izin berlaku tanpa login ulang dan
// tanpa restart di proses lain. A = Administrator di URL target, B = user baru di proses kedua (`secondBrowser`:
// Karat `KARAT_URL_B`, oracle dan OE satu URL).
// - a. Role baru lewat Quick Entry dari list Role (`form/quick_entry.js: QuickEntryForm.insert` -> `frappe.client.save`,
//   role.json `quick_entry` 1, `autoname` `field:role_name`).
// - b. Aturan Role Permission Manager `/desk/permission-manager/KT Restricted` (DocType fixture v4 yang hanya boleh
//   dibaca System Manager): "Add A New Rule" -> `permission_manager.add` (`permissions.py: add_permission`, Custom
//   DocPerm `read` 1 sesudah `setup_custom_perms` menyalin DocPerm standar).
// - c. User baru lewat Quick Entry list User (email, nama depan; tanpa role = Website User), role baru dan `KT User`
//   dicentang di RoleEditor form (`roles_editor.js`, `savedocs`; `user_type` menjadi System User),
//   password lewat dialog "Change Password" (`utils/user.js: show_change_password_dialog` -> `user.py: change_password`,
//   gaps C17). `KT User` membuat user tetap System User sesudah role baru dicabut (acceptance.md temuan 2).
// - d. User baru login di B; Administrator di A mencabut lalu memasang lagi `read` (kotak centang Permission Manager ->
//   `permission_manager.update`, `frappe.clear_cache(doctype)` after-commit) dan mencabut role baru dari form User
//   (`savedocs`, `frappe.clear_cache(user)`); request B berikutnya ke `/api/resource/KT Restricted` mengikuti dalam
//   `eventually(2000 ms)` (latensi dicatat ke anotasi `eventually`, M5-D11 e).
// - e. User Permission KT Simple = `kt-simple-seed-1` dibuat lewat form Desk di A (`user_permission.py:
//   UserPermission.on_update` -> `hdel user_permissions` + realtime `update_user_permissions`): B menerima event,
//   Desk B memanggil `get_current_user_permissions` (`desk.js` 366-374, `defaults.js: update_user_permissions`), dan
//   list KT Simple B hanya `kt-simple-seed-1`. OE tanpa proksi socket.io (`E2E_OE_SOCKETIO_PORT`,
//   helpers.ts routeOeSocketIo) tidak punya socket.io satu origin (gunicorn 404, handoff-s19), jadi di sana bagian
//   realtime dilewati dengan anotasi `catatan`; bagian API selalu.
// - f. Administrator menonaktifkan user lewat form (`user.py: User.on_update` -> `LoginManager.logout(user)` ->
//   `clear_sessions`): sesi B berakhir dalam `eventually(2000 ms)`.
// Oracle hidup: seluruh tes menulis Role, User, Custom DocPerm, dan User Permission, jadi hanya di run berpemulihan
// (`requireRestoredRun`, M5-D5 c). Nama memuat cap unik per percobaan. Pembersihan (`finally`): User Permission
// dihapus, izin KT Restricted dikembalikan ke standar (`permission_manager.reset`); Role dan User (nonaktif) dibiarkan
// karena hapus User D-4 di Karat (S-DOC-21) dan DB dipulihkan sesudah run. Sesi login ditutup walau tes gagal (K-G2-2).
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
// Nama unik per percobaan (bukan per muatan modul), supaya `--repeat-each` dan retry tidak bertabrakan dengan Role dan
// User percobaan sebelumnya di DB yang sama; diisi `freshNames()` di awal tes.
let ROLE = "";
let EMAIL = "";
let FIRST = "";
// Lolos kebijakan password fixture (System Settings `enable_password_policy`, `minimum_password_score` 2).
let NEW_USER: User = { usr: "", pwd: "" };
function freshNames() {
  const stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
  ROLE = `e2e-s18-role-${stamp}`;
  EMAIL = `e2e-s18-${stamp}@example.com`;
  FIRST = `E2E S18 ${stamp}`;
  NEW_USER = { usr: EMAIL, pwd: `Kunci-Acc2#${stamp}-Desk` };
}
const OE_TANPA_SOCKET = oeWithoutSocketIo();
const PM = "frappe.core.page.permission_manager.permission_manager";

// OE tanpa proksi socket.io (`E2E_OE_SOCKETIO_PORT` kosong, helpers.ts routeOeSocketIo): Desk mencoba socket.io satu
// origin (gunicorn 404); klien realtime mencatat galat koneksi berulang di console.
const ALLOW = [...allowSocketIo404(), ...(OE_TANPA_SOCKET ? [/Error connecting to socket\.io: xhr poll error/] : [])];

const isMethod = (r: Response, method: string) =>
  new URL(r.url()).pathname === `/api/method/${method}` && r.request().method() === "POST";
const isSave = (r: Response) => isMethod(r, "frappe.desk.form.save.savedocs");

/** Status dan nama dokumen list REST `doctype` menurut sesi konteks. */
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
 * Dialog msgprint realtime/server yang masih terbuka merebut fokus (pola desk-password.spec.ts `closeDialogs`); tutup
 * sebelum mengetik.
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

/** Klik tombol utama list view (`list_view.js: set_primary_action` "Add <DocType>") dan tunggu dialog Quick Entry. */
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

/** Simpan Quick Entry (tombol "Save" dialog) dan kembalikan respons `frappe.client.save`. */
async function saveQuickEntry(page: Page, dialog: ReturnType<Page["locator"]>) {
  const saved = page.waitForResponse((r) => isMethod(r, "frappe.client.save"));
  await dialog.locator(".modal-footer .btn-modal-primary").click();
  const res = await saved;
  expect(res.status(), `frappe.client.save ${(await res.text()).slice(0, 500)}`).toBe(200);
  return res;
}

/** Buka Permission Manager untuk DocType uji dan tunggu tabel aturannya tampil. */
async function openPermissionManager(page: Page) {
  await page.goto(`/desk/permission-manager/${encodeURIComponent(DT)}`);
  await expect(page.locator('input[data-ptype="read"][data-role="System Manager"]').first()).toBeVisible({
    timeout: 30_000,
  });
}

/** Kotak centang Permission Manager untuk role uji, level 0. */
function permCheck(page: Page, ptype: string) {
  return page.locator(`input[data-ptype="${ptype}"][data-role="${ROLE}"][data-permlevel="0"]`);
}

/** Klik kotak centang `ptype` role uji dan tunggu `permission_manager.update` selesai. */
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

/** Buka form User baru dan tunggu RoleEditor (`frm.reload_doc` pertama di user.js refresh) siap. */
async function openUserForm(page: Page) {
  await page.goto(`/desk/user/${encodeURIComponent(EMAIL)}`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.name)).toBe(EMAIL);
  await page.waitForFunction(() => Boolean(cur_frm?.roles_editor), null, { timeout: 30_000 });
  await closeDialogs(page);
}

/** Pindah ke tab form yang memuat field `fieldname` (form/layout.js: tab dengan `data-fieldname` tab break). */
async function showTabOf(page: Page, fieldname: string) {
  await page.evaluate((f) => {
    const field = cur_frm.fields_dict[f];
    field?.tab?.set_active?.();
  }, fieldname);
}

/** Centang atau hapus centang role di RoleEditor. */
async function setRole(page: Page, role: string, checked: boolean) {
  await showTabOf(page, "roles_html");
  const box = page.locator(`.frappe-control[data-fieldname="roles"] input[type="checkbox"][data-unit="${role}"]`);
  await expect(box).toBeVisible();
  await box.setChecked(checked);
}

/** Simpan form terbuka (Ctrl+S) dan tunggu `savedocs` 200 serta form tidak kotor lagi. */
async function saveForm(page: Page) {
  const saved = page.waitForResponse(isSave);
  await page.keyboard.press("Control+s");
  const res = await saved;
  expect(res.status(), `savedocs ${(await res.text()).slice(0, 500)}`).toBe(200);
  await expect.poll(() => page.evaluate(() => cur_frm?.doc?.__unsaved ?? 0)).toBe(0);
  return res;
}

// Dokumen yang dibuat percobaan ini dan perlu dibersihkan di `finally` lewat sesi Administrator A.
let created: { userPermission?: string; customPerm?: boolean } = {};

test.describe("acceptance 2: user dan role lewat Desk, izin berlaku di proses lain", () => {
  test.afterEach(async ({ page }) => {
    await closeSession(page).catch((e: unknown) => console.error(`afterEach: ${String(e)}`));
  });

  test("a-f. Role, aturan, user, grant/revoke read, cabut role, User Permission, nonaktifkan", { tag: "@M5" }, async ({
    page,
    browser,
  }) => {
    requireRestoredRun("menulis Role, User, Custom DocPerm, User Permission (acceptance 2)");
    test.setTimeout(300_000);
    freshNames();
    created = {};
    const errorsA = watchErrors(page, { allow: ALLOW });
    let b: Awaited<ReturnType<typeof secondBrowser>> | undefined;
    let errorsB: WatchedErrors | undefined;
    try {
      await login(page);

      await test.step("a. Role baru lewat Quick Entry", async () => {
        const dialog = await openQuickEntry(page, "role", "New Role");
        await dialog.locator('[data-fieldname="role_name"] input').fill(ROLE);
        const res = await saveQuickEntry(page, dialog);
        const doc = ((await res.json()) as { message: Record<string, unknown> }).message;
        expect([doc.name, doc.role_name, doc.desk_access]).toEqual([ROLE, ROLE, 1]);
        await expect(dialog).toBeHidden();
        // `quick_entry.js`: alert "{name} saved" 500 ms sesudah dialog ditutup (toast ber-role `status`).
        await expect(page.getByRole("status").getByText(`${ROLE} saved`)).toBeVisible();
      });

      await test.step("b. aturan Role Permission Manager: Add A New Rule KT Restricted", async () => {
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

      await test.step("c. user baru lewat Quick Entry, role lewat RoleEditor, password lewat dialog", async () => {
        const dialog = await openQuickEntry(page, "user", "New User");
        await dialog.locator('[data-fieldname="email"] input').fill(EMAIL);
        await dialog.locator('[data-fieldname="first_name"] input').fill(FIRST);
        const res = await saveQuickEntry(page, dialog);
        const doc = ((await res.json()) as { message: Record<string, unknown> }).message;
        // Tanpa role desk `user_type` = Website User (`user.py: set_system_user`), jadi `check_roles_added` diam.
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

      await test.step("d. B login sebagai user baru; revoke/grant read dan cabut role terlihat <= 2 detik", async () => {
        b = await secondBrowser(browser, NEW_USER);
        errorsB = watchErrors(b.page, { allow: ALLOW });
        const bc = b.context;
        // Grant (b) terjadi sebelum login B: request pertama sudah boleh membaca KT Restricted.
        expect(await listAs(bc, DT)).toEqual({ status: 200, names: [SEED] });
        await b.page.goto(`/desk/${DT.toLowerCase().replace(/ /g, "-")}`);
        await expect(b.page.locator(".list-row-container:visible", { hasText: SEED }).first()).toBeVisible({
          timeout: 15_000,
        });

        await openPermissionManager(page);
        await togglePerm(page, "read", 0);
        await eventually(async () => expect((await listAs(bc, DT)).status).toBe(403), {
          timeout: 2000,
          label: "acceptance2 revoke read Custom DocPerm di B",
        });

        await togglePerm(page, "read", 1);
        await eventually(async () => expect(await listAs(bc, DT)).toEqual({ status: 200, names: [SEED] }), {
          timeout: 2000,
          label: "acceptance2 grant read Custom DocPerm di B",
        });

        await openUserForm(page);
        await setRole(page, ROLE, false);
        const saved = await saveForm(page);
        const roles = ((await saved.json()) as { docs: { roles: { role: string }[] }[] }).docs[0]?.roles ?? [];
        expect(roles.map((r) => r.role)).toEqual(["KT User"]);
        await eventually(async () => expect((await listAs(bc, DT)).status).toBe(403), {
          timeout: 2000,
          label: "acceptance2 cabut role (Has Role) di B",
        });
        // Masih System User (KT User): sesi B tetap berlaku, KT Simple tetap terbaca.
        expect((await listAs(bc, "KT Simple")).status).toBe(200);
      });

      await test.step("e. User Permission lewat form Desk: realtime update_user_permissions dan list B", async () => {
        if (!b) throw new Error("B belum login");
        const bp = b.page;
        const bc = b.context;
        const frames = collectSocketFrames(bp);
        await bp.goto("/desk/kt-simple");
        await expect(bp.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({
          timeout: 15_000,
        });
        if (!OE_TANPA_SOCKET) await bp.waitForFunction(() => frappe?.realtime?.socket?.connected === true, null, { timeout: 20_000 });
        const before = await listAs(bc, "KT Simple");
        expect(before.status).toBe(200);
        expect(before.names.length).toBeGreaterThan(1);
        expect(before.names).toContain("kt-simple-seed-1");
        const permsCalled = OE_TANPA_SOCKET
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

        // Redis `user_permissions` dibuang sinkron (`on_update` -> `hdel`): list REST B mengikuti.
        await eventually(async () => expect(await listAs(bc, "KT Simple")).toEqual({ status: 200, names: ["kt-simple-seed-1"] }), {
          timeout: 2000,
          label: "acceptance2 User Permission list REST di B",
        });
        if (OE_TANPA_SOCKET) {
          test.info().annotations.push({
            type: "catatan",
            description: "OE tanpa socket.io satu origin: realtime update_user_permissions tidak diperiksa",
          });
          return;
        }
        await eventually(
          async () => {
            const ev = frames.events("update_user_permissions");
            expect(ev.length).toBeGreaterThan(0);
          },
          { timeout: 2000, label: "acceptance2 realtime update_user_permissions di B" },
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

      // Sesudah f, B memang kehilangan sesinya (galat 401/403 di Desk B bukan bagian uji), jadi galat B diperiksa di sini.
      expect(errorsA).toEqual([]);
      expect(errorsB ?? []).toEqual([]);

      await test.step("f. nonaktifkan user di form A memutus sesi B", async () => {
        if (!b) throw new Error("B belum login");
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
          { timeout: 2000, label: "acceptance2 nonaktifkan user memutus sesi B" },
        );
        // Login ulang user nonaktif ditolak (`auth.py: LoginManager.check_if_enabled` -> 401).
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
            .catch((e: unknown) => console.error(`hapus User Permission: ${String(e)}`));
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
