// G6 (docs/m1/gaps.md): Chromium must reach the target through the site name. On this server
// karat.localhost resolves to ::1, while Karat may bind only 127.0.0.1; a failure here means a
// bind/resolution problem, not Desk. Runs before the project `desk`.
import { expect, test } from "@playwright/test";

test("ping through the site name", async ({ page }) => {
  const res = await page.goto("/api/method/ping");
  expect(res?.status()).toBe(200);
  expect(await res?.json()).toEqual({ message: "pong" });
});
