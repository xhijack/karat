// E2E target guard without importing Playwright (docs/m5/plan.md M5-D18 h item 3, M5-D6; review G1 G1B-2 and G1B-4,
// K-M5-20). Used by e2e/tests/helpers.ts (`isLiveOracle`, `requireRestoredRun`, `dbQuery`) and
// e2e/tests/global-setup.ts, and tested by `node e2e/scripts/target-kind-selftest.ts` (node 22, types stripped).
//
// Rules:
// - The live oracle is judged from the URL first: port 8020 (oracle/compose.yaml; all local host aliases lead to the
//   same process) stays the live oracle even with `TARGET=karat` or `E2E_TARGET_KIND=oe` (before, both envs made
//   `isLiveOracle` false before the URL was checked, so `requireRestoredRun` passed on the live oracle).
// - `E2E_TARGET_KIND=oe` requires `TARGET=oracle` and an explicit `ORACLE_URL` on a local host with an OE HTTP port
//   (M6-D6: 207NN for stages/gates/reviewers, 20080 and 20095 for CI; `scripts/oracle-sandbox.sh serve` prints
//   `ORACLE_URL`). Anything else is an error, not a silent fallback to the default URL of the live oracle. The port
//   table is the same as in crates/karat-difftest/src/oracle_jobs.rs (`OE_HTTP_PORTS`, `OE_SOCKETIO_PORTS`).
// - `dbQuery`: one SELECT statement, no `;` in the middle, no `INTO OUTFILE/DUMPFILE`, no names qualified with
//   another DB (oracle DB `_<16 hex>`, `karat_*` other than the run DB, system schemas).

export type Env = Record<string, string | undefined>;

export const LIVE_ORACLE_PORT = "8020";
/** Ports of one OE service (M6-D6): the range for stages/gates/reviewers (bounds included) and the exact CI ports. */
export type OePorts = { min: number; max: number; ci: readonly number[] };
export const OE_HTTP_PORTS: OePorts = { min: 20700, max: 20799, ci: [20080, 20095] };
export const OE_SOCKETIO_PORTS: OePorts = { min: 20900, max: 20999, ci: [20082, 20097] };
export const DEFAULT_ORACLE_URL = "http://oracle.localhost:8020";
export const DEFAULT_KARAT_URL = "http://karat.localhost:8021";

/** Port of a URL (`http:` without a port = 80, `https:` = 443). */
export function effectivePort(u: URL): string {
  return u.port || (u.protocol === "https:" ? "443" : "80");
}

/** Whether `port` belongs to OE for that service. */
export function isOePort(ports: OePorts, port: number): boolean {
  return (port >= ports.min && port <= ports.max) || ports.ci.includes(port);
}

/** Port table for error messages, e.g. `20700-20799, 20080, 20095`. */
export function describeOePorts(ports: OePorts): string {
  return [`${ports.min}-${ports.max}`, ...ports.ci].join(", ");
}

/** Local host: OE listens only on 127.0.0.1. */
function isLocalHost(host: string): boolean {
  return host === "127.0.0.1" || host === "localhost" || host.endsWith(".localhost");
}

/** Target URL, like `use.baseURL` in playwright.config.ts. */
export function targetUrl(env: Env, target: string = env.TARGET ?? "oracle"): string {
  return target === "karat" ? (env.KARAT_URL ?? DEFAULT_KARAT_URL) : (env.ORACLE_URL ?? DEFAULT_ORACLE_URL);
}

/** Live oracle by URL alone: port 8020, whatever the host and `TARGET`. An invalid URL counts as the live oracle. */
export function isLiveOracleUrl(url: string): boolean {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return true;
  }
  return effectivePort(u) === LIVE_ORACLE_PORT;
}

/** Problem in the `E2E_TARGET_KIND` configuration (null = valid). */
export function targetKindProblem(env: Env): string | null {
  const kind = env.E2E_TARGET_KIND ?? "";
  if (kind === "") return null;
  if (kind !== "oe") return `unknown E2E_TARGET_KIND: '${kind}' (only 'oe')`;
  const target = env.TARGET ?? "oracle";
  if (target !== "oracle") return `E2E_TARGET_KIND=oe needs TARGET=oracle (TARGET=${target})`;
  const raw = (env.ORACLE_URL ?? "").trim();
  if (!raw) {
    return (
      `E2E_TARGET_KIND=oe without ORACLE_URL: the default URL ${DEFAULT_ORACLE_URL} is the live oracle; ` +
      "set ORACLE_URL=http://oracle.localhost:<207NN> (printed by scripts/oracle-sandbox.sh serve)"
    );
  }
  let u: URL;
  try {
    u = new URL(raw);
  } catch {
    return `E2E_TARGET_KIND=oe but ORACLE_URL is not a URL: '${raw}'`;
  }
  const port = Number(effectivePort(u));
  if (!isOePort(OE_HTTP_PORTS, port)) {
    return `E2E_TARGET_KIND=oe but ORACLE_URL ${raw} has port ${port}, not an OE port ${describeOePorts(OE_HTTP_PORTS)} (M6-D6)`;
  }
  if (!isLocalHost(u.hostname)) {
    return `E2E_TARGET_KIND=oe but ORACLE_URL ${raw} is not a local host (OE listens only on 127.0.0.1)`;
  }
  return null;
}

/** Throws if the target configuration is invalid ([`targetKindProblem`]). */
export function assertTargetKind(env: Env): void {
  const problem = targetKindProblem(env);
  if (problem) throw new Error(`E2E target guard (M5-D18 h, review G1 G1B-2): ${problem}`);
}

const SYSTEM_SCHEMAS = /^(information_schema|mysql|performance_schema|sys)$/i;
const OTHER_DB = /^(_[0-9a-f]{16}|karat_[A-Za-z0-9_]+)$/i;

/** Problem in the SQL of `dbQuery` (null = valid): one read-only SELECT on the DB `db`. */
export function dbQueryProblem(sql: string, db: string): string | null {
  if (!/^\s*select\b/i.test(sql)) return "SELECT only";
  const body = sql.replace(/;\s*$/, "");
  if (body.includes(";")) return "multi-statement rejected (`;` other than one at the end)";
  if (/\binto\s+(outfile|dumpfile)\b/i.test(body)) return "SELECT ... INTO OUTFILE/DUMPFILE rejected";
  for (const m of body.matchAll(/`?([A-Za-z0-9_$]+)`?\s*\.\s*`?[A-Za-z_$`]/g)) {
    const name = m[1];
    if (SYSTEM_SCHEMAS.test(name) || (OTHER_DB.test(name) && name !== db)) {
      return `name qualified with another DB rejected: '${name}'`;
    }
  }
  return null;
}

/** `mariadb` client arguments for `dbQuery`: no option file (`~/.my.cnf` overrides `MYSQL_PWD`), read-only session. */
export function dbQueryArgs(db: string, sql: string, env: Env): string[] {
  return [
    "--no-defaults",
    "--init-command=SET SESSION TRANSACTION READ ONLY",
    "-h",
    "127.0.0.1",
    "-P",
    env.ORACLE_DB_PORT ?? "3320",
    "-uroot",
    "-N",
    "-B",
    db,
    "-e",
    sql,
  ];
}
