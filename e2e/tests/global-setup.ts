// Oracle counter guard (docs/m4/plan.md M4-D21 c, M4-D4 b; aligned with docs/m5/plan.md M5-D21 when S3 of M5 was
// closed, K-M5-8): for TARGET=oracle outside CI (CI != 1), records `tabSeries.current`,
// `tabDocument Naming Rule.counter`, the sequence values of autoincrement DocTypes, the write trace rows that equal the
// kind `rows` of `karat-difftest counters` (`crates/karat-difftest/src/guard.rs: ROW_PROBES`: the number of
// `tabDashboard Settings` rows, Notification Settings `user_nosettings`, `last_synced_on` of Dashboard Chart, and since
// M5-D21 the number of User Permission, Custom Field, Property Setter, User, Role, Has Role, Custom DocPerm), the
// schema fingerprint of the `tabKT*` tables (H-C8: columns and indexes from information_schema; accidental DDL moves no
// counter at all), and a digest of the snapshot seed documents per table (review G3 A-5, M5-D21: `count/listed crc`
// over `name|modified` plus the meta columns `_liked_by`, `_comments`, `_user_tags`, `_assign` that the table has,
// exactly the formula of `guard.rs: read_seed_digests`, so that likes, comments, tags and assignments written without
// `modified` are detected too) before the run; the teardown (the function that globalSetup returns) compares them again
// and fails the run with "oracle counters shifted" if anything changed. A spec that saves or deletes seed documents
// (e.g. Report `kt4-report-*`) fails here even if its test passes. The informative values of M5-D21 (bell, Notification
// Log, theme, sessions) are not recorded: ordinary read use changes them.
//
// Read only: SELECT through `docker compose -p karat-oracle exec -T db mariadb` (the oracle's MariaDB host rejects root
// from outside the container). Sequences are read from their table (`next_not_cached_value`), not with NEXTVAL.
//
// Env: E2E_COUNTER_GUARD=1 forces it on (scripts/e2e-oracle-local.sh), 0 turns it off; E2E_ORACLE_DB (default from
// site_config.json of oracle.localhost); ORACLE_COMPOSE_PROJECT (default karat-oracle); ORACLE_DB_ROOT_PASSWORD.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { assertTargetKind } from "./target-kind.ts";

export type Counters = Record<string, string>;

const project = process.env.ORACLE_COMPOSE_PROJECT ?? "karat-oracle";
const rootPassword = process.env.ORACLE_DB_ROOT_PASSWORD ?? "karat-oracle";

export function guardEnabled(env: Record<string, string | undefined> = process.env): boolean {
  if ((env.TARGET ?? "oracle") !== "oracle") return false;
  if (env.E2E_COUNTER_GUARD === "0") return false;
  if (env.E2E_COUNTER_GUARD === "1") return true;
  return env.CI !== "1";
}

function compose(args: string[]): string {
  return execFileSync("docker", ["compose", "-p", project, ...args], {
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
    timeout: 60_000,
  });
}

export function oracleDb(): string {
  const env = process.env.E2E_ORACLE_DB;
  const name =
    env ??
    (
      JSON.parse(
        compose(["exec", "-T", "backend", "cat", "/home/frappe/frappe-bench/sites/oracle.localhost/site_config.json"]),
      ) as { db_name?: string }
    ).db_name;
  if (!name || !/^[A-Za-z0-9_]+$/.test(name)) throw new Error(`invalid oracle database name: '${name}'`);
  return name;
}

function query(db: string, sql: string): string[][] {
  const out = compose(["exec", "-T", "-e", `MYSQL_PWD=${rootPassword}`, "db", "mariadb", "-uroot", "-N", "-B", db, "-e", sql]);
  return out
    .split("\n")
    .filter((l) => l !== "")
    .map((l) => l.split("\t"));
}

/** Snapshot of the oracle counters, with sorted keys so that comparison and messages are deterministic. */
export function snapshotCounters(db: string): Counters {
  const c: Counters = {};
  for (const [name, current] of query(db, "SELECT name, current FROM tabSeries ORDER BY name")) {
    c[`tabSeries '${name}'`] = current ?? "";
  }
  for (const [name, counter] of query(db, "SELECT name, counter FROM `tabDocument Naming Rule` ORDER BY name")) {
    c[`Document Naming Rule ${name}`] = counter ?? "";
  }
  const seqs = query(
    db,
    "SELECT table_name FROM information_schema.tables WHERE table_schema = DATABASE() AND table_type = 'SEQUENCE' ORDER BY table_name",
  ).map(([t]) => t ?? "");
  const safe = seqs.filter((t) => /^[A-Za-z0-9_]+$/.test(t));
  if (safe.length !== seqs.length) throw new Error(`unexpected sequence name: ${seqs.join(", ")}`);
  if (safe.length > 0) {
    const union = safe.map((t) => `SELECT '${t}', next_not_cached_value FROM \`${t}\``).join(" UNION ALL ");
    for (const [t, v] of query(db, union)) c[`sequence ${t}`] = v ?? "";
  }
  const rows = query(db, ROW_PROBES.map(([k, sql]) => `SELECT ${sqlString(k)}, (${sql})`).join(" UNION ALL "));
  for (const [k, v] of rows) c[`rows ${k}`] = v ?? "NULL";
  for (const [k, sql] of SCHEMA_PROBES) c[k] = query(db, sql)[0]?.[0] ?? "";
  Object.assign(c, seedDigests(db));
  return c;
}

/**
 * Write trace rows, the same as `crates/karat-difftest/src/guard.rs: ROW_PROBES` (key name and SQL for one value; NULL
 * is written as `NULL`). SELECT only.
 */
export const ROW_PROBES: ReadonlyArray<readonly [string, string]> = [
  ["Dashboard Settings (row count)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabDashboard Settings`"],
  [
    "Notification Settings user_nosettings@example.com (row count)",
    "SELECT CAST(COUNT(*) AS CHAR) FROM `tabNotification Settings` WHERE `name` = 'user_nosettings@example.com'",
  ],
  ["Dashboard Chart last_synced_on (max)", "SELECT CAST(MAX(`last_synced_on`) AS CHAR) FROM `tabDashboard Chart`"],
  ["User Permission (row count)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabUser Permission`"],
  // M5-D21 (H-C8, M5-D5 b): customization DocTypes and users/roles are not written on the live oracle.
  ["Custom Field (row count)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabCustom Field`"],
  ["Property Setter (row count)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabProperty Setter`"],
  ["User (row count)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabUser`"],
  ["Role (row count)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabRole`"],
  ["Has Role (row count)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabHas Role`"],
  ["Custom DocPerm (row count)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabCustom DocPerm`"],
];

/**
 * Schema fingerprint of the `tabKT*` tables (M5-D21, H-C8): `count crc` of the columns and indexes from
 * information_schema. The value differs from the FNV fingerprint of `karat-difftest counters` (`schema.rs`); it is
 * enough to compare before/after this run.
 */
export const SCHEMA_PROBES: ReadonlyArray<readonly [string, string]> = [
  [
    "schema tabKT* (columns)",
    "SELECT CONCAT(COUNT(*), ' ', COALESCE(BIT_XOR(CRC32(CONCAT_WS('|', TABLE_NAME, COLUMN_NAME, ORDINAL_POSITION, " +
      "COLUMN_TYPE, IS_NULLABLE, IFNULL(COLUMN_DEFAULT, '<NULL>'), IFNULL(COLLATION_NAME, ''), EXTRA))), 0)) " +
      "FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME LIKE 'tabKT%'",
  ],
  [
    "schema tabKT* (indexes)",
    "SELECT CONCAT(COUNT(*), ' ', COALESCE(BIT_XOR(CRC32(CONCAT_WS('|', TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX, " +
      "COLUMN_NAME, NON_UNIQUE, IFNULL(SUB_PART, '')))), 0)) " +
      "FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME LIKE 'tabKT%'",
  ],
];

/** Seed list `table -> names` from the file that `karat-difftest seed-docs` generates (review G3 A-5). */
export function seedDocs(text: string = readFileSync(new URL("../../crates/karat-difftest/data/seed-docs.txt", import.meta.url), "utf8")): Map<string, string[]> {
  const out = new Map<string, string[]>();
  for (const line of text.split("\n")) {
    if (line === "" || line.startsWith("#")) continue;
    const tab = line.indexOf("\t");
    if (tab <= 0) throw new Error(`seed-docs.txt: line is not table<TAB>name: ${line}`);
    const table = line.slice(0, tab);
    if (!/^tab[A-Za-z0-9 ]+$/.test(table)) throw new Error(`seed-docs.txt: unexpected table name: ${table}`);
    const names = out.get(table) ?? [];
    names.push(line.slice(tab + 1));
    out.set(table, names);
  }
  return out;
}

const sqlString = (v: string): string => `'${v.replace(/\\/g, "\\\\").replace(/'/g, "''")}'`;

/** Meta columns that are written without `modified` (`guard.rs: SEED_META_COLUMNS`, M5-D21), in a fixed order. */
export const SEED_META_COLUMNS = ["_liked_by", "_comments", "_user_tags", "_assign"] as const;

/**
 * crc columns of the seed digest (`guard.rs: seed_crc_columns`): `name`, `modified`, then the meta columns that the
 * table has in the order of [`SEED_META_COLUMNS`], each as `IFNULL(..., '')` so that its position is fixed.
 */
export function seedCrcColumns(present: Iterable<string>): string {
  const have = new Set(present);
  return ["`name`", "`modified`", ...SEED_META_COLUMNS.filter((c) => have.has(c)).map((c) => `IFNULL(\`${c}\`, '')`)].join(
    ", ",
  );
}

/**
 * Seed digest per table: `seed <table>` -> `<present>/<listed> <crc>`, the formula of `guard.rs: read_seed_digests`
 * (M5-D21); a missing table gives `table does not exist`. Three queries: the existing tables, the meta columns, then
 * one UNION of the digests.
 */
export function seedDigests(db: string): Counters {
  const docs = seedDocs();
  const c: Counters = {};
  if (docs.size === 0) return c;
  const tables = [...docs.keys()].map(sqlString).join(", ");
  const existing = new Set(
    query(db, `SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME IN (${tables})`).map(
      ([t]) => t ?? "",
    ),
  );
  const meta = new Map<string, string[]>();
  const metaList = SEED_META_COLUMNS.map((m) => sqlString(m)).join(", ");
  for (const [t, col] of query(
    db,
    "SELECT TABLE_NAME, COLUMN_NAME FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() " +
      `AND TABLE_NAME IN (${tables}) AND COLUMN_NAME IN (${metaList})`,
  )) {
    if (t === undefined || col === undefined) continue;
    meta.set(t, [...(meta.get(t) ?? []), col]);
  }
  const parts: string[] = [];
  for (const [table, names] of docs) {
    if (!existing.has(table)) {
      c[`seed ${table}`] = "table does not exist";
      continue;
    }
    parts.push(
      `SELECT ${sqlString(table)}, CONCAT(COUNT(*), '/${names.length} ', ` +
        `COALESCE(BIT_XOR(CRC32(CONCAT_WS('|', ${seedCrcColumns(meta.get(table) ?? [])}))), 0)) ` +
        `FROM \`${table}\` WHERE \`name\` IN (${names.map(sqlString).join(", ")})`,
    );
  }
  if (parts.length === 0) return c;
  for (const [table, v] of query(db, parts.join(" UNION ALL "))) c[`seed ${table}`] = v ?? "";
  return c;
}

/** List of changes `key: before -> after` (empty = nothing shifted). */
export function diffCounters(before: Counters, after: Counters): string[] {
  const keys = [...new Set([...Object.keys(before), ...Object.keys(after)])].sort();
  return keys
    .filter((k) => before[k] !== after[k])
    .map((k) => `${k}: ${before[k] ?? "(missing)"} -> ${after[k] ?? "(missing)"}`);
}

export default async function globalSetup(): Promise<(() => Promise<void>) | undefined> {
  // Review G1 G1B-2 (K-M5-20): `E2E_TARGET_KIND=oe` without an OE `ORACLE_URL` (M6-D6: 207NN) fails before any test,
  // so that specs do not silently fall back to the live oracle (default URL 8020).
  assertTargetKind(process.env);
  if (!guardEnabled()) return undefined;
  let db: string;
  let before: Counters;
  try {
    db = oracleDb();
    before = snapshotCounters(db);
  } catch (e) {
    throw new Error(
      `oracle counter guard: cannot read the counters (${(e as Error).message.split("\n")[0]}); ` +
        "E2E_COUNTER_GUARD=0 turns the guard off, CI=1 is for a CI run with restore",
    );
  }
  console.log(`oracle counter guard: ${Object.keys(before).length} values recorded from ${db}`);
  return async () => {
    const shifted = diffCounters(before, snapshotCounters(db));
    if (shifted.length > 0) {
      throw new Error(`oracle counters shifted (M4-D21 c, M5-D21):\n  ${shifted.join("\n  ")}`);
    }
    console.log("oracle counter guard: no counter shifted");
  };
}
