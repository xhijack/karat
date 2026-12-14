// Pagar target E2E tanpa impor Playwright (docs/m5/plan.md M5-D18 h butir 3, M5-D6; review G1 G1B-2 dan G1B-4,
// K-M5-20). Dipakai e2e/tests/helpers.ts (`isLiveOracle`, `requireRestoredRun`, `dbQuery`) dan
// e2e/tests/global-setup.ts, dan diuji `node e2e/scripts/target-kind-selftest.ts` (node 22, tipe dibuang).
//
// Aturan:
// - Oracle hidup dinilai dari URL lebih dulu: port 8020 (oracle/compose.yaml; semua alias host lokal menuju proses
//   yang sama) tetap oracle hidup walau `TARGET=karat` atau `E2E_TARGET_KIND=oe` (dulu kedua env itu membuat
//   `isLiveOracle` false sebelum URL dicek, sehingga `requireRestoredRun` lolos ke oracle hidup).
// - `E2E_TARGET_KIND=oe` wajib `TARGET=oracle` dan `ORACLE_URL` eksplisit berport OE 197NN-199NN (M5-D6; HTTP OE
//   tahap/gerbang/reviewer di 197NN, `scripts/oracle-sandbox.sh serve` mencetak `ORACLE_URL`). Selain itu galat, bukan
//   jatuh diam-diam ke URL bawaan oracle hidup.
// - `dbQuery`: satu pernyataan SELECT, tanpa `;` di tengah, tanpa `INTO OUTFILE/DUMPFILE`, tanpa nama ber-kualifikasi
//   DB lain (DB oracle `_<16 hex>`, `karat_*` selain DB run, skema sistem).

export type Env = Record<string, string | undefined>;

export const LIVE_ORACLE_PORT = "8020";
export const OE_PORT_MIN = 19700;
export const OE_PORT_MAX = 19999;
export const DEFAULT_ORACLE_URL = "http://oracle.localhost:8020";
export const DEFAULT_KARAT_URL = "http://karat.localhost:8021";

/** Port URL (`http:` tanpa port = 80, `https:` = 443). */
export function effectivePort(u: URL): string {
  return u.port || (u.protocol === "https:" ? "443" : "80");
}

/** URL target seperti `use.baseURL` playwright.config.ts. */
export function targetUrl(env: Env, target: string = env.TARGET ?? "oracle"): string {
  return target === "karat" ? (env.KARAT_URL ?? DEFAULT_KARAT_URL) : (env.ORACLE_URL ?? DEFAULT_ORACLE_URL);
}

/** Oracle hidup menurut URL saja: port 8020, apa pun host dan `TARGET`-nya. URL tidak sah dianggap oracle hidup. */
export function isLiveOracleUrl(url: string): boolean {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return true;
  }
  return effectivePort(u) === LIVE_ORACLE_PORT;
}

/** Masalah konfigurasi `E2E_TARGET_KIND` (null = sah). */
export function targetKindProblem(env: Env): string | null {
  const kind = env.E2E_TARGET_KIND ?? "";
  if (kind === "") return null;
  if (kind !== "oe") return `E2E_TARGET_KIND tidak dikenal: '${kind}' (hanya 'oe')`;
  const target = env.TARGET ?? "oracle";
  if (target !== "oracle") return `E2E_TARGET_KIND=oe butuh TARGET=oracle (TARGET=${target})`;
  const raw = (env.ORACLE_URL ?? "").trim();
  if (!raw) {
    return (
      `E2E_TARGET_KIND=oe tanpa ORACLE_URL: URL bawaan ${DEFAULT_ORACLE_URL} adalah oracle hidup; ` +
      "set ORACLE_URL=http://oracle.localhost:<197NN> (dicetak scripts/oracle-sandbox.sh serve)"
    );
  }
  let u: URL;
  try {
    u = new URL(raw);
  } catch {
    return `E2E_TARGET_KIND=oe tetapi ORACLE_URL bukan URL: '${raw}'`;
  }
  const port = Number(effectivePort(u));
  if (!(port >= OE_PORT_MIN && port <= OE_PORT_MAX)) {
    return `E2E_TARGET_KIND=oe tetapi ORACLE_URL ${raw} berport ${port}, bukan port OE ${OE_PORT_MIN}-${OE_PORT_MAX} (M5-D6)`;
  }
  return null;
}

/** Galat bila konfigurasi target tidak sah ([`targetKindProblem`]). */
export function assertTargetKind(env: Env): void {
  const problem = targetKindProblem(env);
  if (problem) throw new Error(`pagar target E2E (M5-D18 h, review G1 G1B-2): ${problem}`);
}

const SYSTEM_SCHEMAS = /^(information_schema|mysql|performance_schema|sys)$/i;
const OTHER_DB = /^(_[0-9a-f]{16}|karat_[A-Za-z0-9_]+)$/i;

/** Masalah SQL `dbQuery` (null = sah): satu SELECT baca saja atas DB `db`. */
export function dbQueryProblem(sql: string, db: string): string | null {
  if (!/^\s*select\b/i.test(sql)) return "hanya SELECT";
  const body = sql.replace(/;\s*$/, "");
  if (body.includes(";")) return "multi-statement ditolak (`;` selain satu di akhir)";
  if (/\binto\s+(outfile|dumpfile)\b/i.test(body)) return "SELECT ... INTO OUTFILE/DUMPFILE ditolak";
  for (const m of body.matchAll(/`?([A-Za-z0-9_$]+)`?\s*\.\s*`?[A-Za-z_$`]/g)) {
    const name = m[1];
    if (SYSTEM_SCHEMAS.test(name) || (OTHER_DB.test(name) && name !== db)) {
      return `nama ber-kualifikasi DB lain ditolak: '${name}'`;
    }
  }
  return null;
}

/** Argumen klien `mariadb` untuk `dbQuery`: tanpa berkas opsi (`~/.my.cnf` menimpa `MYSQL_PWD`) dan sesi baca saja. */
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
