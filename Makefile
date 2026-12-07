.PHONY: help upstream oracle-up oracle-down oracle-reset check test difftest e2e record-har serve ci ci-full hooks karat-env

# compose.yaml mewajibkan ORACLE_IMAGE; turunkan dari UPSTREAM.md untuk target selain oracle-up.
export ORACLE_IMAGE ?= $(shell oracle/image.sh 2>/dev/null)

help: ## Daftar target
	@grep -E '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-12s %s\n", $$1, $$2}'

upstream: ## Clone/patok upstream ke reference/ (TAG=v16.x.y opsional)
	scripts/fetch-upstream.sh $(TAG)

oracle-up: ## Siapkan oracle dari nol: image, compose, site oracle.localhost, snapshot
	oracle/up.sh

oracle-down: ## Hentikan oracle (data tetap)
	docker compose -f oracle/compose.yaml down

oracle-reset: ## Hapus oracle beserta volume-nya
	docker compose -f oracle/compose.yaml down -v

check: ## fmt, clippy, test
	cargo fmt --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace

test: ## Unit test
	cargo test --workspace

difftest: ## Jalankan skenario difftest terhadap oracle dan Karat
	cargo run -q -p karat-difftest -- scenarios

e2e/node_modules: e2e/package.json
	cd e2e && npm install && npx playwright install chromium
	touch $@

e2e: e2e/node_modules ## Playwright Desk (TARGET=oracle|karat)
	cd e2e && npx playwright test --project=desk

record-har: e2e/node_modules ## Rekam HAR Desk dari oracle lalu tulis docs/desk-contract.md
	cd e2e && TARGET=oracle npx playwright test --project=record-har
	python3 -I scripts/har-to-contract.py e2e/har/desk-flow.har docs/desk-contract.md

ci: ## CI lokal tahap cepat: rust + audit (ADR 0001)
	scripts/ci.sh

ci-full: ## CI lokal lengkap: + oracle-up, e2e oracle dan Karat
	scripts/ci.sh full

hooks: ## Pasang hook pre-push yang menjalankan make ci
	git config core.hooksPath scripts/git-hooks

karat-env: ## Siapkan var/ untuk Karat: aset Desk, DB karat_dev dari snapshot, config site (FORCE=1 ulang)
	scripts/karat-env.sh

serve: ## karat serve di 127.0.0.1:8021
	cargo run -q -p karat-cli -- serve
