// G6 (docs/m1/gaps.md): Chromium harus menjangkau target lewat nama site. Di server ini
// karat.localhost resolve ke ::1, sedangkan Karat bisa bind 127.0.0.1 saja; gagal di sini berarti
// masalah bind/resolusi, bukan Desk. Dijalankan sebelum project `desk`.
import { expect, test } from "@playwright/test";

test("ping lewat nama site", async ({ page }) => {
  const res = await page.goto("/api/method/ping");
  expect(res?.status()).toBe(200);
  expect(await res?.json()).toEqual({ message: "pong" });
});
