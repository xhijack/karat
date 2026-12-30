// Self-test of the E2E target guard (review G1 G1B-2, G1B-4; K-M5-20): `node e2e/scripts/target-kind-selftest.ts` (node
// >= 22.18, TypeScript types are stripped). Tests e2e/tests/target-kind.ts and, by importing e2e/tests/helpers.ts,
// `isLiveOracle`/`requireRestoredRun` with a process env that changes per case. No network, no DB.
import { execFileSync } from "node:child_process";
import {
  assertTargetKind,
  dbQueryArgs,
  dbQueryProblem,
  describeOePorts,
  isLiveOracleUrl,
  isOePort,
  OE_HTTP_PORTS,
  OE_SOCKETIO_PORTS,
  targetKindProblem,
} from "../tests/target-kind.ts";

let ok = 0;
let bad = 0;
function check(name: string, cond: boolean): void {
  if (cond) {
    ok++;
    console.log(`ok   - ${name}`);
  } else {
    bad++;
    console.log(`FAILED - ${name}`);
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

// The URL is judged first.
check("oracle.localhost:8020 is the live oracle", isLiveOracleUrl("http://oracle.localhost:8020"));
check("127.0.0.1:8020 is the live oracle", isLiveOracleUrl("http://127.0.0.1:8020/app"));
check("karat.localhost:8020 is the live oracle (same port)", isLiveOracleUrl("http://karat.localhost:8020"));
check("an invalid URL counts as the live oracle", isLiveOracleUrl("not a url"));
check("OE 20701 is not the live oracle", !isLiveOracleUrl("http://oracle.localhost:20701"));
check("Karat 8021 is not the live oracle", !isLiveOracleUrl("http://karat.localhost:8021"));

// E2E_TARGET_KIND.
check("no kind is valid", targetKindProblem({}) === null);
check(
  "kind oe without ORACLE_URL is rejected",
  /without ORACLE_URL/.test(targetKindProblem({ E2E_TARGET_KIND: "oe" }) ?? ""),
);
check(
  "kind oe with an empty ORACLE_URL is rejected",
  /without ORACLE_URL/.test(targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: "  " }) ?? ""),
);
check(
  "kind oe ORACLE_URL 8020 is rejected",
  /not an OE port/.test(targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: "http://oracle.localhost:8020" }) ?? ""),
);
// M6-D6: ports forbidden for OE (live oracle and old Karat, host Redis, Karat 203NN/204NN, Karat's CI, OE of M5).
const FORBIDDEN_PORTS = [
  6320, 6379, 6380, 8020, 8021, 8022, 8023, 8024, 8025, 11000, 13000, 16398, 19701, 20083, 20084, 20090, 20094, 20241,
  20303, 20399, 20403, 20499, 20699, 21000,
];
for (const port of [...FORBIDDEN_PORTS, 20081, 20082, 20096, 20097, 20800, 20900]) {
  check(
    `kind oe ORACLE_URL ${port} is rejected`,
    /not an OE port 20700-20799, 20080, 20095 /.test(
      targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: `http://oracle.localhost:${port}` }) ?? "",
    ),
  );
}
for (const host of ["10.0.0.5", "oracle.example.com", "oracle.localhost.example.com", "127.0.0.1@example.com"]) {
  check(
    `kind oe ORACLE_URL host ${host} is rejected`,
    /not a local host/.test(targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: `http://${host}:20703` }) ?? ""),
  );
}
check(
  "OE socket.io ports: 209NN, 20082, 20097 are valid",
  [20900, 20903, 20951, 20961, 20999, 20082, 20097].every((p) => isOePort(OE_SOCKETIO_PORTS, p)),
);
check(
  "OE socket.io ports: other ports are rejected",
  [...FORBIDDEN_PORTS, 20080, 20081, 20095, 20096, 20703, 20899].every((p) => !isOePort(OE_SOCKETIO_PORTS, p)),
);
check("OE HTTP port table", describeOePorts(OE_HTTP_PORTS) === "20700-20799, 20080, 20095");
check("a port that is not a number is rejected", !isOePort(OE_HTTP_PORTS, Number("20703x")));
check(
  "kind oe ORACLE_URL without a port (80) is rejected",
  /not an OE port/.test(targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: "http://oracle.localhost" }) ?? ""),
);
check(
  "kind oe ORACLE_URL that is not a URL is rejected",
  /is not a URL/.test(targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: "not a url" }) ?? ""),
);
check(
  "kind oe ORACLE_URL without an http scheme is rejected",
  targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: "oracle.localhost:20701" }) !== null,
);
check(
  "kind oe TARGET=karat is rejected",
  /TARGET=oracle/.test(
    targetKindProblem({ E2E_TARGET_KIND: "oe", TARGET: "karat", ORACLE_URL: "http://oracle.localhost:20701" }) ?? "",
  ),
);
check("another kind is rejected", /unknown/.test(targetKindProblem({ E2E_TARGET_KIND: "OE" }) ?? ""));
for (const port of [20700, 20751, 20761, 20799, 20080, 20095]) {
  check(
    `kind oe ORACLE_URL ${port} is valid`,
    targetKindProblem({ E2E_TARGET_KIND: "oe", ORACLE_URL: `http://oracle.localhost:${port}` }) === null,
  );
}
check(
  "assertTargetKind throws an error marked G1B-2",
  throws(() => assertTargetKind({ E2E_TARGET_KIND: "oe" }), /G1B-2.*without ORACLE_URL/),
);

// dbQuery.
const db = "karat_m6s99";
check("SELECT is valid", dbQueryProblem("select name from `tabUser` where name = 'x'", db) === null);
check("SELECT with ; at the end is valid", dbQueryProblem("SELECT 1;  ", db) === null);
check("table alias t.name is valid", dbQueryProblem("select t.name from tabUser t", db) === null);
check("qualification with the run's own DB is valid", dbQueryProblem(`select name from ${db}.tabUser`, db) === null);
check("anything but SELECT is rejected", dbQueryProblem("delete from tabUser", db) === "SELECT only");
check("multi-statement is rejected", /multi-statement/.test(dbQueryProblem("SELECT 1; DELETE FROM tabUser", db) ?? ""));
check("two SELECTs are rejected", /multi-statement/.test(dbQueryProblem("SELECT 'a'; SELECT 'b'", db) ?? ""));
check("INTO OUTFILE is rejected", /OUTFILE/.test(dbQueryProblem("select 1 into outfile '/tmp/x'", db) ?? ""));
check(
  "qualification with the oracle DB is rejected",
  /another DB/.test(dbQueryProblem("select name from `_3e181f3821d6dfc2`.`tabUser`", db) ?? ""),
);
check(
  "information_schema is rejected",
  /another DB/.test(dbQueryProblem("select schema_name from information_schema.SCHEMATA", db) ?? ""),
);
check("another karat DB is rejected", /another DB/.test(dbQueryProblem("select 1 from karat_dev.tabUser", db) ?? ""));
const args = dbQueryArgs(db, "select 1", { ORACLE_DB_PORT: "3320" });
check("the mariadb arguments start with --no-defaults", args[0] === "--no-defaults");
check(
  "the mariadb arguments set a READ ONLY session",
  args.includes("--init-command=SET SESSION TRANSACTION READ ONLY"),
);

// helpers.ts: `TARGET` is read when the module loads, so each case runs in a child node process with its own env
// (imports e2e/tests/helpers.ts as it is, like the probe of the G1B-2 verifier).
const helpersUrl = new URL("../tests/helpers.ts", import.meta.url).href;
function probe(env: Record<string, string>, expr: string): string {
  const base: Record<string, string> = {};
  for (const [k, v] of Object.entries(process.env)) {
    if (v !== undefined && !["TARGET", "ORACLE_URL", "KARAT_URL", "E2E_TARGET_KIND", "KARAT_ORACLE_WINDOW", "CI", "E2E_OE_SOCKETIO_PORT"].includes(k)) {
      base[k] = v;
    }
  }
  const code =
    `const h = await import(${JSON.stringify(helpersUrl)});` +
    `try { const r = (() => { ${expr} })(); console.log("RESULT " + JSON.stringify(r ?? null)); }` +
    ` catch (e) { console.log("ERROR " + e.message); }`;
  return execFileSync(process.execPath, ["--input-type=module", "-e", code], {
    env: { ...base, ...env },
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
}
const p1 = probe({ E2E_TARGET_KIND: "oe", CI: "1" }, "h.requireRestoredRun(); return 'passed';");
check(`requireRestoredRun: kind oe without ORACLE_URL fails (G1B-2) [${p1}]`, /^ERROR .*without ORACLE_URL/.test(p1));
const p2 = probe({ E2E_TARGET_KIND: "oe" }, "return h.isLiveOracle();");
check(`isLiveOracle: kind oe without ORACLE_URL fails [${p2}]`, /^ERROR .*without ORACLE_URL/.test(p2));
const p3 = probe({ E2E_TARGET_KIND: "oe", ORACLE_URL: "http://oracle.localhost:20701", CI: "1" }, "h.requireRestoredRun(); return h.isLiveOracle();");
check(`requireRestoredRun and isLiveOracle: OE 20701 passes, is not the live oracle [${p3}]`, p3 === "RESULT false");
const p4 = probe({ CI: "1" }, "h.requireRestoredRun(); return 'passed';");
check(
  `requireRestoredRun: live oracle with CI=1 without a window fails [${p4}]`,
  /^ERROR .*without an active oracle window token/.test(p4),
);
const p5 = probe({ TARGET: "karat", KARAT_URL: "http://karat.localhost:8020", CI: "1" }, "h.requireRestoredRun(); return 'passed';");
check(
  `requireRestoredRun: TARGET=karat URL 8020 CI=1 fails [${p5}]`,
  /^ERROR .*without an active oracle window token/.test(p5),
);
const p6 = probe({ TARGET: "karat", KARAT_URL: "http://karat.localhost:20301", CI: "1" }, "h.requireRestoredRun(); return h.isLiveOracle();");
check(`requireRestoredRun and isLiveOracle: a private Karat passes [${p6}]`, p6 === "RESULT false");
const p7 = probe({ TARGET: "karat", E2E_KARAT_DB: db }, "return h.dbQuery('SELECT 1; DELETE FROM tabUser');");
check(
  `dbQuery: multi-statement is rejected before the client is called [${p7}]`,
  /^ERROR dbQuery: multi-statement/.test(p7),
);
const p8 = probe({ TARGET: "oracle", E2E_TARGET_KIND: "oe", ORACLE_URL: "http://oracle.localhost:8020" }, "return h.isLiveOracle();");
check(`isLiveOracle: kind oe with URL 8020 fails [${p8}]`, /^ERROR .*not an OE port/.test(p8));
// oeSocketIoPort (M6-D6): only the OE socket.io port; the M5 OE ports 199NN, Karat 203NN/204NN and 8020-8025 are
// rejected.
const p9 = probe(
  { E2E_TARGET_KIND: "oe", ORACLE_URL: "http://oracle.localhost:20701" },
  `const attempt = (p, kind = "oe") => {
     try { return h.oeSocketIoPort({ E2E_OE_SOCKETIO_PORT: p, E2E_TARGET_KIND: kind }) ?? "empty"; }
     catch (e) { return /not an OE socket.io port 20900-20999, 20082, 20097 /.test(e.message) ? "port" : /only for E2E_TARGET_KIND=oe/.test(e.message) ? "kind" : e.message; }
   };
   return {
     valid: ["20900", "20903", "20951", "20961", "20999", "20082", "20097"].map((p) => attempt(p)),
     rejected: ["19900", "19903", "19999", "20303", "20403", "8020", "8021", "8022", "8023", "8024", "8025", "16398",
       "20703", "20803", "20081", "20096", "20899", "21000", "20903x", "0x51a7", "2.0903e4", "209030"].map((p) => attempt(p)),
     other: [attempt(""), attempt("  "), attempt("20903", "live"), attempt("20903", "")],
   };`,
);
const r9 = JSON.parse(p9.replace(/^RESULT /, "")) as { valid: string[]; rejected: string[]; other: string[] };
check(
  `oeSocketIoPort: valid OE socket.io ports [${r9.valid.join(" ")}]`,
  r9.valid.join() === "20900,20903,20951,20961,20999,20082,20097",
);
check(
  `oeSocketIoPort: 22 other ports are rejected [${r9.rejected.join(" ")}]`,
  r9.rejected.length === 22 && r9.rejected.every((x) => x === "port"),
);
check(
  `oeSocketIoPort: empty and a kind other than oe [${r9.other.join(" ")}]`,
  r9.other.join() === "empty,empty,kind,kind",
);

console.log(`target-kind-selftest: ${ok} passed, ${bad} failed`);
process.exit(bad === 0 ? 0 : 1);
