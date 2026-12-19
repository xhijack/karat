import { defineConfig } from "@playwright/test";

// Target dipilih lewat env: TARGET=oracle (default) atau TARGET=karat.
// E2E selalu dijalankan juga terhadap oracle; gagal di oracle berarti tesnya yang salah.
// Spec dua proses (KARAT_URL_B, proses Karat kedua) memakai requireSecondProcess() di tests/helpers.ts.
const targets: Record<string, string> = {
  // Harus nama site, bukan 127.0.0.1: socket.io menolak bila Host != Origin (lihat oracle/compose.yaml).
  oracle: process.env.ORACLE_URL ?? "http://oracle.localhost:8020",
  karat: process.env.KARAT_URL ?? "http://karat.localhost:8021", // site karat.localhost dari scripts/karat-env.sh
};
const target = process.env.TARGET ?? "oracle";

export default defineConfig({
  testDir: "tests",
  timeout: 60_000,
  // Serial: beberapa spec login sebagai Administrator; login paralel user yang sama bisa 500 di oracle maupun
  // Karat (MariaDB 1020 di update_user_metadata, docs/m1/handoff-wave1.md S2, gaps J1).
  workers: 1,
  // Penjaga counter oracle untuk TARGET=oracle di luar CI (M4-D21 c); teardown = fungsi yang dikembalikannya.
  globalSetup: "./tests/global-setup.ts",
  // Laporan JSON untuk baris acceptance scripts/ci.sh (E2E_JSON_REPORT, docs/m5/plan.md S3); tanpa env: reporter bawaan.
  reporter: process.env.E2E_JSON_REPORT
    ? [[process.env.CI ? "dot" : "list"], ["json", { outputFile: process.env.E2E_JSON_REPORT }]]
    : undefined,
  use: { baseURL: targets[target], trace: "retain-on-failure" },
  projects: [
    { name: "reach", testMatch: /reach\.spec\.ts/ },
    { name: "www", testMatch: /www-.*\.spec\.ts/ },
    // Spec M4 bertag `@M4` (M4-D3): e2e/scripts/run-tagged.sh memisah bergerbang dan mode laporan. Sejak M5 (S24,
    // permintaan handoff-s09 dan handoff-wave3 bagian 9 butir 7) proyek ini juga memuat `error-log.spec.ts` (FR-JOB-2,
    // nama berkas dari plan bagian 5.2), supaya ikut `make e2e`, `scripts/e2e-karat.sh`, dan CI tanpa proyek baru.
    { name: "desk", testMatch: /(desk-.*|error-log)\.spec\.ts/ },
    { name: "record-har", testMatch: /record-har\.spec\.ts/ },
    // `npm run gen-data` (e2e/scripts/gen-data.sh): data ekspektasi dari oracle ke tests/data/.
    { name: "gen-data", testDir: "scripts", testMatch: /gen-data\.spec\.ts/ },
  ],
});
