import { defineConfig } from "@playwright/test";

// The target is chosen through env: TARGET=oracle (default) or TARGET=karat.
// E2E always runs against the oracle too; a failure on the oracle means that the test is wrong.
// Two-process specs (KARAT_URL_B, the second Karat process) use requireSecondProcess() in tests/helpers.ts.
const targets: Record<string, string> = {
  // Must be the site name, not 127.0.0.1: socket.io rejects when Host != Origin (see oracle/compose.yaml).
  oracle: process.env.ORACLE_URL ?? "http://oracle.localhost:8020",
  karat: process.env.KARAT_URL ?? "http://karat.localhost:8021", // site karat.localhost of scripts/karat-env.sh
};
const target = process.env.TARGET ?? "oracle";

export default defineConfig({
  testDir: "tests",
  timeout: 60_000,
  // Serial: several specs log in as Administrator; parallel logins of the same user can give 500 on the oracle as well
  // as on Karat (MariaDB 1020 in update_user_metadata, docs/m1/handoff-wave1.md S2, gaps J1).
  workers: 1,
  // Oracle counter guard for TARGET=oracle outside CI (M4-D21 c); teardown = the function it returns.
  globalSetup: "./tests/global-setup.ts",
  // JSON report for the acceptance line of scripts/ci.sh (E2E_JSON_REPORT, docs/m5/plan.md S3); without the env: the
  // default reporter.
  reporter: process.env.E2E_JSON_REPORT
    ? [[process.env.CI ? "dot" : "list"], ["json", { outputFile: process.env.E2E_JSON_REPORT }]]
    : undefined,
  use: { baseURL: targets[target], trace: "retain-on-failure" },
  projects: [
    { name: "reach", testMatch: /reach\.spec\.ts/ },
    { name: "www", testMatch: /www-.*\.spec\.ts/ },
    // M4 specs tagged `@M4` (M4-D3): e2e/scripts/run-tagged.sh separates gated and report mode. Since M5 (S24,
    // requested by handoff-s09 and handoff-wave3 section 9 item 7) this project also holds `error-log.spec.ts`
    // (FR-JOB-2, file name from plan section 5.2), so that it is part of `make e2e`, `scripts/e2e-karat.sh` and CI
    // without a new project.
    { name: "desk", testMatch: /(desk-.*|error-log)\.spec\.ts/ },
    { name: "record-har", testMatch: /record-har\.spec\.ts/ },
    // `npm run gen-data` (e2e/scripts/gen-data.sh): expected data from the oracle into tests/data/.
    { name: "gen-data", testDir: "scripts", testMatch: /gen-data\.spec\.ts/ },
  ],
});
