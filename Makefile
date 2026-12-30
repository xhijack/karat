.PHONY: help upstream oracle-up oracle-down oracle-reset redis-up redis-down check test difftest difftest-self difftest-check e2e e2e-karat record-har serve ci ci-full ci-nightly hooks karat-env

# compose.yaml requires ORACLE_IMAGE; derive it from UPSTREAM.md for targets other than oracle-up.
export ORACLE_IMAGE ?= $(shell oracle/image.sh 2>/dev/null)

help: ## List of targets
	@grep -E '^[a-z0-9-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-15s %s\n", $$1, $$2}'

upstream: ## Clone/pin upstream into reference/ (TAG=v16.x.y optional)
	scripts/fetch-upstream.sh $(TAG)

oracle-up: ## Prepare the oracle from nothing: image, compose, site oracle.localhost, snapshot
	oracle/up.sh

oracle-down: ## Stop the oracle (the data stays)
	docker compose -f oracle/compose.yaml down

oracle-reset: ## Delete the oracle and its volumes
	docker compose -f oracle/compose.yaml down -v

redis-up: ## Start Karat's own Redis (container karat-redis, 127.0.0.1:6320, M2-D1). Idempotent
	docker compose -f scripts/redis/compose.yaml up -d --wait

redis-down: ## Stop Karat's own Redis (shared by all Karat instances on this server)
	docker compose -f scripts/redis/compose.yaml down

check: ## fmt, clippy, test
	cargo fmt --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace

test: ## Unit test
	cargo test --workspace

difftest: ## Difftest oracle vs Karat: restore the DBs, Karat on :8022, compare (ARGS=--only ...)
	scripts/difftest.sh $(ARGS)

difftest-self: ## Self-check: all scenarios with the oracle on both sides (ARGS=...)
	scripts/difftest.sh --self-check $(ARGS)

difftest-check: ## Validate the schema of the scenarios without a server
	cargo run -q -p karat-difftest -- --check

e2e/node_modules: e2e/package.json
	cd e2e && npm install && npx playwright install chromium
	touch $@

e2e: e2e/node_modules ## Playwright Desk against a running server (TARGET=oracle|karat; all specs are gated: e2e/scripts/run-tagged.sh)
	cd e2e && bash scripts/run-tagged.sh --project=reach --project=www --project=desk

e2e-karat: e2e/node_modules ## Restore karat_dev, start Karat on :8021, Playwright TARGET=karat
	scripts/e2e-karat.sh

record-har: e2e/node_modules ## Record the HAR of the Desk from the oracle, then write docs/desk-contract.md
	cd e2e && TARGET=oracle npx playwright test --project=record-har
	python3 -I scripts/har-to-contract.py e2e/har/desk-flow.har docs/desk-contract.md

ci: ## Fast stage of the local CI: rust + audit (ADR 0001)
	scripts/ci.sh

ci-full: ## Full local CI: + oracle-up, e2e oracle, difftest, e2e Karat
	scripts/ci.sh full

ci-nightly: ## Extra expensive checks on an OE (flake 3x, large property tests, migrate); manual, not gate evidence
	scripts/ci.sh nightly

hooks: ## Install the pre-push hook that runs make ci
	git config core.hooksPath scripts/git-hooks

karat-env: ## Prepare var/ for Karat: Desk assets, DB karat_dev from the snapshot, site config (FORCE=1 redoes it)
	scripts/karat-env.sh

serve: ## karat serve on 127.0.0.1:8021
	cargo run -q -p karat-cli -- serve

.PHONY: bench
bench: ## Bench NFR-2 oracle vs a Karat release build, release slot + heavy.sh (docs/bench.md; ARGS="--points all --mem m5", "--polite", "--dry-run")
	scripts/res-lock.sh run release --label bench -- scripts/heavy.sh scripts/bench.sh $(ARGS)
