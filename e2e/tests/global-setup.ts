// Penjaga counter oracle (docs/m4/plan.md M4-D21 c, M4-D4 b): untuk TARGET=oracle di luar CI (CI != 1), rekam
// `tabSeries.current`, `tabDocument Naming Rule.counter`, nilai sequence DocType autoincrement, jumlah baris
// `tabDashboard Settings` (jejak workspace ber-chart) dan `tabUser Permission`, serta ringkasan dokumen seed snapshot
// per tabel (review G3 A-5: `jumlah/terdaftar crc` atas `name|modified` dokumen di
// `crates/karat-difftest/data/seed-docs.txt`, sama dengan `karat-difftest counters` jenis `seed`) sebelum run;
// teardown (fungsi yang dikembalikan globalSetup) membandingkannya lagi dan menggagalkan run dengan "counter oracle
// bergeser" bila ada yang berubah. Spec yang menyimpan atau menghapus seed (mis. Report `kt4-report-*`) gagal di
// sini walau tesnya lulus.
//
// Hanya membaca: SELECT lewat `docker compose -p karat-oracle exec -T db mariadb` (host MariaDB oracle menolak root
// dari luar container). Sequence dibaca dari tabelnya (`next_not_cached_value`), bukan NEXTVAL.
//
// Env: E2E_COUNTER_GUARD=1 memaksa aktif (scripts/e2e-oracle-local.sh), 0 mematikan; E2E_ORACLE_DB (bawaan dari
// site_config.json oracle.localhost); ORACLE_COMPOSE_PROJECT (bawaan karat-oracle); ORACLE_DB_ROOT_PASSWORD.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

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
  c["tabDashboard Settings (jumlah baris)"] = query(db, "SELECT COUNT(*) FROM `tabDashboard Settings`")[0]?.[0] ?? "";
  c["tabUser Permission (jumlah baris)"] = query(db, "SELECT COUNT(*) FROM `tabUser Permission`")[0]?.[0] ?? "";
  Object.assign(c, seedDigests(db));
  return c;
}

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

/** Ringkasan seed per tabel dalam satu query: `seed <tabel>` -> `<ada>/<terdaftar> <crc>`. */
export function seedDigests(db: string): Counters {
  const docs = seedDocs();
  const parts = [...docs].map(
    ([table, names]) =>
      `SELECT '${table}', CONCAT(COUNT(*), '/${names.length} ', COALESCE(BIT_XOR(CRC32(CONCAT_WS('|', name, modified))), 0)) ` +
      `FROM \`${table}\` WHERE name IN (${names.map(sqlString).join(", ")})`,
  );
  const c: Counters = {};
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
      throw new Error(`counter oracle bergeser (M4-D21 c):\n  ${shifted.join("\n  ")}`);
    }
    console.log("penjaga counter oracle: tidak ada counter yang bergeser");
  };
}
