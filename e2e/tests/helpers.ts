// Helper Playwright bersama (docs/m4/plan.md S4, acceptance.md 7.3). Semua spec dijalankan ke kedua target
// (TARGET=oracle|karat); ekspektasi literal diambil dari oracle.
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
  type Page,
} from "@playwright/test";
import {
  assertTargetKind,
  dbQueryArgs,
  dbQueryProblem,
  effectivePort as targetEffectivePort,
  isLiveOracleUrl,
  targetUrl,
} from "./target-kind.ts";

export type User = { usr: string; pwd: string };

const TEST_PASSWORD = process.env.E2E_USER_PASSWORD ?? "Karat#Test1";
export const ADMIN: User = { usr: "Administrator", pwd: process.env.ADMIN_PASSWORD ?? "admin" };
// User uji fixture (CLAUDE.md): role KT User; user_perm dibatasi User Permission KT Simple.
export const USER_LIMITED: User = { usr: "user_limited@example.com", pwd: TEST_PASSWORD };
export const USER_PERM: User = { usr: "user_perm@example.com", pwd: TEST_PASSWORD };
export const USER_WEBSITE: User = { usr: "user_website@example.com", pwd: TEST_PASSWORD };
export const USERS = { admin: ADMIN, limited: USER_LIMITED, perm: USER_PERM, website: USER_WEBSITE } as const;
export type UserKey = keyof typeof USERS;

export const TARGET = process.env.TARGET ?? "oracle";

/** URL dasar target, sama dengan `use.baseURL` di playwright.config.ts. */
export function baseUrlFor(target: string = TARGET): string {
  return targetUrl(process.env, target);
}

function effectivePort(u: URL): string {
  return targetEffectivePort(u);
}

/**
 * URL browser kedua untuk spec dua proses (M4-D2 butir 2, gaps C6). Oracle: kedua browser satu URL. Karat: proses
 * kedua `KARAT_URL_B` (scripts/e2e-karat.sh, port 8023); gagal bila kosong atau menunjuk proses yang sama dengan
 * `KARAT_URL` (origin sama atau port sama: di server ini semua alias host lokal menuju proses yang sama).
 */
export function requireSecondProcess(): string {
  if (TARGET !== "karat") return baseUrlFor();
  const a = baseUrlFor("karat");
  const b = (process.env.KARAT_URL_B ?? "").trim();
  if (!b) {
    throw new Error("TARGET=karat butuh KARAT_URL_B: proses Karat kedua (scripts/e2e-karat.sh, E2E_KARAT_PORT_B)");
  }
  const ua = new URL(a);
  const ub = new URL(b);
  if (ua.origin === ub.origin || effectivePort(ua) === effectivePort(ub)) {
    throw new Error(`KARAT_URL_B (${b}) menunjuk proses yang sama dengan KARAT_URL (${a})`);
  }
  return b;
}

/**
 * Oracle hidup = port 8020 (oracle/compose.yaml, CLAUDE.md "Port"), dinilai dari URL lebih dulu (review G1 G1B-2,
 * K-M5-20): `TARGET=karat` atau `E2E_TARGET_KIND=oe` dengan URL berport 8020 tetap oracle hidup. OE
 * (`E2E_TARGET_KIND=oe`, scripts/oracle-sandbox.sh) wajib `ORACLE_URL` eksplisit berport 197NN-199NN; konfigurasi
 * kind yang tidak sah melempar galat (e2e/tests/target-kind.ts). Karat (DB pribadi yang dipulihkan) bukan oracle hidup.
 */
export function isLiveOracle(url: string = baseUrlFor()): boolean {
  assertTargetKind(process.env);
  return isLiveOracleUrl(url);
}

/**
 * Token jendela oracle aktif (docs/m5/plan.md M5-D18 h butir 3, pola `scripts/harness.sh: inside_oracle_window` dan
 * `karat_difftest::fsrestore::inside_oracle_window`): env `KARAT_ORACLE_WINDOW` sama dengan `token=` di
 * `<kunci>.window` (`KARAT_ORACLE_LOCK`, bawaan `/tmp/karat-oracle.lock`) dan proses penahan `pid=` masih hidup.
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
 * Langkah yang menulis data admin atau seed (M5-D5 c dan i): hanya di run berpemulihan. Karat dan OE selalu boleh.
 * Oracle hidup (`oracle.localhost:8020`) wajib token jendela yang aktif ([`insideOracleWindow`]), bukan hanya env:
 * di luar jendela tes dilewati (`test.skip`), dan `CI=1` tanpa token jendela melempar galat supaya run CI yang mengaku
 * berpemulihan tidak diam-diam melewati langkahnya. Panggil di awal tes (atau sebelum langkah penulis).
 */
export function requireRestoredRun(reason = "menulis data admin (M5-D5 c)"): void {
  if (!isLiveOracle()) return;
  if (insideOracleWindow()) return;
  if (process.env.CI === "1") {
    throw new Error(
      `requireRestoredRun: CI=1 terhadap oracle hidup tanpa token jendela oracle yang aktif (KARAT_ORACLE_WINDOW); ${reason}`,
    );
  }
  test.skip(true, `oracle hidup di luar jendela berpemulihan: ${reason}`);
}

/**
 * Browser kedua (konteks baru, `baseURL` = `url`) yang sudah login sebagai `user` lewat form, untuk spec dua proses M5
 * (acceptance 1, 2, 4; docs/m5/plan.md tahap S3). Bawaan `url`: proses Karat kedua (`KARAT_URL_B`,
 * [`requireSecondProcess`]) atau URL target yang sama untuk oracle/OE. `close()` logout ([`closeSession`]) lalu menutup
 * konteks; panggil di `finally`/`afterEach`.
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
 * Ulangi `fn` sampai tidak melempar (asersi di dalamnya lulus) atau `timeout` habis (bawaan 2000 ms, acceptance 2
 * `eventually(2000 ms)`, M5-D2), jeda `interval` (bawaan 50 ms). Latensi (ms sejak panggilan sampai `fn` lulus)
 * dicatat ke `test.info().annotations` jenis `eventually` dengan `label` (dibaca baris acceptance `scripts/ci.sh`);
 * angka tingkat tahap informatif, otoritatif hanya di jendela gerbang atau CI (M5-D11 e). Gagal = galat terakhir `fn`.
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
  test.info().annotations.push({ type: "eventually", description: `${label}\tGAGAL>${timeout}` });
  throw last instanceof Error ? last : new Error(`eventually ${label}: ${String(last)}`);
}

/**
 * Buka list view `doctype` (`/desk/<slug>`) dan tunggu muatan pertama selesai: baris (`.list-row-container`) atau
 * keadaan kosong (`.no-result`) tampil (pola desk-slice/desk-perm-nav M4).
 */
export async function waitListLoaded(page: Page, doctype: string, { open = true }: { open?: boolean } = {}) {
  const slug = doctype.toLowerCase().replace(/ /g, "-");
  if (open) await page.goto(`/desk/${slug}`);
  await expect(page).toHaveURL(new RegExp(`/desk/${slug}(\\?|/view/list|$)`));
  await expect(page.locator(".list-row-container:visible, .no-result:visible").first()).toBeVisible({ timeout: 15_000 });
}

/**
 * Pola error yang diizinkan [`watchErrors`] hanya untuk OE tanpa proses socket.io (`E2E_TARGET_KIND=oe`,
 * scripts/oracle-sandbox.sh `serve` tanpa `socketio` atau tanpa `E2E_OE_SOCKETIO_PORT`, [`routeOeSocketIo`]):
 * permintaan `/socket.io/` dijawab 404. Target lain: kosong.
 */
export function allowSocketIo404(env: Record<string, string | undefined> = process.env): Allow[] {
  if (!oeWithoutSocketIo(env)) return [];
  return [/socket\.io.*404|404.*socket\.io/i, /\/socket\.io\/.*(Failed to load resource|ERR_)/];
}

/**
 * OE tanpa socket.io satu origin: `E2E_TARGET_KIND=oe` tanpa `E2E_OE_SOCKETIO_PORT` ([`routeOeSocketIo`]). Hanya di
 * keadaan ini spec boleh mengizinkan galat koneksi socket.io di console atau melewati langkah realtime; OE dengan
 * proksi socket.io diperiksa seketat oracle hidup.
 */
export function oeWithoutSocketIo(env: Record<string, string | undefined> = process.env): boolean {
  return env.E2E_TARGET_KIND === "oe" && oeSocketIoPort(env) === undefined;
}

/**
 * Port socket.io OE untuk [`routeOeSocketIo`]: env `E2E_OE_SOCKETIO_PORT` (port `199NN` tabel M5-D6, yang didengar
 * `scripts/oracle-sandbox.sh socketio` di 127.0.0.1). Hanya untuk `E2E_TARGET_KIND=oe`: env ini di target lain melempar
 * galat, jadi oracle hidup dan Karat tidak pernah diproksi. `undefined` bila env kosong.
 */
export function oeSocketIoPort(env: Record<string, string | undefined> = process.env): string | undefined {
  const port = (env.E2E_OE_SOCKETIO_PORT ?? "").trim();
  if (!port) return undefined;
  if (env.E2E_TARGET_KIND !== "oe") {
    throw new Error(`E2E_OE_SOCKETIO_PORT hanya untuk E2E_TARGET_KIND=oe (dapat '${env.E2E_TARGET_KIND ?? ""}')`);
  }
  if (!/^199[0-9]{2}$/.test(port)) {
    throw new Error(`E2E_OE_SOCKETIO_PORT di luar port socket.io OE 199NN (M5-D6): '${port}'`);
  }
  return port;
}

const socketIoProxied = new WeakSet<BrowserContext>();
/** Penyadap bingkai teks websocket proksi OE per konteks: websocket yang di-route tidak memicu `page.on("websocket")`. */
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
 * Socket.io satu origin untuk OE (`E2E_TARGET_KIND=oe` dengan `E2E_OE_SOCKETIO_PORT`, [`oeSocketIoPort`]). Klien Desk
 * menyambung ke origin halaman (`frappe/public/js/frappe/socketio_client.js: get_host`, `window.dev_server` mati) dan
 * di oracle hidup nginx frontend meneruskan `location /socket.io` ke proses socketio (image frappe_docker), sedangkan
 * gunicorn OE (`oracle-sandbox.sh serve`) menjawabnya 404, sehingga spec yang bergantung pada realtime (timeline,
 * lonceng) tidak bisa berjalan di OE (handoff-s19, handoff-s24). Peran nginx itu dimainkan di sini: request polling
 * engine.io `/socket.io/` konteks diteruskan ke port socketio OE dengan host yang sama dan cookie halaman, ditambah
 * header yang dipasang blok nginx itu (`proxy_set_header Origin $scheme://<site>`, `X-Frappe-Site-Name <site>`;
 * site = hostname halaman). Tanpa Origin itu handshake polling ditolak "Invalid origin": browser tidak mengirim Origin
 * pada GET satu origin, padahal `realtime/middlewares/authenticate.js` membandingkan hostname Host dan Origin dari
 * request handshake. Upgrade websocket juga diteruskan (sambungan Node ke port socketio dengan header yang sama),
 * sehingga seperti di oracle hidup engine.io naik ke websocket dan long-poll berhenti
 * (`waitForLoadState("networkidle")` tetap bisa tercapai). Klien, server socket.io, dan event yang diterbitkan OE tidak diubah. Target lain atau OE
 * tanpa env: tanpa efek. Idempoten per konteks; dipanggil [`login`].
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
      // Long-poll GET ditahan server sampai ada paket atau ping (pingInterval socket.io 25 detik): tanpa batas waktu.
      const response = await route.fetch({ url: url.toString(), headers, timeout: 0 });
      await route.fulfill({ response });
    } catch {
      // Konteks ditutup saat long-poll masih menunggu, atau socketio OE mati (halaman lalu melihat galat jaringan).
      await route.abort().catch(() => undefined);
    }
  });
  await context.routeWebSocket(/\/socket\.io\//, async (ws) => {
    // `connectToServer()` hanya ke URL asli (port HTTP OE), jadi websocket ke port socketio dibuka sendiri dengan
    // header yang sama seperti nginx (cookie konteks untuk host halaman, Origin, X-Frappe-Site-Name); bingkai
    // diteruskan dua arah, bingkai halaman sebelum sambungan terbuka ditampung.
    const page = new URL(ws.url());
    const url = new URL(ws.url());
    url.port = port;
    const scheme = page.protocol === "wss:" ? "https:" : "http:";
    const cookie = (await context.cookies(`${scheme}//${page.host}`)).map((c) => `${c.name}=${c.value}`).join("; ");
    // Node (undici) menerima `WebSocketInit` `{headers}` di argumen kedua; tipe DOM hanya mengenal `protocols`.
    const init = { headers: { cookie, origin: `${scheme}//${page.hostname}`, "x-frappe-site-name": page.hostname } };
    const server = new WebSocket(url.toString(), init as unknown as string[]);
    server.binaryType = "arraybuffer";
    const pending: (string | Buffer)[] = [];
    let closed = false;
    const closePage = () => {
      if (closed) return;
      closed = true;
      ws.close({ code: 1000, reason: "OE: socketio menutup sambungan" });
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
 * Query baca saja ke DB Karat run ini (hanya `TARGET=karat`; DB `E2E_KARAT_DB` yang diekspor scripts/e2e-karat.sh,
 * MariaDB 127.0.0.1:3320). Baris dipisah TAB seperti `mariadb -N -B`. Review G1 G1B-4 (K-M5-20): satu SELECT saja
 * (`;` di tengah, `INTO OUTFILE`, dan nama ber-kualifikasi DB lain ditolak, `dbQueryProblem`), klien `--no-defaults`
 * (`~/.my.cnf` tidak menimpa `MYSQL_PWD`) dengan sesi `READ ONLY` (DML dan DDL ditolak server, ERROR 1792).
 */
export function dbQuery(sql: string, env: Record<string, string | undefined> = process.env): string[][] {
  if (TARGET !== "karat") throw new Error("dbQuery hanya untuk TARGET=karat (DB oracle hidup tidak dibaca spec)");
  const db = env.E2E_KARAT_DB ?? "";
  if (!/^karat_[A-Za-z0-9_]+$/.test(db)) throw new Error(`dbQuery: E2E_KARAT_DB tidak valid: '${db}'`);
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
 * Bagian 2.2 butir 1: form /login lalu tunggu /desk. `user` boleh objek `{usr, pwd}` atau kunci `USERS`. Di OE
 * dengan `E2E_OE_SOCKETIO_PORT` konteks halaman lebih dulu diberi proksi socket.io ([`routeOeSocketIo`]).
 */
export async function login(page: Page, user: User | UserKey = ADMIN) {
  const { usr, pwd } = typeof user === "string" ? USERS[user] : user;
  await routeOeSocketIo(page.context());
  await page.goto("/login");
  await page.fill("#login_email", usr);
  await page.fill("#login_password", pwd);
  // v16: tombol submit form login adalah `button.es-button[type=submit]` (frappe/www/login.html),
  // tidak ada lagi `.btn-login`.
  await page.click('section.for-login .form-login button[type="submit"]');
  await page.waitForURL(/\/desk/);
  await expect(page.locator("body")).toBeVisible();
}

/**
 * Logout sesi konteks halaman (`POST /api/method/logout`, `frappe/handler.py: logout` ber-`methods=["POST"]` ->
 * `LoginManager.logout`), supaya spec tidak meninggalkan baris `tabSessions` di oracle hidup (K-G1-6, review G1 B-9).
 * Sesi yang sudah membuka Desk menyimpan `csrf_token`, jadi header `X-Frappe-CSRF-Token` wajib
 * (`frappe/auth.py: HTTPRequest.validate_csrf_token`). Tanpa sesi (cookie `sid` kosong atau `Guest`) tidak ada yang
 * dikirim. Tidak pernah melempar: dipakai di `afterEach`, juga sesudah tes yang gagal. Status selain 200 dicetak ke
 * stderr (K-G2-2: sesi yang tidak tertutup terlihat di log run, bukan diam) dan dikembalikan; `null` bila tidak ada
 * sesi atau konteks sudah ditutup. Panggil sebelum `context.close()`.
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
      console.error(`logout: POST /api/method/logout dijawab ${res.status()}; sesi mungkin tertinggal`);
    }
    return res.status();
  } catch {
    // halaman/konteks sudah ditutup: tidak ada sesi yang tersisa di sisi klien.
    return null;
  }
}

/**
 * User sesi konteks menurut server (`frappe.auth.get_logged_user`, `@frappe.whitelist()` tanpa `allow_guest`): null bila
 * sesi sudah tidak berlaku (401 `session_expired`, 403 Guest) atau Guest.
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
 * Tutup sesi login form di `afterEach`, juga sesudah tes gagal (K-G2-2, review G2 E-2). Sesi yang sudah tidak berlaku
 * dilewati tanpa menunggu token CSRF Desk. Website User tidak punya `/desk` (403) untuk token CSRF, jadi lewat
 * `/logout` (`www/logout.html` -> `frappe.logout()` -> POST `logout` bertoken CSRF halaman); user Desk lewat
 * [`logout`]. Melempar bila sesi masih berlaku sesudahnya.
 */
export async function closeSession(page: Page): Promise<void> {
  const context = page.context();
  if (!(await loggedUser(context))) return;
  await page.goto("/logout");
  await page.waitForURL(/\/login/, { timeout: 15_000 }).catch(() => undefined);
  if (await loggedUser(context)) await logout(page);
  const left = await loggedUser(context);
  if (left) throw new Error(`sesi ${left} masih berlaku sesudah logout`);
}

/** Login lewat API (`POST /api/method/login`) untuk konteks pembersihan tanpa form. */
export async function loginApi(context: BrowserContext, user: User | UserKey = ADMIN) {
  const { usr, pwd } = typeof user === "string" ? USERS[user] : user;
  const res = await context.request.post("/api/method/login", { form: { usr, pwd } });
  expect(res.status(), `login API ${usr}`).toBe(200);
}

export type Allow = string | RegExp;
/** Error tak terduga; `allowed` (tidak enumerable, jadi `toEqual([])` tetap berlaku) memuat error yang diizinkan. */
export type WatchedErrors = string[] & { readonly allowed: string[] };

function matches(text: string, pattern: Allow): boolean {
  return typeof pattern === "string" ? text.includes(pattern) : pattern.test(text);
}

/**
 * Kumpulkan error console, pageerror, dan respons 5xx; acceptance menuntut ketiganya nol. Error console yang cocok
 * dengan `allow` (substring atau RegExp tanpa flag `g`, dicocokkan dengan teks dan URL sumbernya) dipindah ke
 * `.allowed` supaya spec bisa menuntut jumlah tepat (jebakan 8: route tanpa izin = satu error console 403).
 * Respons ≥ 500 tidak pernah diizinkan. Juga merekam method bila `E2E_RECORD_METHODS` diisi (recordMethods).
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
 * Rekaman method oracle untuk audit G12 (plan S4): bila env `E2E_RECORD_METHODS` berisi path file, setiap respons
 * `/api/method/<m>` ditambahkan sebagai satu baris JSON `{method, verb, status, user, spec}` (user dari cookie
 * `user_id`). Diringkas `e2e/scripts/aggregate-methods.mjs` menjadi `tests/data/oracle-methods.json`.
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
  /** ms sejak collectSocketFrames dipanggil */
  at: number;
  dir: "in" | "out";
  transport: "websocket" | "polling";
  ns: string;
  event: string;
  args: unknown[];
};

/** Satu paket engine.io `4` + socket.io `2` (EVENT): `42/<ns>,<id>[...]`. Paket lain (ping, CONNECT) diabaikan. */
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
 * Rekam bingkai EVENT socket.io halaman, baik lewat websocket (`page.on("websocket")`) maupun polling XHR (respons
 * GET dan body POST `/socket.io/`, paket dipisah `\x1e`). Desk mulai dengan polling lalu upgrade ke websocket. Di OE
 * berproksi ([`routeOeSocketIo`]) websocket di-route sehingga `page.on("websocket")` tidak terpicu; bingkainya diambil
 * dari penyadap proksi konteks halaman (semua halaman konteks itu; spec memakai satu halaman per konteks).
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
    /** Tunggu bingkai `event` (arah `dir`, opsional `where`) paling lama `timeout` ms. */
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
        if (Date.now() > deadline) throw new Error(`bingkai socket ${dir} ${event} tidak datang dalam ${timeout} ms`);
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

/** Token CSRF sesi konteks: dari `frappe.csrf_token` halaman Desk yang terbuka, atau halaman /desk sementara. */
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
    if (!t) throw new Error("frappe.csrf_token kosong di /desk");
    return t;
  } finally {
    await page.close();
  }
}

export type Api = {
  csrf: string;
  /** `POST /api/method/<method>` dengan body form (nilai non-string di-JSON-kan seperti `frappe.call`). */
  call(method: string, args?: Record<string, unknown>): Promise<APIResponse>;
  get(path: string): Promise<APIResponse>;
  /** `DELETE /api/resource/<doctype>/<name>`; 404 dianggap sudah terhapus. */
  deleteDoc(doctype: string, name: string): Promise<void>;
};

/**
 * Klien API bersesi konteks (cookie sama dengan browser) untuk pembersihan `afterAll`. CSRF dari `frappe.csrf_token`
 * (frappe/sessions.py `get_csrf_token`, dicek `frappe.auth.validate_csrf_token` untuk method selain GET).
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
        throw new Error(`hapus ${doctype}/${name}: ${res.status()} ${(await res.text()).slice(0, 300)}`);
      }
    },
  };
}

/**
 * API key fixture (CLAUDE.md) untuk pembersihan tanpa sesi: `Authorization: token <key>:<secret>`
 * (`frappe/auth.py: validate_auth` -> `validate_api_key_secret`) tidak membuat baris `tabSessions` dan tidak butuh
 * CSRF (review G1 B-9).
 */
export const API_KEYS: Readonly<Record<string, string>> = {
  [USER_LIMITED.usr]: "ktlimitedkey001:ktlimitedsec001",
  [USER_PERM.usr]: "ktpermkey000001:ktpermsec000001",
};

export type TokenApi = {
  call(method: string, args?: Record<string, unknown>): Promise<APIResponse>;
  /** `DELETE /api/resource/<doctype>/<name>`; 404 dianggap sudah terhapus. */
  deleteDoc(doctype: string, name: string): Promise<void>;
  /**
   * Hapus dokumen submittable: bila masih `docstatus` 1, cancel dulu (`frappe.client.cancel`), karena
   * `model/delete_doc.py: check_permission_and_not_submitted` menolak menghapus dokumen submitted. 404 = sudah hilang.
   */
  cancelAndDelete(doctype: string, name: string): Promise<void>;
  dispose(): Promise<void>;
};

/** Klien API ber-API-key untuk `user` (harus ada di [`API_KEYS`]), tanpa login form dan tanpa sesi. */
export async function apiToken(user: User | UserKey = USER_LIMITED): Promise<TokenApi> {
  const { usr } = typeof user === "string" ? USERS[user] : user;
  const key = API_KEYS[usr];
  if (!key) throw new Error(`API key ${usr} tidak ada di fixture`);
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
      throw new Error(`hapus ${doctype}/${name}: ${res.status()} ${(await res.text()).slice(0, 300)}`);
    }
  };
  return {
    call: (method, args = {}) => req.post(`/api/method/${method}`, { form: form(args) }),
    deleteDoc,
    async cancelAndDelete(doctype, name) {
      const got = await req.get(path(doctype, name));
      if (got.status() === 404) return;
      if (got.status() !== 200) {
        throw new Error(`baca ${doctype}/${name}: ${got.status()} ${(await got.text()).slice(0, 300)}`);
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
