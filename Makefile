.PHONY: help upstream oracle-up oracle-down oracle-reset redis-up redis-down check test difftest difftest-self difftest-check e2e e2e-karat record-har serve ci ci-full hooks karat-env

# compose.yaml mewajibkan ORACLE_IMAGE; turunkan dari UPSTREAM.md untuk target selain oracle-up.
export ORACLE_IMAGE ?= $(shell oracle/image.sh 2>/dev/null)

help: ## Daftar target
	@grep -E '^[a-z0-9-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-15s %s\n", $$1, $$2}'

upstream: ## Clone/patok upstream ke reference/ (TAG=v16.x.y opsional)
	scripts/fetch-upstream.sh $(TAG)

oracle-up: ## Siapkan oracle dari nol: image, compose, site oracle.localhost, snapshot
	oracle/up.sh

oracle-down: ## Hentikan oracle (data tetap)
	docker compose -f oracle/compose.yaml down

oracle-reset: ## Hapus oracle beserta volume-nya
	docker compose -f oracle/compose.yaml down -v

redis-up: ## Nyalakan Redis milik Karat (container karat-redis, 127.0.0.1:6320, M2-D1). Idempoten
	docker compose -f scripts/redis/compose.yaml up -d --wait

redis-down: ## Hentikan Redis milik Karat (dipakai bersama semua instans Karat di server ini)
	docker compose -f scripts/redis/compose.yaml down

check: ## fmt, clippy, test
	cargo fmt --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace

test: ## Unit test
	cargo test --workspace

difftest: ## Difftest oracle vs Karat: pulihkan DB, Karat di :8022, bandingkan (ARGS=--only ...)
	scripts/difftest.sh $(ARGS)

difftest-self: ## Self-check: semua skenario terhadap oracle di kedua sisi (ARGS=...)
	scripts/difftest.sh --self-check $(ARGS)

difftest-check: ## Validasi skema skenario tanpa server
	cargo run -q -p karat-difftest -- --check

e2e/node_modules: e2e/package.json
	cd e2e && npm install && npx playwright install chromium
	touch $@

e2e: e2e/node_modules ## Playwright Desk terhadap server yang sudah jalan (TARGET=oracle|karat; @M5 TARGET=karat laporan s/d gerbang M5: e2e/scripts/run-tagged.sh)
	cd e2e && bash scripts/run-tagged.sh --project=reach --project=www --project=desk

e2e-karat: e2e/node_modules ## Pulihkan karat_dev, nyalakan Karat :8021, Playwright TARGET=karat
	scripts/e2e-karat.sh

record-har: e2e/node_modules ## Rekam HAR Desk dari oracle lalu tulis docs/desk-contract.md
	cd e2e && TARGET=oracle npx playwright test --project=record-har
	python3 -I scripts/har-to-contract.py e2e/har/desk-flow.har docs/desk-contract.md

ci: ## CI lokal tahap cepat: rust + audit (ADR 0001)
	scripts/ci.sh

ci-full: ## CI lokal lengkap: + oracle-up, e2e oracle, difftest, e2e Karat
	scripts/ci.sh full

hooks: ## Pasang hook pre-push yang menjalankan make ci
	git config core.hooksPath scripts/git-hooks

karat-env: ## Siapkan var/ untuk Karat: aset Desk, DB karat_dev dari snapshot, config site (FORCE=1 ulang)
	scripts/karat-env.sh

serve: ## karat serve di 127.0.0.1:8021
	cargo run -q -p karat-cli -- serve

.PHONY: bench
bench: ## Bench NFR-2 oracle vs Karat release, slot release + heavy.sh (docs/bench.md; ARGS="--points all --mem m5", "--polite", "--dry-run")
	scripts/res-lock.sh run release --label bench -- scripts/heavy.sh scripts/bench.sh $(ARGS)
