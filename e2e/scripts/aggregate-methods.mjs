// Ringkas rekaman method (JSON per baris dari helpers.ts recordMethods) menjadi tests/data/oracle-methods.json
// untuk audit G12 (docs/m4/plan.md S4). Deterministik: method, verb, status, user, dan spec diurutkan; tanpa stempel.
// Pakai: node scripts/aggregate-methods.mjs <rekaman.jsonl> <keluaran.json>
import { readFileSync, writeFileSync } from "node:fs";

const [input, output] = process.argv.slice(2);
if (!input || !output) {
  console.error("pakai: node scripts/aggregate-methods.mjs <rekaman.jsonl> <keluaran.json>");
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
      source: "oracle, page.on(response) /api/method/* semua spec @M4 (e2e/tests/helpers.ts recordMethods)",
      count: methods.length,
      methods,
    },
    null,
    2,
  )}\n`,
);
console.log(`${methods.length} method -> ${output}`);
