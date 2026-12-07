import { defineConfig } from "@playwright/test";

// Target dipilih lewat env: TARGET=oracle (default) atau TARGET=karat.
// E2E selalu dijalankan juga terhadap oracle; gagal di oracle berarti tesnya yang salah.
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
  use: { baseURL: targets[target], trace: "retain-on-failure" },
  projects: [
    { name: "reach", testMatch: /reach\.spec\.ts/ },
    { name: "www", testMatch: /www-.*\.spec\.ts/ },
    { name: "desk", testMatch: /desk-.*\.spec\.ts/ },
    { name: "record-har", testMatch: /record-har\.spec\.ts/ },
  ],
});
