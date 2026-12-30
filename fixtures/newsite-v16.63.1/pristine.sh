#!/usr/bin/env bash
# Fills the pristine DB for `site: fresh` scenarios (docs/difftest.md, M6-D11) from the same `bench new-site` dump as
# the source of the seed, `fixtures/doctor-v1/fresh.sql.gz`:
#
#   fixtures/newsite-v16.63.1/pristine.sh <db>
#
# Only creates a new DB. An existing DB is never dropped or changed: exit 0 if its comment is `newsite:<sha256 dump>`,
# otherwise exit 1, and the caller chooses another name or drops its DB itself. <db> must contain `fresh_pristine`, e.g.
# karat_citest_fresh_pristine. Use DIFFTEST_PRISTINE_DB=<db> DIFFTEST_SITE=fresh; login Administrator / admin.
# `harness.sh: ensure_pristine_db` is not for this: that function fills a DB from the snapshot with fixtures.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

db="${1:-}"
dump=fixtures/doctor-v1/fresh.sql.gz
_check_db_name "$db" || exit 2
case "$db" in
  karat_*fresh_pristine) ;;
  *) echo "pristine.sh: refusing '$db': name pattern karat_*fresh_pristine" >&2; exit 2 ;;
esac
mark="newsite:$(sha256sum "$dump" | cut -d' ' -f1)"
have="$(_mariadb_root -N -B -e "SELECT CONCAT('found ', SCHEMA_COMMENT) FROM information_schema.SCHEMATA
  WHERE SCHEMA_NAME = '$db'")"
case "$have" in
  "found $mark") ;;
  '')
    _mariadb_root -e "CREATE DATABASE \`$db\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
    import_dump "$db" "$dump"
    # The comment is written last: a DB from an interrupted import does not count as done.
    _mariadb_root -e "ALTER DATABASE \`$db\` COMMENT = '$mark';"
    ;;
  *)
    echo "pristine.sh: DB $db already exists and was not made from this $dump ('${have#found }'); not changed" >&2
    exit 1
    ;;
esac
echo "pristine DB of the fresh site $db ($mark)"
