# Karat

Karat is a reimplementation of the [Frappe Framework](https://github.com/frappe/frappe) v16 server in Rust.
The goal is to stay compatible with three things:

- the database schema of existing Frappe sites;
- the HTTP API;
- the unmodified Frappe Desk frontend.

Karat is not affiliated with, endorsed by, or supported by Frappe Technologies. "Frappe" and "ERPNext" are names
of their respective owners.

## Status

Karat is early-stage and not production-ready. Development follows milestones defined in [SPEC.md](SPEC.md):

| Milestone | Scope | Status |
| --- | --- | --- |
| M0 | Foundation, oracle, harness | done |
| M1 | Thin slice up to Desk (Gate 1) | done |
| M2 | Complete reads | done |
| M3 | Complete writes | done |
| M4 | Desk for regular users (Gate 2) | done ([report](docs/m4/report.md)) |
| M5 | Customization and collaboration | in progress ([plan](docs/m5/plan.md)) |
| M6 | Standalone without the oracle | planned |
| M7 | Hardening | planned |

Compatibility is checked by differential testing: every scenario under `scenarios/` runs against a real Frappe
v16.63.1 instance (the "oracle") and against Karat, and the responses and database changes are compared. Known,
intentional differences are listed in [docs/deviations.md](docs/deviations.md). Placeholder code paths are tracked in
[docs/stubs.md](docs/stubs.md).

Project documentation, including the specification, decisions, and research notes, is written in Indonesian.

## Building

```sh
make check   # rustfmt, clippy -D warnings, tests
make serve   # karat serve on 127.0.0.1:8021
```

The full CI (`make ci-full`) needs the oracle (`make oracle-up`) and local MariaDB and Redis. See [CLAUDE.md](CLAUDE.md)
for the commands and their environment.

## License

Karat is licensed under the [MIT License](LICENSE). Third-party notices, including the Frappe Framework MIT license,
are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
