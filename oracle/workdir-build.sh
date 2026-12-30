#!/usr/bin/env bash
# Run INSIDE the REUSE_IMAGE container by oracle/build.sh (mode workdir).
# apps/frappe, assets/ and ~/.cache/yarn are bind mounts to ORACLE_BUILD_DIR.
set -euxo pipefail
cd /home/frappe/frappe-bench
# A bind mount from a disk without Unix ownership (e.g. NTFS) looks owned by root; git (which yarn uses
# for git dependencies) refuses a repo owned by another user. Only applies in this throw-away container.
git config --global --add safe.directory '*'
env/bin/pip install --quiet --no-cache-dir -e apps/frappe
printf 'frappe\n' > sites/apps.txt
# studio/frontend imports socketio_port from common_site_config.json during the build.
echo '{"socketio_port": 9000}' > sites/common_site_config.json
rm -rf sites/assets
ln -s /home/frappe/frappe-bench/assets sites/assets
(cd apps/frappe && yarn install --frozen-lockfile --non-interactive)
bench build --app frappe
test -f assets/assets.json
