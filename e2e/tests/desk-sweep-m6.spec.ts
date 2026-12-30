// M6 button sweep (docs/m6/plan.md section 5.2 S21; pattern of desk-sweep-m5.spec.ts): the lists and forms of the M6
// DocTypes (controller table `SPEC.md:412`) are opened as Administrator and `user_limited`, and the buttons that are
// safe are clicked. Condition on both targets: zero 5xx (including 501 `Karat M1:`) and zero console errors. Buttons
// that lead to a D-4 path are NOT clicked: the button is checked for presence and then listed in [`D4_PATHS`]; the last
// test matches that list with `docs/stubs.md`.
//
// Upstream buttons and loads (frappe v16.63.1):
// - DocType (`core/doctype/doctype/doctype.js`): `onload` -> `run_doc_method check_pending_migration`; the button "Go
//   to ... List" (clicked by desk-doctype.spec.ts); list "+ Add" -> dialog "Create New DocType" (`doctype_list.js`).
// - Module Def (`module_def.js`, `module_def_list.js`): `module_def.get_installed_apps` (GET, without `only_for`).
// - Report (`core/doctype/report/report.js`): "Show Report", "Set Print Defaults" (dialog), "Disable Report" /
//   "Enable Report" (`toggle_disable`). The last two only for a standard report and a user with `write`.
// - Print Style (`print_style.js`): "Print Settings" -> `Print Settings.onload` reads `Print Style.preview`.
// - The print page (`printing/page/print/print.js`): preview `printview.get_html_and_style`, `get_print_styles`, print
//   style, menu; "Set as Default Format" and "Customize" only for those who may write and create a Print Format.
// - Email Queue (`email_queue_list.js`): "Suspend Sending" / "Resume Sending" (`toggle_sending`).
// - Email Account (`email_account.js`): new form -> `frappe.core.api.file.get_max_file_size`. "Pull Emails" is only on
//   a saved incoming account, which the fixture does not have and D-4 rejects on save (S-DOC-25), so it is not swept.
// - Patch Log (`patch_log.js`): `frm.disable_save()`.
// - Print Format (`print_format_list.js`): "+ Add" -> dialog "New Print Format" -> `frappe.db.insert`.
// - Workflow, Workflow State, Workflow Action, Workflow Action Master: only the list. The transition buttons are swept
//   by desk-workflow.spec.ts (the fixture has no Workflow).
//
// The live oracle is read only (M5-D5): the read tests run on all targets and only write user settings, like every
// list; the writing tests call `requireRestoredRun()`. Screens are switched with `frappe.set_route` without reloading
// the page, so that this spec stays cheap.
import { readFileSync } from "node:fs";
import { expect, test, type Page, type Request, type Response } from "@playwright/test";
import {
  ADMIN,
  USER_LIMITED,
  allowSocketIo404,
  apiAs,
  login,
  logout,
  oeWithoutSocketIo,
  pickLink,
  requireRestoredRun,
  watchErrors,
  type Allow,
  type User,
  type WatchedErrors,
} from "./helpers";

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const cur_frm: any;
declare const frappe: any;

/**
 * Buttons on M6 screens that lead to a D-4 path or are not ported yet (not clicked). `stub` = the `docs/stubs.md` row
 * that answers it in Karat; `anchor` = milestone and SPEC/decision line; `text` = text that the row must contain.
 */
export const D4_PATHS = [
  {
    screen: "print page",
    button: "Download PDF icon",
    method: "frappe.utils.print_format.download_pdf",
    stub: "S-DESK-11",
    anchor: "M7 PDF from a print format (SPEC.md:79)",
    text: "frappe.utils.print_format",
  },
  {
    screen: "print page",
    button: "Customize menu",
    method: "frappe.printing.doctype.print_format.print_format.create_custom_format -> print-format-builder-beta",
    stub: "S-DESK-11",
    anchor: "M7 PDF and Print Format Builder (SPEC.md:79)",
    text: "Print Format Builder",
  },
  {
    screen: "print page",
    button: "Email icon (composer, Send button)",
    method: "frappe.core.doctype.communication.email.make",
    stub: "S-HTTP-02",
    anchor: "M7 email composer (SPEC.md:577, E-29 details, email composer group)",
    text: "E-29",
  },
  {
    screen: "list, Actions > Print, Print Documents dialog",
    button: "Print",
    method: "frappe.utils.print_format.download_multi_pdf",
    stub: "S-DESK-11",
    anchor: "M7 PDF from a print format (SPEC.md:79)",
    text: "frappe.utils.print_format",
  },
  {
    screen: "Report form of `Database Storage Usage By Tables`",
    button: "Show Report",
    method: "frappe.desk.query_report.run (standard Script Report that is not ported yet)",
    stub: "S-DESK-12",
    anchor: "M7 other frappe Script Reports (SPEC.md:577, E-29)",
    text: "Script Report",
  },
  {
    screen: "query report",
    button: "Print menu",
    method: "frappe.desk.query_report.get_print_format_data",
    stub: "S-DESK-12",
    anchor: "M7 report print (SPEC.md:577, E-29)",
    text: "get_print_format_data",
  },
] as const;

/** M6 DocType lists that Administrator opens (the first through the URL, the others with `frappe.set_route`). */
const ADMIN_LISTS = [
  "DocType",
  "Module Def",
  "Report",
  "Print Format",
  "Print Style",
  "Letter Head",
  "Workflow",
  "Workflow State",
  "Workflow Action",
  "Workflow Action Master",
  "Email Account",
  "Email Queue",
  "Patch Log",
] as const;
/** What `user_limited` may read: roles Desk User (Report, Letter Head, Workflow Action) and All (Module Def). */
const LIMITED_LISTS = ["Module Def", "Report", "Letter Head", "Workflow Action"] as const;

const SIMPLE = "kt-simple-seed-1";
const stamp = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;

const isMethod = (r: Response, method: string) => new URL(r.url()).pathname === `/api/method/${method}`;
const isDocMethod = (r: Response, method: string) =>
  r.url().includes("run_doc_method") && (r.request().postData() ?? r.url()).includes(method);

test.afterEach(async ({ page }) => {
  await logout(page);
});

/** Unanswered `/api/` requests of the page, for [`settled`]. */
const pending = new WeakMap<Page, Set<Request>>();

/** `watchErrors` plus a record of the unanswered requests. Leniency only for an OE without socket.io. */
function watch(page: Page, allow: Allow[] = []): WatchedErrors {
  const oeSocket: Allow[] = oeWithoutSocketIo() ? [/Error connecting to socket\.io/] : [];
  const open = new Set<Request>();
  pending.set(page, open);
  page.on("request", (r) => {
    if (new URL(r.url()).pathname.startsWith("/api/")) open.add(r);
  });
  page.on("requestfinished", (r) => open.delete(r));
  page.on("requestfailed", (r) => open.delete(r));
  return watchErrors(page, { allow: [...allowSocketIo404(), ...oeSocket, ...allow] });
}

/**
 * Waits until all `/api/` requests of the page are answered. `waitForLoadState("networkidle")` is of no use after
 * `frappe.set_route`: that state was already reached when the page loaded, so it returns at once.
 */
async function settled(page: Page) {
  const open = pending.get(page) ?? new Set<Request>();
  await expect
    .poll(
      async () => {
        if (open.size === 0) await page.waitForTimeout(100);
        return [...open].map((r) => r.url());
      },
      { timeout: 15_000, message: "unanswered /api/ requests" },
    )
    .toEqual([]);
}

/** Login, then loads Desk on the list view of `doctype` by URL; after it [`openList`] and [`openForm`] do not reload. */
async function start(page: Page, user: User, doctype: string) {
  await login(page, user);
  await page.goto(`/desk/${doctype.toLowerCase().replace(/ /g, "-")}/view/list`);
  await listShown(page, doctype);
}

/** Rows (`.list-row-container`) or empty state (`.no-result`) of a `doctype` list (`views/container.js: add_page`). */
async function listShown(page: Page, doctype: string) {
  const list = page.locator(`.page-container[data-page-route^="List/${doctype}/"]:visible`);
  await expect(list.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({
    timeout: 15_000,
  });
  await settled(page);
}

/** List view of `doctype` without reloading Desk. The view "List" is explicit, so the user's `last_view` is ignored. */
async function openList(page: Page, doctype: string) {
  await page.evaluate((dt) => {
    frappe.set_route("List", dt, "List");
  }, doctype);
  await listShown(page, doctype);
}

/** `cur_frm` holds the document `doctype`/`name` and all its requests are answered. */
async function formShown(page: Page, doctype: string, name: string) {
  await expect
    .poll(() => page.evaluate(() => [cur_frm?.doctype, cur_frm?.doc?.name]), { timeout: 15_000 })
    .toEqual([doctype, name]);
  await settled(page);
}

async function openForm(page: Page, doctype: string, name: string) {
  await page.evaluate(
    ([dt, dn]) => {
      frappe.set_route("Form", dt, dn);
    },
    [doctype, name] as const,
  );
  await formShown(page, doctype, name);
}

/** Custom button in the page head (`page.js: add_inner_button` without a group, `data-label` = encoded label). */
const customButton = (page: Page, label: string) =>
  page.locator(`.page-head:visible .custom-actions button[data-label="${encodeURIComponent(label)}"]:visible`);

const customButtons = (page: Page): Promise<string[]> =>
  page
    .locator(".page-head:visible .custom-actions button[data-label]:visible")
    .evaluateAll((els) => els.map((e) => decodeURIComponent((e as HTMLElement).dataset.label ?? "")));

/** Opens a menu in `.page-head` (`.menu-btn-group`, `.actions-btn-group`); returns its labels (`components/menu.js`). */
async function openMenu(page: Page, group: "menu" | "actions"): Promise<string[]> {
  await page.locator(`.page-head:visible .${group}-btn-group`).getByRole("button").click();
  await expect(page.getByRole("menuitem").first()).toBeVisible();
  const labels = await page.locator(".es-menu:visible .es-menu__label").allInnerTexts();
  return labels.map((t) => t.trim());
}

async function closeMenu(page: Page) {
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menuitem")).toHaveCount(0);
}

/** The visible modal dialog with the title `title`. */
const modal = (page: Page, title: string) =>
  page.locator(".modal.show").filter({ has: page.locator(".modal-title", { hasText: title }) });

/** Closes a modal dialog without submitting (cross button of the modal header). */
async function closeModal(page: Page, title: string) {
  const m = modal(page, title);
  await expect(m).toBeVisible();
  await m.locator(".modal-header .btn-modal-close").click();
  await expect(m).toBeHidden();
}

/** Response of the print preview; `style` = name of the Print Style that was sent. */
const previewed = (page: Page, style = "") =>
  page.waitForResponse(
    (r) =>
      isMethod(r, "frappe.www.printview.get_html_and_style") &&
      (style === "" || new URLSearchParams(r.request().postData() ?? "").get("style") === style),
  );

/** The print page of KT Simple with the preview of the standard format; returns its menu labels. */
async function openPrintPage(page: Page): Promise<string[]> {
  const html = previewed(page);
  await page.evaluate((name) => {
    frappe.set_route("print", "KT Simple", name);
  }, SIMPLE);
  const res = await html;
  expect(res.status(), (await res.text()).slice(0, 500)).toBe(200);
  const heading = page.frameLocator(".preview-beta-wrapper iframe").locator(".print-format .print-heading");
  await expect(heading).toContainText(SIMPLE);
  // The Download PDF and Email icons: only checked for presence (`D4_PATHS`).
  const icons = page.locator(".page-head:visible .page-icon-group");
  await expect(icons.locator(".btn-download-pdf")).toBeVisible();
  await expect(icons.locator("button")).toHaveCount(3);
  await settled(page);
  const menu = await openMenu(page, "menu");
  await closeMenu(page);
  return menu;
}

test("M6 sweep Administrator: M6 DocType lists and forms, safe buttons (read)", { tag: "@M6" }, async ({ page }) => {
  test.setTimeout(180_000);
  // The Preview Letter Head `iframe` with `sandbox=""` (`letter_head.js`) refuses the recording script of the
  // Playwright trace.
  const errors = watch(page, [/^console: Blocked script execution in 'about:srcdoc'/]);
  await start(page, ADMIN, ADMIN_LISTS[0]);

  await test.step("DocType list: Create New DocType dialog (closed)", async () => {
    await page.locator(".page-head:visible .primary-action:visible").click();
    await closeModal(page, "Create New DocType");
  });

  await test.step("M6 DocType lists, the suspend button of Email Queue is there", async () => {
    for (const dt of ADMIN_LISTS.slice(1)) {
      await openList(page, dt);
      if (dt !== "Email Queue") continue;
      // The email spec may already have changed `suspend_email_queue`; the label is one of the two, and it is clicked
      // in the writing test.
      await expect.poll(async () => (await customButtons(page)).join()).toMatch(/^(Suspend|Resume) Sending$/);
    }
  });

  await test.step("Patch Log form from the last list: save is disabled", async () => {
    const name = await page.locator(".list-row-checkbox[data-name]:visible").first().getAttribute("data-name");
    await openForm(page, "Patch Log", name ?? "");
    expect(await page.evaluate(() => cur_frm.save_disabled)).toBe(true);
    await expect(page.locator(".page-head:visible .primary-action:visible")).toHaveCount(0);
  });

  await test.step("DocType form of KT Simple: check_pending_migration", async () => {
    const checked = page.waitForResponse((r) => isDocMethod(r, "check_pending_migration"));
    await openForm(page, "DocType", "KT Simple");
    expect((await checked).status()).toBe(200);
    await expect(customButton(page, "Go to KT Simple List")).toBeVisible();
  });

  await test.step("Module Def form: get_installed_apps", async () => {
    const apps = page.waitForResponse((r) =>
      isMethod(r, "frappe.core.doctype.module_def.module_def.get_installed_apps"),
    );
    await openForm(page, "Module Def", "Karat Fixtures V4");
    const res = await apps;
    expect(res.status()).toBe(200);
    expect(JSON.parse(((await res.json()) as { message: string }).message)).toContain("frappe");
  });

  await test.step("Report form of ToDo: Set Print Defaults (closed), Show Report -> query report", async () => {
    await openForm(page, "Report", "ToDo");
    await expect.poll(() => customButtons(page)).toEqual(["Show Report", "Set Print Defaults", "Disable Report"]);
    await customButton(page, "Set Print Defaults").click();
    await closeModal(page, "Set Print Defaults");
    const run = page.waitForResponse((r) => isMethod(r, "frappe.desk.query_report.run"));
    await customButton(page, "Show Report").click();
    const res = await run;
    expect(res.status(), (await res.text()).slice(0, 500)).toBe(200);
    await expect(page).toHaveURL(/\/query-report\/ToDo/);
    await settled(page);
    // The Print menu of a report: only checked for presence (`D4_PATHS`).
    expect(await openMenu(page, "menu")).toEqual(expect.arrayContaining(["Print", "Export"]));
    await closeMenu(page);
  });

  await test.step("form of a Report that is not ported yet: the Show Report button is there", async () => {
    await openForm(page, "Report", "Database Storage Usage By Tables");
    await expect(customButton(page, "Show Report")).toBeVisible();
  });

  await test.step("Report form of kt4-report-admin: Show Report -> report view", async () => {
    await openForm(page, "Report", "kt4-report-admin");
    await expect.poll(() => customButtons(page)).toEqual(["Show Report"]);
    await customButton(page, "Show Report").click();
    const view = page.locator('.page-container[data-page-route^="List/KT Simple/Report"]:visible');
    await expect(view.locator(".dt-header")).toBeVisible({ timeout: 15_000 });
    await settled(page);
    // The report view stores `last_view` "Report" in the user settings of Administrator; the list view sets it back to
    // "List", so that other specs that open `/desk/kt-simple` are not redirected.
    await openList(page, "KT Simple");
  });

  await test.step("Print Style form of Modern: Print Settings button", async () => {
    await openForm(page, "Print Style", "Modern");
    await customButton(page, "Print Settings").click();
    await formShown(page, "Print Settings", "Print Settings");
  });

  await test.step("Letter Head form: Preview button", async () => {
    await openForm(page, "Letter Head", "kt4-letter-head");
    const rendered = page.waitForResponse((r) =>
      isMethod(r, "frappe.utils.print_format.render_letterhead_for_print"),
    );
    await customButton(page, "Preview").click();
    expect((await rendered).status()).toBe(200);
    const dialog = page.locator(".modal.show", { has: page.locator("iframe.letter-head-preview") });
    await expect(dialog).toBeVisible();
    await dialog.locator(".btn-modal-close").click();
    await expect(dialog).toBeHidden();
  });

  await test.step("print page of KT Simple: print style, Set as Default Format for Standard", async () => {
    expect(await openPrintPage(page)).toEqual([
      "Full Page",
      "Refresh",
      "Set as Default Format",
      "Print Settings",
      "Customize",
    ]);
    const styled = previewed(page, "Classic");
    const classic = page.locator('.print-style-option[data-style="Classic"]');
    await classic.click();
    expect((await styled).status()).toBe(200);
    await expect(classic).toHaveAttribute("aria-pressed", "true");
    // The Standard format: `make_default_format` only shows a toast, no request.
    await openMenu(page, "menu");
    await page.getByRole("menuitem", { name: "Set as Default Format", exact: true }).click();
    await expect(
      page.getByRole("status").filter({ hasText: "Standard is used when no default is set" }),
    ).toBeVisible();
  });

  // Last: a new form leaves a local document that is not saved.
  await test.step("new Email Account form: get_max_file_size", async () => {
    const max = page.waitForResponse((r) => isMethod(r, "frappe.core.api.file.get_max_file_size"));
    await page.evaluate(() => {
      frappe.new_doc("Email Account");
    });
    expect((await max).status()).toBe(200);
    await expect
      .poll(() => page.evaluate(() => [cur_frm?.doctype, cur_frm?.doc?.attachment_limit > 0]))
      .toEqual(["Email Account", true]);
  });

  await settled(page);
  expect(errors).toEqual([]);
});

test("M6 sweep user_limited: print from the list, print page, Report, readable lists", { tag: "@M6" }, async ({
  page,
}) => {
  test.setTimeout(120_000);
  const errors = watch(page);
  await start(page, USER_LIMITED, "KT Simple");

  await test.step("KT Simple list: Actions > Print, dialog closed", async () => {
    await page.locator(".list-row-checkbox[data-name]:visible").first().check();
    expect(await openMenu(page, "actions")).toContain("Print");
    await page.getByRole("menuitem", { name: "Print", exact: true }).click();
    // The Print button of the dialog: only checked for presence (`D4_PATHS`).
    await expect(modal(page, "Print Documents").getByRole("button", { name: "Print", exact: true })).toBeVisible();
    await closeModal(page, "Print Documents");
  });

  await test.step("print page of KT Simple: menu without rights on Print Format", async () => {
    expect(await openPrintPage(page)).toEqual(["Full Page", "Refresh", "Print Settings"]);
  });

  await test.step("readable lists", async () => {
    for (const dt of LIMITED_LISTS) await openList(page, dt);
  });

  await test.step("form of an own Report: only Show Report", async () => {
    await openForm(page, "Report", "kt4-report-limited");
    await expect.poll(() => customButtons(page)).toEqual(["Show Report"]);
  });

  await settled(page);
  expect(errors).toEqual([]);
});

test("M6 sweep Administrator: Disable Report, Suspend Sending, new Print Format (write)", { tag: "@M6" }, async ({
  page,
  context,
}) => {
  requireRestoredRun("toggle_disable, set_print_defaults, toggle_sending, new Print Format");
  test.setTimeout(120_000);
  const errors = watch(page);
  await start(page, ADMIN, "Report");

  await test.step("standard Report form: Disable, Enable, empty Set Print Defaults", async () => {
    await openForm(page, "Report", "Addresses And Contacts");
    for (const [label, next] of [
      ["Disable Report", "Enable Report"],
      ["Enable Report", "Disable Report"],
    ] as const) {
      const toggled = page.waitForResponse((r) => isDocMethod(r, "toggle_disable"));
      await customButton(page, label).click();
      expect((await toggled).status(), label).toBe(200);
      await expect(customButton(page, next)).toBeVisible();
      await settled(page);
    }
    await customButton(page, "Set Print Defaults").click();
    // The initial focus of the dialog opens the Print Format option list, which covers Save until the box is left.
    await settled(page);
    await modal(page, "Set Print Defaults").locator(".modal-title").click();
    const saved = page.waitForResponse((r) => isDocMethod(r, "set_print_defaults"));
    await modal(page, "Set Print Defaults").getByRole("button", { name: "Save", exact: true }).click();
    expect((await saved).status()).toBe(200);
    await expect(modal(page, "Set Print Defaults")).toHaveCount(0);
    await settled(page);
  });

  await test.step("Email Queue list: suspend and resume, back to the initial state", async () => {
    await openList(page, "Email Queue");
    await expect.poll(async () => (await customButtons(page)).length).toBe(1);
    const [before] = await customButtons(page);
    const other = before === "Suspend Sending" ? "Resume Sending" : "Suspend Sending";
    for (const [label, next] of [
      [before, other],
      [other, before],
    ]) {
      const toggled = page.waitForResponse((r) =>
        isMethod(r, "frappe.email.doctype.email_queue.email_queue.toggle_sending"),
      );
      await customButton(page, label).click();
      expect((await toggled).status(), label).toBe(200);
      await expect.poll(() => customButtons(page)).toEqual([next]);
    }
  });

  await test.step("Print Format list: New Print Format dialog, Start with HTML", async () => {
    const name = `E2E Sweep ${stamp}`;
    const api = await apiAs(context);
    try {
      await openList(page, "Print Format");
      await page.locator(".page-head:visible .primary-action:visible").click();
      const dialog = modal(page, "New Print Format");
      const link = dialog.locator('.frappe-control[data-fieldname="doc_type"]');
      await pickLink(link, "KT Simple");
      await expect(link.locator("input")).toHaveValue("KT Simple");
      await settled(page);
      // `ui/field_group.js` refreshes the fields 100 ms after a change, also when the focus leaves the DocType box.
      // That refresh empties a Name that was typed but whose box was not left yet. After Tab the value is either stored
      // or empty, so it is filled in again if it is empty.
      const title = dialog.locator('.frappe-control[data-fieldname="print_format_name"] input');
      await expect(async () => {
        await title.fill(name);
        await title.press("Tab");
        await expect(title).toHaveValue(name, { timeout: 500 });
      }).toPass({ timeout: 15_000 });
      await dialog.locator('.frappe-control[data-fieldname="start_with"] select').selectOption("HTML");
      await settled(page);
      const inserted = page.waitForResponse((r) => isMethod(r, "frappe.client.insert"));
      await dialog.getByRole("button", { name: "Create", exact: true }).click();
      const res = await inserted;
      expect(res.status(), (await res.text()).slice(0, 500)).toBe(200);
      await formShown(page, "Print Format", name);
      // "Set as Default" writes a Property Setter of KT Simple that other specs read, so it is only checked for
      // presence. The button "Edit Format" (Print Format Builder, S-DESK-11) does not exist on an HTML format.
      await expect.poll(() => customButtons(page)).toEqual(["Set as Default"]);
      // The form is left before its document is deleted through the API.
      await openList(page, "Print Format");
    } finally {
      await api.deleteDoc("Print Format", name);
    }
  });

  await settled(page);
  expect(errors).toEqual([]);
});

test("M6 sweep: buttons of D-4 paths are registered in docs/stubs.md", { tag: "@M6" }, () => {
  const stubs = readFileSync(new URL("../../docs/stubs.md", import.meta.url), "utf8");
  for (const j of D4_PATHS) {
    const row = stubs.split("\n").find((l) => l.startsWith(`| ${j.stub} |`));
    expect(row, `${j.button}: row ${j.stub} in docs/stubs.md`).toBeDefined();
    const cells = (row ?? "").split(" | ");
    expect(cells.at(-2)?.trim(), `${j.stub}: class D-4`).toMatch(/^D-4/);
    expect(cells.at(-1), `${j.button}: anchor ${j.stub}`).toContain("M7");
    expect(j.anchor).toMatch(/^M7 /);
    expect(row, `${j.button}: ${j.stub} mentions ${j.text}`).toContain(j.text);
  }
});
