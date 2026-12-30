// Shared Playwright helpers (docs/m4/plan.md S4, acceptance.md 7.3). All specs run against both targets
// (TARGET=oracle|karat); literal expectations come from the oracle.
import { execFileSync } from "node:child_process";
import { appendFileSync, existsSync, readFileSync } from "node:fs";
import {
  expect,
  request as apiRequest,
  test,
  type APIRequestContext,
  type APIResponse,
  type Browser,
  type BrowserContext,
  type Locator,
  type Page,
} from "@playwright/test";
import {
  assertTargetKind,
  dbQueryArgs,
  dbQueryProblem,
  describeOePorts,
  effectivePort as targetEffectivePort,
  isLiveOracleUrl,
  isOePort,
  OE_SOCKETIO_PORTS,
  targetUrl,
} from "./target-kind.ts";

export type User = { usr: string; pwd: string };

const TEST_PASSWORD = process.env.E2E_USER_PASSWORD ?? "Karat#Test1";
export const ADMIN: User = { usr: "Administrator", pwd: process.env.ADMIN_PASSWORD ?? "admin" };
// Test users of the fixture (CLAUDE.md): role KT User; user_perm is restricted by a User Permission on KT Simple.
export const USER_LIMITED: User = { usr: "user_limited@example.com", pwd: TEST_PASSWORD };
export const USER_PERM: User = { usr: "user_perm@example.com", pwd: TEST_PASSWORD };
export const USER_WEBSITE: User = { usr: "user_website@example.com", pwd: TEST_PASSWORD };
export const USERS = { admin: ADMIN, limited: USER_LIMITED, perm: USER_PERM, website: USER_WEBSITE } as const;
export type UserKey = keyof typeof USERS;

export const TARGET = process.env.TARGET ?? "oracle";

/** Base URL of the target, the same as `use.baseURL` in playwright.config.ts. */
export function baseUrlFor(target: string = TARGET): string {
  return targetUrl(process.env, target);
}

function effectivePort(u: URL): string {
  return targetEffectivePort(u);
}

/**
 * URL of the second browser for two-process specs (M4-D2 item 2, gaps C6). Oracle: both browsers use one URL. Karat:
 * the second process `KARAT_URL_B` (scripts/e2e-karat.sh, port 8023); fails if it is empty or points to the same
 * process as `KARAT_URL` (same origin or same port: on this server all local host aliases lead to the same process).
 */
export function requireSecondProcess(): string {
  if (TARGET !== "karat") return baseUrlFor();
  const a = baseUrlFor("karat");
  const b = (process.env.KARAT_URL_B ?? "").trim();
  if (!b) {
    throw new Error("TARGET=karat needs KARAT_URL_B: a second Karat process (scripts/e2e-karat.sh, E2E_KARAT_PORT_B)");
  }
  const ua = new URL(a);
  const ub = new URL(b);
  if (ua.origin === ub.origin || effectivePort(ua) === effectivePort(ub)) {
    throw new Error(`KARAT_URL_B (${b}) points to the same process as KARAT_URL (${a})`);
  }
  return b;
}

/**
 * Live oracle = port 8020 (oracle/compose.yaml, CLAUDE.md "Port"), judged from the URL first (review G1 G1B-2,
 * K-M5-20): `TARGET=karat` or `E2E_TARGET_KIND=oe` with a URL on port 8020 is still the live oracle. OE
 * (`E2E_TARGET_KIND=oe`, scripts/oracle-sandbox.sh) requires an explicit `ORACLE_URL` with an OE HTTP port (M6-D6:
 * 207NN, CI 20080 and 20095); an invalid kind configuration throws (e2e/tests/target-kind.ts). Karat (a private,
 * restored DB) is not the live oracle.
 */
export function isLiveOracle(url: string = baseUrlFor()): boolean {
  assertTargetKind(process.env);
  return isLiveOracleUrl(url);
}

/**
 * Active oracle window token (docs/m5/plan.md M5-D18 h item 3, as in `scripts/harness.sh: inside_oracle_window` and
 * `karat_difftest::fsrestore::inside_oracle_window`): the env `KARAT_ORACLE_WINDOW` equals `token=` in
 * `<lock>.window` (`KARAT_ORACLE_LOCK`, default `/tmp/karat-oracle.lock`) and the holder process `pid=` is still alive.
 */
export function insideOracleWindow(env: Record<string, string | undefined> = process.env): boolean {
  const want = env.KARAT_ORACLE_WINDOW ?? "";
  if (!want) return false;
  const lock = env.KARAT_ORACLE_LOCK || "/tmp/karat-oracle.lock";
  let state: string;
  try {
    state = readFileSync(`${lock}.window`, "utf8");
  } catch {
    return false;
  }
  const get = (k: string) =>
    state
      .split("\n")
      .map((l) => (l.startsWith(`${k}=`) ? l.slice(k.length + 1) : undefined))
      .find((v) => v !== undefined);
  const token = get("token");
  const pid = get("pid") ?? "";
  return token === want && /^[0-9]+$/.test(pid) && existsSync(`/proc/${pid}`);
}

/**
 * Steps that write admin data or seeds (M5-D5 c and i): only in a run with restore. Karat and OE are always allowed.
 * The live oracle (`oracle.localhost:8020`) requires an active window token ([`insideOracleWindow`]), not just the env:
 * outside the window the test is skipped (`test.skip`), and `CI=1` without a window token throws, so that a CI run that
 * claims to have restore does not silently skip the step. Call it at the start of the test (or before the write step).
 */
export function requireRestoredRun(reason = "writes admin data (M5-D5 c)"): void {
  if (!isLiveOracle()) return;
  if (insideOracleWindow()) return;
  if (process.env.CI === "1") {
    throw new Error(
      `requireRestoredRun: CI=1 against the live oracle without an active oracle window token (KARAT_ORACLE_WINDOW); ${reason}`,
    );
  }
  test.skip(true, `live oracle outside a window with restore: ${reason}`);
}

/**
 * Second browser (new context, `baseURL` = `url`) already logged in as `user` through the form, for the two-process
 * specs of M5 (acceptance 1, 2, 4; docs/m5/plan.md stage S3). Default `url`: the second Karat process (`KARAT_URL_B`,
 * [`requireSecondProcess`]) or the same target URL for the oracle/OE. `close()` logs out ([`closeSession`]) and then
 * closes the context; call it in `finally`/`afterEach`.
 */
export async function secondBrowser(
  browser: Browser,
  user: User | UserKey = ADMIN,
  url: string = requireSecondProcess(),
): Promise<{ context: BrowserContext; page: Page; close: () => Promise<void> }> {
  const context = await browser.newContext({ baseURL: url });
  const page = await context.newPage();
  await login(page, user);
  return {
    context,
    page,
    close: async () => {
      await closeSession(page).catch((e: unknown) => console.error(`secondBrowser: ${String(e)}`));
      await context.close();
    },
  };
}

/**
 * Retries `fn` until it does not throw (its assertions pass) or `timeout` runs out (default 2000 ms, acceptance 2
 * `eventually(2000 ms)`, M5-D2), with a pause of `interval` (default 50 ms). The latency (ms from the call until `fn`
 * passes) is recorded in `test.info().annotations` with type `eventually` and `label` (read by the acceptance line of
 * `scripts/ci.sh`); stage-level numbers are informative, authoritative only in the gate window or CI (M5-D11 e).
 * Failure = the last error of `fn`.
 */
export async function eventually<T>(
  fn: () => Promise<T> | T,
  { timeout = 2000, interval = 50, label = "eventually" }: { timeout?: number; interval?: number; label?: string } = {},
): Promise<T> {
  const start = Date.now();
  let last: unknown;
  for (;;) {
    try {
      const v = await fn();
      const ms = Date.now() - start;
      test.info().annotations.push({ type: "eventually", description: `${label}\t${ms}` });
      return v;
    } catch (e) {
      last = e;
    }
    if (Date.now() - start >= timeout) break;
    await new Promise((r) => setTimeout(r, interval));
  }
  test.info().annotations.push({ type: "eventually", description: `${label}\tFAILED>${timeout}` });
  throw last instanceof Error ? last : new Error(`eventually ${label}: ${String(last)}`);
}

/**
 * Picks `value` in the dropdown of the Link control `control` (the element with `data-fieldname`).
 *
 * The focus on an empty Link control searches with an empty text at once (`form/controls/link.js`: focus handler,
 * `on_input`), and the callback of a search waits for the filter description before it sets the list. A text typed
 * meanwhile is searched in parallel, and if the empty search ends last, its list replaces the right one for good. So
 * the list of the empty search must be open before the text is typed. Upstream race, the same on both targets. A
 * control that already has a value (for example a default) does not search on focus.
 */
export async function pickLink(control: Locator, value: string): Promise<void> {
  const input = control.locator("input");
  // `div[role=option]` with `p[title=<label>]` inside (`form/controls/link.js`, Awesomplete `item`).
  const options = control.locator(".awesomplete [role=option]");
  const empty = (await input.inputValue()) === "";
  await input.click();
  if (empty) await expect(options.first()).toBeVisible();
  await input.fill(value);
  await options
    .filter({ has: control.page().locator(`p[title="${value}"]`) })
    .first()
    .click();
}

/**
 * Opens the list view of `doctype` (`/desk/<slug>`) and waits for the first load: rows (`.list-row-container`) or the
 * empty state (`.no-result`) are visible (the pattern of desk-slice/desk-perm-nav of M4).
 */
export async function waitListLoaded(page: Page, doctype: string, { open = true }: { open?: boolean } = {}) {
  const slug = doctype.toLowerCase().replace(/ /g, "-");
  if (open) await page.goto(`/desk/${slug}`);
  await expect(page).toHaveURL(new RegExp(`/desk/${slug}(\\?|/view/list|$)`));
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });
}

/**
 * Error patterns that [`watchErrors`] allows only for an OE without a socket.io process (`E2E_TARGET_KIND=oe`,
 * scripts/oracle-sandbox.sh `serve` without `socketio` or without `E2E_OE_SOCKETIO_PORT`, [`routeOeSocketIo`]):
 * `/socket.io/` requests are answered with 404. Other targets: empty.
 */
export function allowSocketIo404(env: Record<string, string | undefined> = process.env): Allow[] {
  if (!oeWithoutSocketIo(env)) return [];
  return [/socket\.io.*404|404.*socket\.io/i, /\/socket\.io\/.*(Failed to load resource|ERR_)/];
}

/**
 * OE without same-origin socket.io: `E2E_TARGET_KIND=oe` without `E2E_OE_SOCKETIO_PORT` ([`routeOeSocketIo`]). Only in
 * this state may a spec allow socket.io connection errors in the console or skip realtime steps; an OE with the
 * socket.io proxy is checked as strictly as the live oracle.
 */
export function oeWithoutSocketIo(env: Record<string, string | undefined> = process.env): boolean {
  return env.E2E_TARGET_KIND === "oe" && oeSocketIoPort(env) === undefined;
}

/**
 * OE socket.io port for [`routeOeSocketIo`]: env `E2E_OE_SOCKETIO_PORT` ([`OE_SOCKETIO_PORTS`]: `209NN`, CI 20082 and
 * 20097, M6-D6; `scripts/oracle-sandbox.sh socketio` listens on it at 127.0.0.1). Only for `E2E_TARGET_KIND=oe`: with
 * another target this env throws, so the live oracle and Karat are never proxied. `undefined` if the env is empty.
 */
export function oeSocketIoPort(env: Record<string, string | undefined> = process.env): string | undefined {
  const port = (env.E2E_OE_SOCKETIO_PORT ?? "").trim();
  if (!port) return undefined;
  if (env.E2E_TARGET_KIND !== "oe") {
    throw new Error(`E2E_OE_SOCKETIO_PORT is only for E2E_TARGET_KIND=oe (got '${env.E2E_TARGET_KIND ?? ""}')`);
  }
  if (!/^[0-9]{5}$/.test(port) || !isOePort(OE_SOCKETIO_PORTS, Number(port))) {
    throw new Error(
      `E2E_OE_SOCKETIO_PORT is not an OE socket.io port ${describeOePorts(OE_SOCKETIO_PORTS)} (M6-D6): '${port}'`,
    );
  }
  return port;
}

const socketIoProxied = new WeakSet<BrowserContext>();
/**
 * Taps on the text frames of the OE websocket proxy per context: a routed websocket does not trigger
 * `page.on("websocket")`.
 */
type SocketIoTap = (dir: "in" | "out", payload: string) => void;
const socketIoTaps = new WeakMap<BrowserContext, Set<SocketIoTap>>();
function tapsOf(context: BrowserContext): Set<SocketIoTap> {
  let taps = socketIoTaps.get(context);
  if (!taps) {
    taps = new Set();
    socketIoTaps.set(context, taps);
  }
  return taps;
}

/**
 * Same-origin socket.io for OE (`E2E_TARGET_KIND=oe` with `E2E_OE_SOCKETIO_PORT`, [`oeSocketIoPort`]). The Desk client
 * connects to the page origin (`frappe/public/js/frappe/socketio_client.js: get_host`, `window.dev_server` off). On the
 * live oracle the frontend nginx forwards `location /socket.io` to the socketio process (frappe_docker image), while
 * the gunicorn of OE answers it with 404, so specs that depend on realtime (timeline, bell) cannot run on OE
 * (handoff-s19, handoff-s24). Since M6 S3b OE has its own nginx that forwards `/socket.io`; the forwarding here is kept
 * because it is proven. It plays the role of that nginx: the engine.io polling requests `/socket.io/` of the context
 * are forwarded to the socketio port of OE with the same host and the page cookies, plus the headers that the nginx
 * block sets (`proxy_set_header Origin $scheme://<site>`, `X-Frappe-Site-Name <site>`; site = the page hostname).
 * Without that Origin the polling handshake is rejected with "Invalid origin": the browser sends no Origin on a
 * same-origin GET, while `realtime/middlewares/authenticate.js` compares the hostnames of Host and Origin of the
 * handshake request. The websocket upgrade is forwarded too (a Node connection to the socketio port with the same
 * headers), so that, as on the live oracle, engine.io moves up to websocket and the long-poll stops
 * (`waitForLoadState("networkidle")` can still be reached). The client, the socket.io server, and the events that OE
 * publishes are unchanged. Other targets or OE without the env: no effect. Idempotent per context; called by [`login`].
 */
export async function routeOeSocketIo(
  context: BrowserContext,
  env: Record<string, string | undefined> = process.env,
): Promise<void> {
  const port = oeSocketIoPort(env);
  if (!port || socketIoProxied.has(context)) return;
  socketIoProxied.add(context);
  await context.route(/\/socket\.io\//, async (route) => {
    const url = new URL(route.request().url());
    url.port = port;
    try {
      const headers = {
        ...(await route.request().allHeaders()),
        origin: `${url.protocol}//${url.hostname}`,
        "x-frappe-site-name": url.hostname,
      };
      // A long-poll GET is held by the server until there is a packet or a ping (pingInterval of socket.io 25 seconds):
      // no time limit.
      const response = await route.fetch({ url: url.toString(), headers, timeout: 0 });
      await route.fulfill({ response });
    } catch {
      // The context is closed while the long-poll is still waiting, or the socketio of OE is down (the page then sees a
      // network error).
      await route.abort().catch(() => undefined);
    }
  });
  await context.routeWebSocket(/\/socket\.io\//, async (ws) => {
    // `connectToServer()` only goes to the original URL (the HTTP port of OE), so the websocket to the socketio port is
    // opened here with the same headers as nginx (context cookies for the page host, Origin, X-Frappe-Site-Name);
    // frames are passed on in both directions, page frames that come before the connection is open are buffered.
    const page = new URL(ws.url());
    const url = new URL(ws.url());
    url.port = port;
    const scheme = page.protocol === "wss:" ? "https:" : "http:";
    const cookie = (await context.cookies(`${scheme}//${page.host}`)).map((c) => `${c.name}=${c.value}`).join("; ");
    // Node (undici) accepts `WebSocketInit` `{headers}` as the second argument; the DOM types only know `protocols`.
    const init = { headers: { cookie, origin: `${scheme}//${page.hostname}`, "x-frappe-site-name": page.hostname } };
    const server = new WebSocket(url.toString(), init as unknown as string[]);
    server.binaryType = "arraybuffer";
    const pending: (string | Buffer)[] = [];
    let closed = false;
    const closePage = () => {
      if (closed) return;
      closed = true;
      ws.close({ code: 1000, reason: "OE: socketio closed the connection" });
    };
    const taps = tapsOf(context);
    ws.onMessage((m) => {
      if (typeof m === "string") for (const tap of taps) tap("out", m);
      if (server.readyState === WebSocket.OPEN) server.send(m);
      else pending.push(m);
    });
    ws.onClose(() => {
      closed = true;
      if (server.readyState === WebSocket.OPEN || server.readyState === WebSocket.CONNECTING) server.close();
    });
    server.onopen = () => {
      for (const m of pending.splice(0)) server.send(m);
    };
    server.onmessage = (e: MessageEvent) => {
      if (closed) return;
      if (typeof e.data === "string") for (const tap of taps) tap("in", e.data);
      ws.send(typeof e.data === "string" ? e.data : Buffer.from(e.data as ArrayBuffer));
    };
    server.onclose = closePage;
    server.onerror = closePage;
  });
}

/**
 * Read-only query on the Karat DB of this run (only `TARGET=karat`; the DB `E2E_KARAT_DB` that scripts/e2e-karat.sh
 * exports, MariaDB 127.0.0.1:3320). Cells are separated by TAB as with `mariadb -N -B`. Review G1 G1B-4 (K-M5-20): one
 * SELECT only (`;` in the middle, `INTO OUTFILE`, and names qualified with another DB are rejected, `dbQueryProblem`),
 * the client with `--no-defaults` (`~/.my.cnf` does not override `MYSQL_PWD`) and a `READ ONLY` session (the server
 * rejects DML and DDL, ERROR 1792).
 */
export function dbQuery(sql: string, env: Record<string, string | undefined> = process.env): string[][] {
  if (TARGET !== "karat") throw new Error("dbQuery is only for TARGET=karat (specs do not read the live oracle DB)");
  const db = env.E2E_KARAT_DB ?? "";
  if (!/^karat_[A-Za-z0-9_]+$/.test(db)) throw new Error(`dbQuery: invalid E2E_KARAT_DB: '${db}'`);
  const problem = dbQueryProblem(sql, db);
  if (problem) throw new Error(`dbQuery: ${problem}`);
  const out = execFileSync(
    "mariadb",
    dbQueryArgs(db, sql, env),
    {
      encoding: "utf8",
      env: { ...process.env, MYSQL_PWD: env.ORACLE_DB_ROOT_PASSWORD ?? "karat-oracle" },
      stdio: ["ignore", "pipe", "pipe"],
      timeout: 30_000,
    },
  );
  return out
    .split("\n")
    .filter((l) => l !== "")
    .map((l) => l.split("\t"));
}

/**
 * Section 2.2 item 1: the /login form, then wait for /desk. `user` may be an object `{usr, pwd}` or a key of `USERS`.
 * On OE with `E2E_OE_SOCKETIO_PORT` the page context first gets the socket.io proxy ([`routeOeSocketIo`]).
 */
export async function login(page: Page, user: User | UserKey = ADMIN) {
  const { usr, pwd } = typeof user === "string" ? USERS[user] : user;
  await routeOeSocketIo(page.context());
  await page.goto("/login");
  await page.fill("#login_email", usr);
  await page.fill("#login_password", pwd);
  // v16: the submit button of the login form is `button.es-button[type=submit]` (frappe/www/login.html),
  // there is no `.btn-login` any more.
  await page.click('section.for-login .form-login button[type="submit"]');
  await page.waitForURL(/\/desk/);
  await expect(page.locator("body")).toBeVisible();
}

/**
 * Logs out the session of the page context (`POST /api/method/logout`, `frappe/handler.py: logout` with
 * `methods=["POST"]` -> `LoginManager.logout`), so that a spec leaves no `tabSessions` row on the live oracle (K-G1-6,
 * review G1 B-9). A session that has opened Desk stores a `csrf_token`, so the header `X-Frappe-CSRF-Token` is required
 * (`frappe/auth.py: HTTPRequest.validate_csrf_token`). Without a session (cookie `sid` empty or `Guest`) nothing is
 * sent. Never throws: used in `afterEach`, also after a failed test. A status other than 200 is printed to stderr
 * (K-G2-2: a session that was not closed is visible in the run log, not silent) and returned; `null` if there is no
 * session or the context is already closed. Call it before `context.close()`.
 */
export async function logout(page: Page): Promise<number | null> {
  try {
    const context = page.context();
    const sid = (await context.cookies()).find((c) => c.name === "sid")?.value;
    if (!sid || sid === "Guest") return null;
    const csrf = await csrfToken(context).catch(() => undefined);
    const headers: Record<string, string> = { Accept: "application/json" };
    if (csrf) headers["X-Frappe-CSRF-Token"] = csrf;
    const res = await context.request.post("/api/method/logout", { headers });
    if (res.status() !== 200) {
      console.error(`logout: POST /api/method/logout answered ${res.status()}; a session may be left behind`);
    }
    return res.status();
  } catch {
    // the page/context is already closed: no session is left on the client side.
    return null;
  }
}

/**
 * The user of the context session according to the server (`frappe.auth.get_logged_user`, `@frappe.whitelist()` without
 * `allow_guest`): null if the session is no longer valid (401 `session_expired`, 403 Guest) or is Guest.
 */
export async function loggedUser(context: BrowserContext): Promise<string | null> {
  const res = await context.request.get("/api/method/frappe.auth.get_logged_user", {
    headers: { Accept: "application/json" },
  });
  if (res.status() !== 200) return null;
  const user: unknown = (await res.json()).message;
  return typeof user === "string" && user !== "Guest" ? user : null;
}

/**
 * Closes a form login session in `afterEach`, also after a failed test (K-G2-2, review G2 E-2). A session that is no
 * longer valid is skipped without waiting for the Desk CSRF token. A Website User has no `/desk` (403) for the CSRF
 * token, so it goes through `/logout` (`www/logout.html` -> `frappe.logout()` -> POST `logout` with the CSRF token of
 * the page); a Desk user goes through [`logout`]. Throws if the session is still valid afterwards.
 */
export async function closeSession(page: Page): Promise<void> {
  const context = page.context();
  if (!(await loggedUser(context))) return;
  await page.goto("/logout");
  await page.waitForURL(/\/login/, { timeout: 15_000 }).catch(() => undefined);
  if (await loggedUser(context)) await logout(page);
  const left = await loggedUser(context);
  if (left) throw new Error(`session of ${left} is still valid after logout`);
}

/** Login through the API (`POST /api/method/login`) for a cleanup context without a form. */
export async function loginApi(context: BrowserContext, user: User | UserKey = ADMIN) {
  const { usr, pwd } = typeof user === "string" ? USERS[user] : user;
  const res = await context.request.post("/api/method/login", { form: { usr, pwd } });
  expect(res.status(), `login API ${usr}`).toBe(200);
}

export type Allow = string | RegExp;
/** Unexpected errors; `allowed` (not enumerable, so `toEqual([])` still works) holds the allowed errors. */
export type WatchedErrors = string[] & { readonly allowed: string[] };

function matches(text: string, pattern: Allow): boolean {
  return typeof pattern === "string" ? text.includes(pattern) : pattern.test(text);
}

/**
 * Collects console errors, pageerrors, and 5xx responses; acceptance requires zero of all three. A console error that
 * matches `allow` (a substring or a RegExp without the `g` flag, matched against the text and its source URL) moves to
 * `.allowed`, so that a spec can require an exact count (pitfall 8: route without permission = one 403 console error).
 * Responses ≥ 500 are never allowed. Also records methods if `E2E_RECORD_METHODS` is set (recordMethods).
 */
export function watchErrors(page: Page, { allow = [] }: { allow?: Allow[] } = {}): WatchedErrors {
  const errors: string[] = [];
  const allowed: string[] = [];
  Object.defineProperty(errors, "allowed", { value: allowed, enumerable: false });
  const push = (text: string) => (allow.some((a) => matches(text, a)) ? allowed : errors).push(text);
  page.on("console", (m) => {
    if (m.type() !== "error") return;
    const url = m.location()?.url;
    push(url ? `console: ${m.text()} (${url})` : `console: ${m.text()}`);
  });
  page.on("pageerror", (e) => push(`pageerror: ${e.message}`));
  page.on("response", (r) => {
    if (r.status() >= 500) errors.push(`${r.status()} ${r.url()}`);
  });
  recordMethods(page);
  return errors as WatchedErrors;
}

function specFile(): string {
  try {
    return test.info().file.split(/[\\/]/).pop() ?? "";
  } catch {
    return "";
  }
}

function cookieValue(header: string | undefined, name: string): string | undefined {
  for (const part of (header ?? "").split(";")) {
    const [k, ...v] = part.trim().split("=");
    if (k === name) return decodeURIComponent(v.join("="));
  }
  return undefined;
}

const recorded = new WeakSet<Page>();

/**
 * Oracle method recording for the G12 audit (plan S4): if the env `E2E_RECORD_METHODS` holds a file path, every
 * response of `/api/method/<m>` is appended as one JSON line `{method, verb, status, user, spec}` (user from the cookie
 * `user_id`). `e2e/scripts/aggregate-methods.mjs` summarizes it into `tests/data/oracle-methods.json`.
 */
export function recordMethods(page: Page) {
  const out = process.env.E2E_RECORD_METHODS;
  if (!out || recorded.has(page)) return;
  recorded.add(page);
  const spec = specFile();
  page.on("response", async (r) => {
    const url = new URL(r.url());
    const m = /^\/api\/method\/([^/?#]+)/.exec(url.pathname);
    if (!m || m[1] === undefined) return;
    const req = r.request();
    const headers = await req.allHeaders().catch(() => ({}) as Record<string, string>);
    const user = cookieValue(headers["cookie"], "user_id") ?? "Guest";
    const line = { method: decodeURIComponent(m[1]), verb: req.method(), status: r.status(), user, spec };
    appendFileSync(out, `${JSON.stringify(line)}\n`);
  });
}

export type SocketFrame = {
  /** ms since collectSocketFrames was called */
  at: number;
  dir: "in" | "out";
  transport: "websocket" | "polling";
  ns: string;
  event: string;
  args: unknown[];
};

/** One engine.io `4` + socket.io `2` (EVENT) packet: `42/<ns>,<id>[...]`. Other packets (ping, CONNECT) are ignored. */
export function parseSocketEvent(packet: string): Omit<SocketFrame, "at" | "dir" | "transport"> | undefined {
  const m = /^42(?:(\/[^,]*),)?\d*(\[[\s\S]*\])$/.exec(packet);
  if (!m || m[2] === undefined) return undefined;
  try {
    const arr: unknown = JSON.parse(m[2]);
    if (!Array.isArray(arr) || typeof arr[0] !== "string") return undefined;
    return { ns: m[1] ?? "/", event: arr[0], args: arr.slice(1) };
  } catch {
    return undefined;
  }
}

/**
 * Records the socket.io EVENT frames of the page, both over websocket (`page.on("websocket")`) and over XHR polling
 * (GET responses and POST bodies of `/socket.io/`, packets separated by `\x1e`). Desk starts with polling and then
 * upgrades to websocket. On OE with the proxy ([`routeOeSocketIo`]) the websocket is routed, so `page.on("websocket")`
 * does not fire; its frames come from the proxy taps of the page context (all pages of that context; the specs use one
 * page per context).
 */
export function collectSocketFrames(page: Page) {
  const frames: SocketFrame[] = [];
  const t0 = Date.now();
  const take = (dir: SocketFrame["dir"], transport: SocketFrame["transport"], payload: string) => {
    for (const packet of payload.split("\x1e")) {
      const ev = parseSocketEvent(packet);
      if (ev) frames.push({ at: Date.now() - t0, dir, transport, ...ev });
    }
  };
  tapsOf(page.context()).add((dir, payload) => take(dir, "websocket", payload));
  page.on("websocket", (ws) => {
    if (!ws.url().includes("/socket.io/")) return;
    ws.on("framereceived", ({ payload }) => typeof payload === "string" && take("in", "websocket", payload));
    ws.on("framesent", ({ payload }) => typeof payload === "string" && take("out", "websocket", payload));
  });
  const polling = (url: string) => url.includes("/socket.io/") && url.includes("transport=polling");
  page.on("request", (req) => {
    if (req.method() === "POST" && polling(req.url())) take("out", "polling", req.postData() ?? "");
  });
  page.on("response", async (res) => {
    if (res.request().method() !== "GET" || !polling(res.url()) || res.status() !== 200) return;
    take("in", "polling", await res.text().catch(() => ""));
  });
  const select = (event?: string, dir: SocketFrame["dir"] = "in") =>
    frames.filter((f) => f.dir === dir && (event === undefined || f.event === event));
  return {
    frames,
    events: select,
    /** Waits for a frame `event` (direction `dir`, optional `where`) for at most `timeout` ms. */
    async waitFor(
      event: string,
      {
        dir = "in",
        where,
        timeout = 10_000,
      }: { dir?: SocketFrame["dir"]; where?: (f: SocketFrame) => boolean; timeout?: number } = {},
    ): Promise<SocketFrame> {
      const deadline = Date.now() + timeout;
      for (;;) {
        const hit = select(event, dir).find((f) => !where || where(f));
        if (hit) return hit;
        if (Date.now() > deadline) throw new Error(`socket frame ${dir} ${event} did not arrive within ${timeout} ms`);
        await page.waitForTimeout(100);
      }
    },
  };
}

/* eslint-disable @typescript-eslint/no-explicit-any */
declare const frappe: any;

async function csrfFrom(page: Page): Promise<string | undefined> {
  const token: unknown = await page.evaluate(() => (globalThis as any).frappe?.csrf_token).catch(() => undefined);
  return typeof token === "string" && token !== "" && token !== "None" ? token : undefined;
}

/** CSRF token of the context session: from `frappe.csrf_token` of an open Desk page, or of a temporary /desk page. */
export async function csrfToken(context: BrowserContext): Promise<string> {
  for (const p of context.pages()) {
    const t = await csrfFrom(p);
    if (t) return t;
  }
  const page = await context.newPage();
  try {
    await page.goto("/desk");
    await page.waitForFunction(() => Boolean(frappe?.csrf_token), null, { timeout: 30_000 });
    const t = await csrfFrom(page);
    if (!t) throw new Error("frappe.csrf_token is empty on /desk");
    return t;
  } finally {
    await page.close();
  }
}

export type Api = {
  csrf: string;
  /** `POST /api/method/<method>` with a form body (non-string values are sent as JSON, like `frappe.call`). */
  call(method: string, args?: Record<string, unknown>): Promise<APIResponse>;
  get(path: string): Promise<APIResponse>;
  /** `DELETE /api/resource/<doctype>/<name>`; 404 counts as already deleted. */
  deleteDoc(doctype: string, name: string): Promise<void>;
};

/**
 * API client with the context session (same cookies as the browser) for `afterAll` cleanup. CSRF from
 * `frappe.csrf_token` (frappe/sessions.py `get_csrf_token`, checked by `frappe.auth.validate_csrf_token` for methods
 * other than GET).
 */
export async function apiAs(context: BrowserContext): Promise<Api> {
  const csrf = await csrfToken(context);
  const headers = { "X-Frappe-CSRF-Token": csrf, Accept: "application/json" };
  const req = context.request;
  const form = (args: Record<string, unknown>) =>
    Object.fromEntries(Object.entries(args).map(([k, v]) => [k, typeof v === "string" ? v : JSON.stringify(v)]));
  return {
    csrf,
    call: (method, args = {}) => req.post(`/api/method/${method}`, { headers, form: form(args) }),
    get: (path) => req.get(path, { headers }),
    async deleteDoc(doctype, name) {
      const res = await req.delete(`/api/resource/${encodeURIComponent(doctype)}/${encodeURIComponent(name)}`, {
        headers,
      });
      if (res.status() !== 202 && res.status() !== 200 && res.status() !== 404) {
        throw new Error(`delete ${doctype}/${name}: ${res.status()} ${(await res.text()).slice(0, 300)}`);
      }
    },
  };
}

/**
 * API keys of the fixture (CLAUDE.md) for cleanup without a session: `Authorization: token <key>:<secret>`
 * (`frappe/auth.py: validate_auth` -> `validate_api_key_secret`) creates no `tabSessions` row and needs no CSRF
 * (review G1 B-9).
 */
export const API_KEYS: Readonly<Record<string, string>> = {
  [USER_LIMITED.usr]: "ktlimitedkey001:ktlimitedsec001",
  [USER_PERM.usr]: "ktpermkey000001:ktpermsec000001",
};

export type TokenApi = {
  call(method: string, args?: Record<string, unknown>): Promise<APIResponse>;
  /** `DELETE /api/resource/<doctype>/<name>`; 404 counts as already deleted. */
  deleteDoc(doctype: string, name: string): Promise<void>;
  /**
   * Deletes a submittable document: if `docstatus` is still 1, cancels it first (`frappe.client.cancel`), because
   * `model/delete_doc.py: check_permission_and_not_submitted` refuses to delete a submitted document. 404 = already
   * gone.
   */
  cancelAndDelete(doctype: string, name: string): Promise<void>;
  dispose(): Promise<void>;
};

/** API client with an API key for `user` (must be in [`API_KEYS`]), without a form login and without a session. */
export async function apiToken(user: User | UserKey = USER_LIMITED): Promise<TokenApi> {
  const { usr } = typeof user === "string" ? USERS[user] : user;
  const key = API_KEYS[usr];
  if (!key) throw new Error(`the fixture has no API key for ${usr}`);
  const req: APIRequestContext = await apiRequest.newContext({
    baseURL: baseUrlFor(),
    extraHTTPHeaders: { Authorization: `token ${key}`, Accept: "application/json" },
  });
  const form = (args: Record<string, unknown>) =>
    Object.fromEntries(Object.entries(args).map(([k, v]) => [k, typeof v === "string" ? v : JSON.stringify(v)]));
  const path = (doctype: string, name: string) =>
    `/api/resource/${encodeURIComponent(doctype)}/${encodeURIComponent(name)}`;
  const deleteDoc = async (doctype: string, name: string) => {
    const res = await req.delete(path(doctype, name));
    if (res.status() !== 202 && res.status() !== 200 && res.status() !== 404) {
      throw new Error(`delete ${doctype}/${name}: ${res.status()} ${(await res.text()).slice(0, 300)}`);
    }
  };
  return {
    call: (method, args = {}) => req.post(`/api/method/${method}`, { form: form(args) }),
    deleteDoc,
    async cancelAndDelete(doctype, name) {
      const got = await req.get(path(doctype, name));
      if (got.status() === 404) return;
      if (got.status() !== 200) {
        throw new Error(`read ${doctype}/${name}: ${got.status()} ${(await got.text()).slice(0, 300)}`);
      }
      const docstatus = ((await got.json()) as { data?: { docstatus?: number } }).data?.docstatus;
      if (docstatus === 1) {
        const res = await req.post("/api/method/frappe.client.cancel", { form: { doctype, name } });
        if (res.status() !== 200) {
          throw new Error(`cancel ${doctype}/${name}: ${res.status()} ${(await res.text()).slice(0, 300)}`);
        }
      }
      await deleteDoc(doctype, name);
    },
    dispose: () => req.dispose(),
  };
}
