// FR-AUTH-6 (M5-D14, docs/m5/plan.md bagian 3.2 S6, auth.md 2.4 dan 7.6): setiap Password control Desk memanggil
// `frappe.core.doctype.user.user.test_password_strength` saat `keyup` (debounce 500 ms,
// `public/js/frappe/form/controls/password.js:get_password_strength`) dan hanya memakai `score` untuk indikator
// (`set_strength_indicator`: skor 0-1 "Weak", 2 "Average", 3 "Strong", 4 "Excellent"). Sebelum S6 Karat menjawab 501
// sehingga mengetik di field Password mana pun memunculkan dialog galat. Administrator, KT Types `ktt-001` (fixture
// v2, field `password`); tidak menyimpan apa pun, jadi aman di oracle hidup (M5-D5). Sesi login form ditutup di
// afterEach, juga sesudah tes yang gagal (K-G1-6, review G1 B-9, K-G2-2).
import { expect, test, type Page } from "@playwright/test";
import { allowSocketIo404, login, logout, oeWithoutSocketIo, watchErrors } from "./helpers";

const METHOD = "/api/method/frappe.core.doctype.user.user.test_password_strength";

test.afterEach(async ({ page }) => {
  await logout(page);
});

/**
 * Oracle hidup: msgprint realtime dari job agen lain untuk Administrator bisa membuka dialog kapan saja dan merebut
 * fokus keyboard (pola `desk-workspace.spec.ts:closeDialogs`); tutup dulu sebelum mengetik.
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

async function typePassword(page: Page, value: string) {
  const input = page.locator('[data-fieldname="password"] input');
  await closeDialogs(page);
  await input.fill("");
  // `frappe.call` mengirim argumen form-urlencoded (`request.js:frappe.request.call`, `data: opts.args`); respons
  // dicocokkan dengan nilai lengkap supaya panggilan debounce atas nilai parsial (ketikan > 500 ms) tidak terambil.
  const checked = page.waitForResponse(
    (r) =>
      r.url().includes(METHOD) &&
      r.request().method() === "POST" &&
      (r.request().postDataJSON() as { new_password?: string } | null)?.new_password === value,
  );
  // `fill` tidak memicu `keyup`; ketik per karakter seperti user.
  await input.pressSequentially(value);
  const res = await checked;
  expect(res.status()).toBe(200);
  const body = (await res.json()) as { message?: { score?: number } };
  return body.message?.score;
}

test("indikator kekuatan password KT Types tanpa dialog galat", { tag: "@M5" }, async ({ page }) => {
  // OE (`E2E_TARGET_KIND=oe`) tanpa proksi socket.io (`E2E_OE_SOCKETIO_PORT`, helpers.ts routeOeSocketIo): socket.io
  // OE di port terpisah tanpa nginx, jadi klien realtime Desk gagal menyambung (artefak OE, pola error-log.spec.ts;
  // S24). Oracle hidup, Karat, dan OE berproksi tidak diberi kelonggaran ini.
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io/] : [];
  const errors = watchErrors(page, { allow: [...allowSocketIo404(), ...oeSocket] });
  await login(page);
  await page.goto("/desk/kt-types/ktt-001");
  const field = page.locator('[data-fieldname="password"]');
  const input = field.locator("input");
  await expect(input).toBeVisible();
  // Nilai tersimpan tetap ber-mask (`*********`, `__Auth` terenkripsi) dan bertipe password.
  await expect(input).toHaveAttribute("type", "password");
  await expect(input).toHaveValue(/^\*+$/);

  const indicator = field.locator(".password-strength-indicator");
  const text = indicator.locator(".progress-text");

  expect(await typePassword(page, "admin")).toBe(0);
  await expect(indicator).not.toHaveClass(/hidden/);
  await expect(text).toHaveText("Weak");

  expect(await typePassword(page, "correct horse battery staple 9")).toBe(4);
  await expect(text).toHaveText("Excellent");
  await expect(indicator.locator(".progress-bar")).toHaveClass(/progress-bar-success/);

  // Tidak ada dialog galat dari method ini (msgprint 501 `Karat M1: method ...` sebelum S6); respons >= 500 apa pun
  // sudah dicatat `watchErrors`. Dialog realtime job agen lain di oracle hidup bukan bagian uji ini.
  await expect(page.locator(".modal.show .msgprint", { hasText: /Karat M\d|test_password_strength/ })).toHaveCount(0);
  expect(errors).toEqual([]);
});
