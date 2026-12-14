// Self-test pagar target E2E (review G1 G1B-2, G1B-4; K-M5-20): `node e2e/scripts/target-kind-selftest.ts`
// (node >= 22.18, tipe TypeScript dibuang). Menguji e2e/tests/target-kind.ts dan, lewat impor e2e/tests/helpers.ts,
// `isLiveOracle`/`requireRestoredRun` dengan env proses yang diubah per kasus. Tanpa jaringan, tanpa DB.
import { execFileSync } from "node:child_process";
import { assertTargetKind, dbQueryArgs, dbQueryProblem, isLiveOracleUrl, targetKindProblem } from "../tests/target-kind.ts";

let ok = 0;
let bad = 0;
function check(name: string, cond: boolean): void {
  if (cond) {
    ok++;
    console.log(`ok   - ${name}`);
  } else {
    bad++;
    console.log(`GAGAL - ${name}`);
  }
}
function throws(f: () => unknown, pattern: RegExp): boolean {
  try {
    f();
  } catch (e) {
    return pattern.test((e as Error).message);
  }
  return false;
}

// URL dinilai lebih dulu.
check("oracle.localhost:8020 oracle hidup", isLiveOracleUrl("http://oracle.localhost:8020"));
check("127.0.0.1:8020 oracle hidup", isLiveOracleUrl("http://127.0.0.1:8020/app"));
check("karat.localhost:8020 oracle hidup (port sama)", isLiveOracleUrl("http://karat.localhost:8020"));
check("URL tidak sah dianggap oracle hidup", isLiveOracleUrl("bukan url"));
check("OE 19701 bukan oracle hidup", !isLiveOracleUrl("http://oracle.localhost:19701"));
check("Karat 8021 bukan oracle hidup", !isLiveOracleUrl("http://karat.localhost:8021"));

// E2E_TARGET_KIND.
check("tanpa kind sah", targetKindProblem({}) === null);
check("kind oe tanpa ORACLE_URL ditolak", /tanpa ORACLE_URL/.test(targetKindProblem({ E2E_TARGET_KIND: "oe" }) ?? ""));
check(
  "kind oe ORACLE_URL kosong ditolak",
  /tanpa ORACLE_URL/.test(targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: "  " }) ?? ""),
);
check(
  "kind oe ORACLE_URL 8020 ditolak",
  /bukan port OE/.test(targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: "http://oracle.localhost:8020" }) ?? ""),
);
check(
  "kind oe ORACLE_URL 19699 ditolak",
  /bukan port OE/.test(targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: "http://oracle.localhost:19699" }) ?? ""),
);
check(
  "kind oe ORACLE_URL 20000 ditolak",
  /bukan port OE/.test(targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: "http://oracle.localhost:20000" }) ?? ""),
);
check(
  "kind oe ORACLE_URL tanpa port (80) ditolak",
  /bukan port OE/.test(targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: "http://oracle.localhost" }) ?? ""),
);
check(
  "kind oe ORACLE_URL bukan URL ditolak",
  /bukan URL/.test(targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: "bukan url" }) ?? ""),
);
check(
  "kind oe ORACLE_URL tanpa skema http ditolak",
  targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: "oracle.localhost:19701" }) !== null,
);
check(
  "kind oe TARGET=karat ditolak",
  /TARGET=oracle/.test(
    targetKindProblem({ E2E_TARGET_KIND: "oe", TARGET: "karat", ORACLE_URL: "http://oracle.localhost:19701" }) ?? "",
  ),
);
check("kind lain ditolak", /tidak dikenal/.test(targetKindProblem({ E2E_TARGET_KIND: "OE" }) ?? ""));
for (const port of [19700, 19790, 19861, 19999]) {
  check(
    `kind oe ORACLE_URL ${port} sah`,
    targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: `http://oracle.localhost:${port}` }) === null,
  );
}
check(
  "assertTargetKind melempar galat bertanda G1B-2",
  throws(() => assertTargetKind({ E2E_TARGET_KIND: "oe" }), /G1B-2.*tanpa ORACLE_URL/),
);

// dbQuery.
const db = "karat_m5s99";
check("SELECT sah", dbQueryProblem("select name from `tabUser` where name = 'x'", db) === null);
check("SELECT dengan ; di akhir sah", dbQueryProblem("SELECT 1;  ", db) === null);
check("alias tabel t.name sah", dbQueryProblem("select t.name from tabUser t", db) === null);
check("DB run sendiri ber-kualifikasi sah", dbQueryProblem(`select name from ${db}.tabUser`, db) === null);
check("bukan SELECT ditolak", dbQueryProblem("delete from tabUser", db) === "hanya SELECT");
check("multi-statement ditolak", /multi-statement/.test(dbQueryProblem("SELECT 1; DELETE FROM tabUser", db) ?? ""));
check("dua SELECT ditolak", /multi-statement/.test(dbQueryProblem("SELECT 'a'; SELECT 'b'", db) ?? ""));
check("INTO OUTFILE ditolak", /OUTFILE/.test(dbQueryProblem("select 1 into outfile '/tmp/x'", db) ?? ""));
check(
  "DB oracle ber-kualifikasi ditolak",
  /DB lain/.test(dbQueryProblem("select name from `_3e181f3821d6dfc2`.`tabUser`", db) ?? ""),
);
check(
  "information_schema ditolak",
  /DB lain/.test(dbQueryProblem("select schema_name from information_schema.SCHEMATA", db) ?? ""),
);
check("DB karat lain ditolak", /DB lain/.test(dbQueryProblem("select 1 from karat_dev.tabUser", db) ?? ""));
const args = dbQueryArgs(db, "select 1", { ORACLE_DB_PORT: "3320" });
check("argumen mariadb diawali --no-defaults", args[0] === "--no-defaults");
check("argumen mariadb sesi READ ONLY", args.includes("--init-command=SET SESSION TRANSACTION READ ONLY"));

// helpers.ts: `TARGET` dibaca saat modul dimuat, jadi setiap kasus berjalan di proses node anak dengan env-nya sendiri
// (impor e2e/tests/helpers.ts apa adanya, seperti probe verifikator G1B-2).
const helpersUrl = new URL("../tests/helpers.ts", import.meta.url).href;
function probe(env: Record<string, string>, expr: string): string {
  const base: Record<string, string> = {};
  for (const [k, v] of Object.entries(process.env)) {
    if (v !== undefined && !["TARGET", "ORACLE_URL", "KARAT_URL", "E2E_TARGET_KIND", "KARAT_ORACLE_WINDOW", "CI"].includes(k)) {
      base[k] = v;
    }
  }
  const code =
    `const h = await import(${JSON.stringify(helpersUrl)});` +
    `try { const r = (() => { ${expr} })(); console.log("HASIL " + JSON.stringify(r ?? null)); }` +
    ` catch (e) { console.log("GALAT " + e.message); }`;
  return execFileSync(process.execPath, ["--input-type=module", "-e", code], {
    env: { ...base, ...env },
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
}
const p1 = probe({ E2E_TARGET_KIND: "oe", CI: "1" }, "h.requireRestoredRun(); return 'lolos';");
check(`requireRestoredRun: kind oe tanpa ORACLE_URL gagal (G1B-2) [${p1}]`, /^GALAT .*tanpa ORACLE_URL/.test(p1));
const p2 = probe({ E2E_TARGET_KIND: "oe" }, "return h.isLiveOracle();");
check(`isLiveOracle: kind oe tanpa ORACLE_URL gagal [${p2}]`, /^GALAT .*tanpa ORACLE_URL/.test(p2));
const p3 = probe({ E2E_TARGET_KIND: "oe", ORACLE_URL: "http://oracle.localhost:19701", CI: "1" }, "h.requireRestoredRun(); return h.isLiveOracle();");
check(`requireRestoredRun dan isLiveOracle: OE 19701 lolos, bukan oracle hidup [${p3}]`, p3 === "HASIL false");
const p4 = probe({ CI: "1" }, "h.requireRestoredRun(); return 'lolos';");
check(`requireRestoredRun: oracle hidup CI=1 tanpa jendela gagal [${p4}]`, /^GALAT .*tanpa token jendela/.test(p4));
const p5 = probe({ TARGET: "karat", KARAT_URL: "http://karat.localhost:8020", CI: "1" }, "h.requireRestoredRun(); return 'lolos';");
check(`requireRestoredRun: TARGET=karat URL 8020 CI=1 gagal [${p5}]`, /^GALAT .*tanpa token jendela/.test(p5));
const p6 = probe({ TARGET: "karat", KARAT_URL: "http://karat.localhost:19301", CI: "1" }, "h.requireRestoredRun(); return h.isLiveOracle();");
check(`requireRestoredRun dan isLiveOracle: Karat pribadi lolos [${p6}]`, p6 === "HASIL false");
const p7 = probe({ TARGET: "karat", E2E_KARAT_DB: db }, "return h.dbQuery('SELECT 1; DELETE FROM tabUser');");
check(`dbQuery: multi-statement ditolak sebelum klien dipanggil [${p7}]`, /^GALAT dbQuery: multi-statement/.test(p7));
const p8 = probe({ TARGET: "oracle", E2E_TARGET_KIND: "oe", ORACLE_URL: "http://oracle.localhost:8020" }, "return h.isLiveOracle();");
check(`isLiveOracle: kind oe dengan URL 8020 gagal [${p8}]`, /^GALAT .*bukan port OE/.test(p8));

console.log(`target-kind-selftest: ${ok} lulus, ${bad} gagal`);
process.exit(bad === 0 ? 0 : 1);
