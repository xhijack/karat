// Penjaga counter oracle (docs/m4/plan.md M4-D21 c, M4-D4 b; diselaraskan dengan docs/m5/plan.md M5-D21 di
// penutupan S3 M5, K-M5-8): untuk TARGET=oracle di luar CI (CI != 1), rekam `tabSeries.current`, `tabDocument Naming
// Rule.counter`, nilai sequence DocType autoincrement, baris jejak tulis yang sama dengan `karat-difftest counters`
// jenis `rows` (`crates/karat-difftest/src/guard.rs: ROW_PROBES`: jumlah baris `tabDashboard Settings`, Notification
// Settings `user_nosettings`, `last_synced_on` Dashboard Chart, dan sejak M5-D21 jumlah User Permission, Custom Field,
// Property Setter, User, Role, Has Role, Custom DocPerm), sidik skema tabel `tabKT*` (H-C8: kolom dan index dari
// information_schema; DDL tak sengaja tidak menggeser counter mana pun), serta ringkasan dokumen seed snapshot per
// tabel (review G3 A-5, M5-D21: `jumlah/terdaftar crc` atas `name|modified` ditambah kolom meta `_liked_by`,
// `_comments`, `_user_tags`, `_assign` yang ada di tabel, persis rumus `guard.rs: read_seed_digests`, sehingga like,
// komentar, tag, dan assign yang ditulis tanpa `modified` ikut terdeteksi) sebelum run; teardown (fungsi yang
// dikembalikan globalSetup) membandingkannya lagi dan menggagalkan run dengan "counter oracle bergeser" bila ada yang
// berubah. Spec yang menyimpan atau menghapus seed (mis. Report `kt4-report-*`) gagal di sini walau tesnya lulus.
// Nilai informatif M5-D21 (lonceng, Notification Log, tema, sesi) tidak direkam: berubah oleh pemakaian baca biasa.
//
// Hanya membaca: SELECT lewat `docker compose -p karat-oracle exec -T db mariadb` (host MariaDB oracle menolak root
// dari luar container). Sequence dibaca dari tabelnya (`next_not_cached_value`), bukan NEXTVAL.
//
// Env: E2E_COUNTER_GUARD=1 memaksa aktif (scripts/e2e-oracle-local.sh), 0 mematikan; E2E_ORACLE_DB (bawaan dari
// site_config.json oracle.localhost); ORACLE_COMPOSE_PROJECT (bawaan karat-oracle); ORACLE_DB_ROOT_PASSWORD.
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
  if (!name || !/^[A-Za-z0-9_]+$/.test(name)) throw new Error(`nama database oracle tidak valid: '${name}'`);
  return name;
}

function query(db: string, sql: string): string[][] {
  const out = compose(["exec", "-T", "-e", `MYSQL_PWD=${rootPassword}`, "db", "mariadb", "-uroot", "-N", "-B", db, "-e", sql]);
  return out
    .split("\n")
    .filter((l) => l !== "")
    .map((l) => l.split("\t"));
}

/** Potret counter oracle, kunci terurut supaya perbandingan dan pesan deterministik. */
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
  if (safe.length !== seqs.length) throw new Error(`nama sequence tak terduga: ${seqs.join(", ")}`);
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
 * Baris jejak tulis, sama dengan `crates/karat-difftest/src/guard.rs: ROW_PROBES` (nama kunci dan SQL satu nilai;
 * NULL ditulis `NULL`). Hanya SELECT.
 */
export const ROW_PROBES: ReadonlyArray<readonly [string, string]> = [
  ["Dashboard Settings (jumlah baris)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabDashboard Settings`"],
  [
    "Notification Settings user_nosettings@example.com (jumlah baris)",
    "SELECT CAST(COUNT(*) AS CHAR) FROM `tabNotification Settings` WHERE `name` = 'user_nosettings@example.com'",
  ],
  ["Dashboard Chart last_synced_on (maks)", "SELECT CAST(MAX(`last_synced_on`) AS CHAR) FROM `tabDashboard Chart`"],
  ["User Permission (jumlah baris)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabUser Permission`"],
  // M5-D21 (H-C8, M5-D5 b): DocType kustomisasi dan user/role tidak ditulis di oracle hidup.
  ["Custom Field (jumlah baris)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabCustom Field`"],
  ["Property Setter (jumlah baris)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabProperty Setter`"],
  ["User (jumlah baris)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabUser`"],
  ["Role (jumlah baris)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabRole`"],
  ["Has Role (jumlah baris)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabHas Role`"],
  ["Custom DocPerm (jumlah baris)", "SELECT CAST(COUNT(*) AS CHAR) FROM `tabCustom DocPerm`"],
];

/**
 * Sidik skema tabel `tabKT*` (M5-D21, H-C8): `jumlah crc` kolom dan index dari information_schema. Nilainya tidak
 * sama dengan sidik FNV `karat-difftest counters` (`schema.rs`), cukup untuk membandingkan sebelum/sesudah run ini.
 */
export const SCHEMA_PROBES: ReadonlyArray<readonly [string, string]> = [
  [
    "skema tabKT* (kolom)",
    "SELECT CONCAT(COUNT(*), ' ', COALESCE(BIT_XOR(CRC32(CONCAT_WS('|', TABLE_NAME, COLUMN_NAME, ORDINAL_POSITION, " +
      "COLUMN_TYPE, IS_NULLABLE, IFNULL(COLUMN_DEFAULT, '<NULL>'), IFNULL(COLLATION_NAME, ''), EXTRA))), 0)) " +
      "FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME LIKE 'tabKT%'",
  ],
  [
    "skema tabKT* (index)",
    "SELECT CONCAT(COUNT(*), ' ', COALESCE(BIT_XOR(CRC32(CONCAT_WS('|', TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX, " +
      "COLUMN_NAME, NON_UNIQUE, IFNULL(SUB_PART, '')))), 0)) " +
      "FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME LIKE 'tabKT%'",
  ],
];

/** Daftar seed `tabel -> nama` dari berkas yang dibangkitkan `karat-difftest seed-docs` (review G3 A-5). */
export function seedDocs(text: string = readFileSync(new URL("../../crates/karat-difftest/data/seed-docs.txt", import.meta.url), "utf8")): Map<string, string[]> {
  const out = new Map<string, string[]>();
  for (const line of text.split("\n")) {
    if (line === "" || line.startsWith("#")) continue;
    const tab = line.indexOf("\t");
    if (tab <= 0) throw new Error(`seed-docs.txt: baris bukan tabel<TAB>nama: ${line}`);
    const table = line.slice(0, tab);
    if (!/^tab[A-Za-z0-9 ]+$/.test(table)) throw new Error(`seed-docs.txt: nama tabel tak terduga: ${table}`);
    const names = out.get(table) ?? [];
    names.push(line.slice(tab + 1));
    out.set(table, names);
  }
  return out;
}

const sqlString = (v: string): string => `'${v.replace(/\\/g, "\\\\").replace(/'/g, "''")}'`;

/** Kolom meta yang ditulis tanpa `modified` (`guard.rs: SEED_META_COLUMNS`, M5-D21), urutan tetap. */
export const SEED_META_COLUMNS = ["_liked_by", "_comments", "_user_tags", "_assign"] as const;

/**
 * Kolom crc ringkasan seed (`guard.rs: seed_crc_columns`): `name`, `modified`, lalu kolom meta yang ada di tabel
 * menurut urutan [`SEED_META_COLUMNS`], masing-masing `IFNULL(..., '')` supaya posisinya tetap.
 */
export function seedCrcColumns(present: Iterable<string>): string {
  const have = new Set(present);
  return ["`name`", "`modified`", ...SEED_META_COLUMNS.filter((c) => have.has(c)).map((c) => `IFNULL(\`${c}\`, '')`)].join(
    ", ",
  );
}

/**
 * Ringkasan seed per tabel: `seed <tabel>` -> `<ada>/<terdaftar> <crc>`, rumus `guard.rs: read_seed_digests`
 * (M5-D21); tabel yang hilang `tabel tidak ada`. Tiga query: tabel yang ada, kolom meta, lalu satu UNION ringkasan.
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
      c[`seed ${table}`] = "tabel tidak ada";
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

/** Daftar perubahan `kunci: sebelum -> sesudah` (kosong = tidak bergeser). */
export function diffCounters(before: Counters, after: Counters): string[] {
  const keys = [...new Set([...Object.keys(before), ...Object.keys(after)])].sort();
  return keys
    .filter((k) => before[k] !== after[k])
    .map((k) => `${k}: ${before[k] ?? "(tidak ada)"} -> ${after[k] ?? "(tidak ada)"}`);
}

export default async function globalSetup(): Promise<(() => Promise<void>) | undefined> {
  // Review G1 G1B-2 (K-M5-20): `E2E_TARGET_KIND=oe` tanpa `ORACLE_URL` OE (197NN-199NN) gagal sebelum tes apa pun,
  // supaya spec tidak jatuh diam-diam ke oracle hidup (URL bawaan 8020).
  assertTargetKind(process.env);
  if (!guardEnabled()) return undefined;
  let db: string;
  let before: Counters;
  try {
    db = oracleDb();
    before = snapshotCounters(db);
  } catch (e) {
    throw new Error(
      `penjaga counter oracle: gagal membaca counter (${(e as Error).message.split("\n")[0]}); ` +
        "E2E_COUNTER_GUARD=0 mematikan penjaga, CI=1 untuk run CI berpemulihan",
    );
  }
  console.log(`penjaga counter oracle: ${Object.keys(before).length} nilai direkam dari ${db}`);
  return async () => {
    const shifted = diffCounters(before, snapshotCounters(db));
    if (shifted.length > 0) {
      throw new Error(`counter oracle bergeser (M4-D21 c, M5-D21):\n  ${shifted.join("\n  ")}`);
    }
    console.log("penjaga counter oracle: tidak ada counter yang bergeser");
  };
}
