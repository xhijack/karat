#!/usr/bin/env bash
# Dijalankan DI DALAM container REUSE_IMAGE oleh oracle/build.sh (mode workdir).
# apps/frappe, assets/, dan ~/.cache/yarn adalah bind-mount ke ORACLE_BUILD_DIR.
set -euxo pipefail
cd /home/frappe/frappe-bench
# Bind-mount dari disk tanpa kepemilikan Unix (mis. NTFS) tampak milik root; git (dipakai yarn
# untuk dependency git) menolak repo milik user lain. Hanya berlaku di container sekali-pakai ini.
git config --global --add safe.directory '*'
env/bin/pip install --quiet --no-cache-dir -e apps/frappe
printf 'frappe\n' > sites/apps.txt
# studio/frontend mengimpor socketio_port dari common_site_config.json saat build.
echo '{"socketio_port": 9000}' > sites/common_site_config.json
rm -rf sites/assets
ln -s /home/frappe/frappe-bench/assets sites/assets
(cd apps/frappe && yarn install --frozen-lockfile --non-interactive)
bench build --app frappe
test -f assets/assets.json
