// Summarizes the method records (JSON per line from helpers.ts recordMethods) into tests/data/oracle-methods.json
// for the G12 audit (docs/m4/plan.md S4). Deterministic: method, verb, status, user and spec are sorted; no time stamp.
// Usage: node scripts/aggregate-methods.mjs <records.jsonl> <output.json>
import { readFileSync, writeFileSync } from "node:fs";

const [input, output] = process.argv.slice(2);
if (!input || !output) {
  console.error("usage: node scripts/aggregate-methods.mjs <records.jsonl> <output.json>");
  process.exit(2);
}
const byMethod = new Map();
for (const line of readFileSync(input, "utf8").split("\n")) {
  if (line.trim() === "") continue;
  const r = JSON.parse(line);
  const m = byMethod.get(r.method) ?? { verbs: new Set(), statuses: new Set(), users: new Set(), specs: new Set() };
  m.verbs.add(r.verb);
  m.statuses.add(r.status);
  m.users.add(r.user);
  if (r.spec) m.specs.add(r.spec);
  byMethod.set(r.method, m);
}
const sorted = (s) => [...s].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
const methods = sorted(byMethod.keys()).map((method) => {
  const m = byMethod.get(method);
  return {
    method,
    verbs: sorted(m.verbs),
    statuses: sorted(m.statuses),
    users: sorted(m.users),
    specs: sorted(m.specs),
  };
});
writeFileSync(
  output,
  `${JSON.stringify(
    {
      source: "oracle, page.on(response) /api/method/* all @M4 specs (e2e/tests/helpers.ts recordMethods)",
      count: methods.length,
      methods,
    },
    null,
    2,
  )}\n`,
);
console.log(`${methods.length} methods -> ${output}`);
