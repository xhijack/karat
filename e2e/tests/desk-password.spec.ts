// FR-AUTH-6 (M5-D14, docs/m5/plan.md section 3.2 S6, auth.md 2.4 and 7.6): every Password control in Desk calls
// `frappe.core.doctype.user.user.test_password_strength` on `keyup` (debounce 500 ms,
// `public/js/frappe/form/controls/password.js:get_password_strength`) and only uses `score` for the indicator
// (`set_strength_indicator`: score 0-1 "Weak", 2 "Average", 3 "Strong", 4 "Excellent"). Before S6 Karat answered 501,
// so typing in any Password field brought up an error dialog. Administrator, KT Types `ktt-001` (fixture v2, field
// `password`); nothing is saved, so it is safe on the live oracle (M5-D5). The form login session is closed in
// afterEach, also after a failed test (K-G1-6, review G1 B-9, K-G2-2).
import { expect, test, type Page } from "@playwright/test";
import { allowSocketIo404, login, logout, oeWithoutSocketIo, watchErrors } from "./helpers";

const METHOD = "/api/method/frappe.core.doctype.user.user.test_password_strength";

test.afterEach(async ({ page }) => {
  await logout(page);
});

/**
 * Live oracle: a realtime msgprint from another agent's job for Administrator can open a dialog at any time and take
 * the keyboard focus (the pattern of `desk-workspace.spec.ts:closeDialogs`); close it before typing.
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
  // `frappe.call` sends the arguments form-urlencoded (`request.js:frappe.request.call`, `data: opts.args`); the
  // response is matched on the full value so that a debounce call on a partial value (typing > 500 ms) is not picked
  // up.
  const checked = page.waitForResponse(
    (r) =>
      r.url().includes(METHOD) &&
      r.request().method() === "POST" &&
      (r.request().postDataJSON() as { new_password?: string } | null)?.new_password === value,
  );
  // `fill` does not trigger `keyup`; type character by character like a user.
  await input.pressSequentially(value);
  const res = await checked;
  expect(res.status()).toBe(200);
  const body = (await res.json()) as { message?: { score?: number } };
  return body.message?.score;
}

test("KT Types password strength indicator without an error dialog", { tag: "@M5" }, async ({ page }) => {
  // OE (`E2E_TARGET_KIND=oe`) without a socket.io proxy (`E2E_OE_SOCKETIO_PORT`, helpers.ts routeOeSocketIo): the
  // socket.io of OE is on a separate port without nginx, so Desk's realtime client cannot connect (an OE artifact, the
  // pattern of error-log.spec.ts; S24). The live oracle, Karat and OE with a proxy do not get this leniency.
  const oeSocket = oeWithoutSocketIo() ? [/Error connecting to socket\.io/] : [];
  const errors = watchErrors(page, { allow: [...allowSocketIo404(), ...oeSocket] });
  await login(page);
  await page.goto("/desk/kt-types/ktt-001");
  const field = page.locator('[data-fieldname="password"]');
  const input = field.locator("input");
  await expect(input).toBeVisible();
  // The stored value stays masked (`*********`, encrypted in `__Auth`) and of type password.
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

  // No error dialog from this method (msgprint 501 `Karat M1: method ...` before S6); any response >= 500 is already
  // recorded by `watchErrors`. Realtime dialogs of other agents' jobs on the live oracle are not part of this test.
  await expect(page.locator(".modal.show .msgprint", { hasText: /Karat M\d|test_password_strength/ })).toHaveCount(0);
  expect(errors).toEqual([]);
});
