# Probe image of M6 acceptance 1 (docs/m6/plan.md 2.1 item 1): MariaDB and Redis, without Python and Node. `karat` and
# `karat-difftest` are not in it; scripts/m6-acceptance1.sh mounts both read-only.
# Both base images are the same as in oracle/compose.yaml, and the build uses no network.
FROM redis:7.2 AS redis

FROM mariadb:11.8
COPY --from=redis /usr/local/bin/redis-server /usr/local/bin/redis-server
RUN set -eu; for b in python python3 node nodejs; do \
      if command -v "$b"; then echo "the probe image must not contain $b" >&2; exit 1; fi; \
    done; redis-server --version
# Decoys: active only if /tripwire is in PATH (scripts/probe/run.sh).
COPY tripwire.sh /tripwire/python
COPY tripwire.sh /tripwire/python3
COPY tripwire.sh /tripwire/node
COPY tripwire.sh /tripwire/nodejs
