// Acceptance 1 M4, varian User Permission (docs/m4/acceptance.md 2.6 dan 7.3 butir 2; gaps V6): Link autocomplete
// KT Simple untuk user_perm terfilter User Permission per `reference_doctype`. Fixture: kt-simple-seed-1 dan
// kt-m2-002 (`is_default`) untuk semua DocType, kt-simple-seed-3 hanya untuk KT Parent (`applicable_for`).
// Upstream: frappe/desk/search.py `search_link` (filter `reference_doctype`), frappe/client.py
// `validate_link_and_fetch` (`{}` bila search_widget tidak memberi hasil), Desk link.js (nilai tidak sah dikosongkan),
// public/js/frappe/model/create_new.js `get_default_value` (default dari User Permission `is_default`).
// Hanya membuka form baru tanpa menyimpan: tidak menulis ke oracle.
import { expect, test, type Page, type Request } from "@playwright/test";
import { login, logout, USER_PERM, watchErrors } from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;

/** Parameter request Frappe: query string ditambah body form (GET maupun QUERY/POST). */
function params(req: Request): URLSearchParams {
  const p = new URL(req.url()).searchParams;
  const body = req.postData();
  if (body) for (const [k, v] of new URLSearchParams(body)) p.append(k, v);
  return p;
}

const isMethod = (req: Request, method: string) => new URL(req.url()).pathname === `/api/method/${method}`;

async function openNew(page: Page, route: string, doctype: string) {
  await page.goto(`/desk/${route}/new`);
  await expect.poll(() => page.evaluate(() => cur_frm?.doctype)).toBe(doctype);
}

/** Kosongkan Link, tunggu `search_link` dengan reference_doctype yang diharapkan, kembalikan nilai respons dan opsi. */
async function linkOptions(page: Page, fieldname: string, referenceDoctype: string) {
  const input = page.locator(`input[data-fieldname="${fieldname}"]`).first();
  const searched = page.waitForResponse((r) => {
    const p = params(r.request());
    return (
      isMethod(r.request(), "frappe.desk.search.search_link") &&
      p.get("reference_doctype") === referenceDoctype &&
      p.get("txt") === ""
    );
  });
  await input.click();
  await input.fill("");
  const res = await searched;
  expect(res.status()).toBe(200);
  const p = params(res.request());
  expect(p.get("doctype")).toBe("KT Simple");
  expect(p.get("link_fieldname")).toBe(fieldname);
  const values = ((await res.json()).message as { value: string }[]).map((r) => r.value).sort();
  const shown = page.locator(`div[data-fieldname="${fieldname}"] [role="option"] p[title^="kt-"]`);
  await expect(shown).toHaveCount(values.length);
  const titles = (await shown.evaluateAll((els) => els.map((e) => e.getAttribute("title") ?? ""))).sort();
  expect(titles).toEqual(values);
  return values;
}

// Sesi login form user_perm ditutup juga sesudah tes yang gagal (K-G2-2, review G1 B-9): POST logout bertoken CSRF.
test.afterEach(async ({ page }) => {
  await logout(page);
});

test("user_perm: Link KT Simple terfilter User Permission per reference_doctype", { tag: "@M4" }, async ({ page }) => {
  // Tanpa error console yang diizinkan: nilai Link yang ditolak dikosongkan tanpa error (link.js).
  const errors = watchErrors(page, { allow: [] });
  await login(page, USER_PERM);

  await test.step("KT Validate: default kt-m2-002, opsi hanya kt-m2-002 dan kt-simple-seed-1", async () => {
    await openNew(page, "kt-validate", "KT Validate");
    // `is_default` User Permission mengisi Link form baru (create_new.js `get_default_value`).
    await expect(page.locator('input[data-fieldname="kt_simple"]')).toHaveValue("kt-m2-002");
    expect(await linkOptions(page, "kt_simple", "KT Validate")).toEqual(["kt-m2-002", "kt-simple-seed-1"]);
  });

  await test.step("KT Validate: kt-simple-seed-2 yang diketik ditolak dan dikosongkan", async () => {
    const input = page.locator('input[data-fieldname="kt_simple"]');
    const validated = page.waitForResponse(
      (r) =>
        isMethod(r.request(), "frappe.client.validate_link_and_fetch") &&
        params(r.request()).get("docname") === "kt-simple-seed-2",
    );
    await input.fill("");
    await input.pressSequentially("kt-simple-seed-2", { delay: 30 });
    await input.blur();
    const res = await validated;
    expect(res.status()).toBe(200);
    expect(await res.json()).toEqual({ message: {} });
    await expect(input).toHaveValue("");
    await expect.poll(() => page.evaluate(() => cur_frm.doc.kt_simple ?? null)).toBeNull();
  });

  await test.step("KT Parent: applicable_for menambah kt-simple-seed-3", async () => {
    await openNew(page, "kt-parent", "KT Parent");
    expect(await linkOptions(page, "simple", "KT Parent")).toEqual([
      "kt-m2-002",
      "kt-simple-seed-1",
      "kt-simple-seed-3",
    ]);
  });

  expect(errors).toEqual([]);
});
