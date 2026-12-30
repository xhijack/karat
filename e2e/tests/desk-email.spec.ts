// FR-JOB-4, FR-AUTH-7 (M6 S12, docs/m6/email.md 7.8): two email flows through the browser.
// 1. Forgotten password: the form `/login#forgot` (`templates/includes/login/login.js`), the email is read on the SMTP
//    server of this spec, its link opens `/update-password` (`www/update-password.html`), a new password is set, then a
//    login with that password.
// 2. Email Queue: "Suspend Sending" and "Retry Sending" in the list (`email_queue_list.js`), "Send Now" in the form
//    (`email_queue.js`). The queue is suspended first so that the `flush` job does not get ahead of the buttons.
// The SMTP server is in the spec process (127.0.0.1, a free port), so the target must run on this host: Karat and OE.
// The live oracle is skipped: an Email Account there changes the behaviour of other specs.
import { createServer, type AddressInfo, type Server, type Socket } from "node:net";
import { expect, test, type BrowserContext } from "@playwright/test";
import {
  allowSocketIo404,
  apiAs,
  closeSession,
  isLiveOracle,
  login,
  loginApi,
  logout,
  oeWithoutSocketIo,
  watchErrors,
  type Api,
} from "./helpers";

type Mail = { rcpt: string[]; text: string };

const ACCOUNT = "KT S12 E2E";
const SENDER = "kt-s12-e2e@example.com";
// Unique per run: deleting a User does not exist in Karat yet (S-DOC-21), so the test user is only disabled.
const USER = `kt-s12-forgot-${Date.now().toString(36)}@example.com`;
const OLD_PWD = "Karat#Former-7Horse";
const NEW_PWD = "Karat#Fresh-9Deer";

const mails: Mail[] = [];
const queues: string[] = [];
let smtp: Server | undefined;
let admin: BrowserContext | undefined;
let api: Api;

/** Quoted-printable content to text; enough to find links and ASCII sentences. */
function decode(data: string): string {
  return data.replace(/=\r\n/g, "").replace(/=([0-9A-F]{2})/g, (_, hex) => String.fromCharCode(parseInt(hex, 16)));
}

/** One SMTP session without AUTH, STARTTLS, or SIZE; every completed email goes to `mails`. */
function serveSmtp(socket: Socket) {
  let buffer = "";
  let inData = false;
  let rcpt: string[] = [];
  const reply = (line: string) => socket.write(`${line}\r\n`);
  socket.setEncoding("utf8");
  socket.on("error", () => undefined);
  reply("220 karat-e2e ESMTP");
  socket.on("data", (chunk: string) => {
    buffer += chunk;
    for (;;) {
      const end = buffer.indexOf(inData ? "\r\n.\r\n" : "\r\n");
      if (end < 0) return;
      const part = buffer.slice(0, end);
      buffer = buffer.slice(end + (inData ? 5 : 2));
      if (inData) {
        inData = false;
        mails.push({ rcpt, text: decode(part) });
        rcpt = [];
        reply("250 2.0.0 OK");
        continue;
      }
      const verb = part.slice(0, 4).toUpperCase();
      if (verb === "RCPT") rcpt.push(/<([^>]*)>/.exec(part)?.[1] ?? "");
      if (verb === "RSET") rcpt = [];
      if (verb === "DATA") {
        inData = true;
        reply("354 ready");
      } else if (verb === "QUIT") {
        reply("221 2.0.0 bye");
        socket.end();
      } else {
        reply("250 OK");
      }
    }
  });
}

async function insert(doc: Record<string, unknown>): Promise<string> {
  const res = await api.call("frappe.client.insert", { doc });
  expect(res.status(), `insert ${String(doc.doctype)}: ${(await res.text()).slice(0, 300)}`).toBe(200);
  return (await res.json()).message.name as string;
}

const insertQueue = (status: string, recipient: string) =>
  insert({
    doctype: "Email Queue",
    sender: SENDER,
    email_account: ACCOUNT,
    status,
    message: [
      `From: <${SENDER}>`,
      "To: <!--recipient-->",
      `Subject: S12 ${recipient}`,
      "MIME-Version: 1.0",
      'Content-Type: text/plain; charset="utf-8"',
      "",
      `Content for ${recipient}`,
    ].join("\n"),
    recipients: [{ recipient, status: "Not Sent" }],
  });

const queueStatus = async (name: string): Promise<string> =>
  (await (await api.get(`/api/resource/Email Queue/${name}`)).json()).data.status;

const mailTo = (recipient: string) => mails.filter((m) => m.rcpt.includes(recipient));

const allowed = () => [...allowSocketIo404(), ...(oeWithoutSocketIo() ? [/Error connecting to socket\.io/] : [])];

test.beforeAll(async ({ browser, baseURL }) => {
  test.skip(isLiveOracle(), "an Email Account on the live oracle changes the behaviour of other specs");
  smtp = createServer(serveSmtp);
  await new Promise<void>((resolve) => smtp?.listen(0, "127.0.0.1", resolve));
  admin = await browser.newContext({ baseURL });
  await loginApi(admin);
  api = await apiAs(admin);
  await insert({
    doctype: "Email Account",
    email_account_name: ACCOUNT,
    email_id: SENDER,
    enable_outgoing: 1,
    default_outgoing: 1,
    no_smtp_authentication: 1,
    smtp_server: "127.0.0.1",
    smtp_port: String((smtp.address() as AddressInfo).port),
  });
  await insert({
    doctype: "User",
    email: USER,
    first_name: "S12 Forgot",
    send_welcome_email: 0,
    new_password: OLD_PWD,
    roles: [{ role: "KT User" }],
  });
});

test.afterAll(async () => {
  if (admin) {
    await api.call("frappe.email.doctype.email_queue.email_queue.toggle_sending", { enable: 1 });
    for (const name of queues) await api.deleteDoc("Email Queue", name);
    await api.call("frappe.client.set_value", { doctype: "User", name: USER, fieldname: "enabled", value: 0 });
    await api.deleteDoc("Email Account", ACCOUNT);
    await logout(await admin.newPage());
    await admin.close();
  }
  await new Promise((resolve) => (smtp ? smtp.close(resolve) : resolve(undefined)));
});

test.afterEach(async ({ page }) => {
  await closeSession(page);
});

test("forgot password: email, link, new password, login", { tag: "@M6" }, async ({ page }) => {
  const errors = watchErrors(page, { allow: [...allowed(), /update_password|status of 410/] });
  await page.goto("/login#forgot");
  await page.locator("#forgot_email").fill(USER);
  await page.locator(".btn-forgot").click();
  await expect(page.locator(".btn-forgot")).toHaveText("Sent");
  await expect(page.locator("section.for-forgot .login-success-banner")).toBeVisible();

  await expect.poll(() => mailTo(USER).length, { timeout: 20_000 }).toBe(1);
  const link = /https?:\/\/[^\s"<>)/]+(\/update-password\?key=[^\s"<>)&]+)/.exec(mailTo(USER)[0].text);
  const resetPath = link?.[1] ?? "";
  expect(resetPath, "reset link in the email").not.toBe("");

  const setPassword = async (value: string) => {
    await page.goto(resetPath);
    await expect(page.locator("#old_password")).toBeHidden();
    await page.locator("#new_password").pressSequentially(value);
    await page.locator("#confirm_password").pressSequentially(value);
    await page.locator("#update").click();
  };
  await setPassword(NEW_PWD);
  await expect(page.locator(".login-success-banner")).toContainText("Your new password has been set successfully.");
  // The page itself navigates away two seconds later: `update_password` logs its user in.
  await page.waitForURL((url) => url.pathname !== "/update-password", { timeout: 15_000 });
  await closeSession(page);

  await login(page, { usr: USER, pwd: NEW_PWD });
  await closeSession(page);

  // The link is valid only once.
  await setPassword(OLD_PWD);
  await expect(page.locator(".login-error-banner")).toBeVisible();
  await expect(page.locator(".login-success-banner")).toBeHidden();
  expect(mailTo(USER)).toHaveLength(1);
  expect(errors).toEqual([]);
});

test("Email Queue: suspend, Send Now, Retry Sending", { tag: "@M6" }, async ({ page }) => {
  const errors = watchErrors(page, { allow: allowed() });
  await login(page);
  await page.goto("/desk/email-queue");
  const head = page.locator(".page-head:visible");
  await head.getByRole("button", { name: "Suspend Sending" }).click();
  await expect(head.getByRole("button", { name: "Resume Sending" })).toBeVisible();

  const waiting = await insertQueue("Not Sent", "kt-s12-waiting@example.com");
  const failed = await insertQueue("Error", "kt-s12-failed@example.com");
  queues.push(waiting, failed);

  await page.goto(`/desk/email-queue/${waiting}`);
  await head.getByRole("button", { name: "Send Now" }).click();
  await expect.poll(() => queueStatus(waiting)).toBe("Sent");
  await expect(head.getByRole("button", { name: "Send Now" })).toHaveCount(0);
  await expect(page.locator(".title-area .page-indicator-pill:visible")).toHaveText("Sent");
  expect(mailTo("kt-s12-waiting@example.com").map((m) => m.text)).toEqual([
    expect.stringContaining("Content for kt-s12-waiting@example.com"),
  ]);

  await page.goto("/desk/email-queue");
  await page.locator(`.list-row-checkbox[data-name="${failed}"]:visible`).check();
  await head.getByRole("button", { name: "Actions" }).click();
  await page.getByRole("menuitem", { name: "Retry Sending" }).click();
  await expect(page.locator(".modal:visible .modal-body")).toContainText("Updating Email Queue Statuses.");
  await expect.poll(() => queueStatus(failed)).toBe("Not Sent");
  // The queue is still suspended: "Retry Sending" only resets the status.
  expect(mailTo("kt-s12-failed@example.com")).toHaveLength(0);
  expect(errors).toEqual([]);
});
