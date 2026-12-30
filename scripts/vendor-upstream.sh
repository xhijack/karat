#!/usr/bin/env bash
# Upstream data for the crate karat-upstream (U3, M6-D8, K-M6-8; contract in docs/m6/interfaces.md section 1).
#
#   scripts/vendor-upstream.sh                      # rewrite crates/karat-upstream/data/ from reference/frappe
#   scripts/vendor-upstream.sh --check              # vendored data = manifest = reference/frappe (writes nothing)
#   scripts/vendor-upstream.sh --list               # print the list of vendored files
#   scripts/vendor-upstream.sh --desk-bundle <sites/assets> <output>
#                                                   # KARAT_DESK_BUNDLE artifact (S5 prototype; final provenance S17)
#
# The only source is the checkout pinned by UPSTREAM.md (tag and commit are checked, the working tree must be clean).
# File content is never changed: the upstream `migration_hash` = md5 of the file
# (frappe/modules/import_file.py:calculate_hash).
#
# Content = the static list (extensions STATIC_EXT outside public/, node_modules/, tests/, __pycache__/) joined with
# EXTRA (paths from the `AppFiles` read trace that the extensions do not catch, and public/ files that the server reads,
# K-M6-8), minus EXCLUDE (files whose header names a license other than Frappe's MIT). A new file with a marker of
# another license fails this script until a decision is made: add it to EXCLUDE, or to LICENSE_OK with the reason.
set -euo pipefail
cd "$(dirname "$0")/.."

SRC=reference/frappe
DATA=crates/karat-upstream/data
STATIC_EXT='json|txt|csv|html|sql|md|py|js|css|xml'

EXTRA=(
  # public/ files that the server reads at runtime (K-M6-8): the `doctype_js` hook of Web Page and Website Settings
  # (frappe/hooks.py), and the icon names for `desktop_icon_urls` (frappe/boot.py:get_desktop_icon_urls).
  "frappe/public/js/frappe/utils/web_template.js"
  "frappe/public/icons/desktop_icons/subtle/automation.svg"
  "frappe/public/icons/desktop_icons/subtle/build.svg"
  "frappe/public/icons/desktop_icons/subtle/data.svg"
  "frappe/public/icons/desktop_icons/subtle/email.svg"
  "frappe/public/icons/desktop_icons/subtle/integrations.svg"
  "frappe/public/icons/desktop_icons/subtle/performance.svg"
  "frappe/public/icons/desktop_icons/subtle/printing.svg"
  "frappe/public/icons/desktop_icons/subtle/system.svg"
  "frappe/public/icons/desktop_icons/subtle/users.svg"
  "frappe/public/icons/desktop_icons/subtle/website.svg"
  "frappe/public/icons/desktop_icons/solid/automation.svg"
  "frappe/public/icons/desktop_icons/solid/build.svg"
  "frappe/public/icons/desktop_icons/solid/data.svg"
  "frappe/public/icons/desktop_icons/solid/email.svg"
  "frappe/public/icons/desktop_icons/solid/integrations.svg"
  "frappe/public/icons/desktop_icons/solid/printing.svg"
  "frappe/public/icons/desktop_icons/solid/system.svg"
  "frappe/public/icons/desktop_icons/solid/users.svg"
  "frappe/public/icons/desktop_icons/solid/website.svg"
)

EXCLUDE=(
  # GPL/AGPL texts (license templates of DocType Package, `package.py:get_license_text`); not read by Karat.
  "frappe/core/doctype/package/licenses/GNU Affero General Public License.md"
  "frappe/core/doctype/package/licenses/GNU General Public License.md"
  # Header "License: GNU General Public License v3" in a repo with the MIT license (K-M6-11). Without `--apps`: only the
  # existence of the SMS Log controller module is known, and `__calendar_js` of ToDo is missing (DEV-77).
  "frappe/core/doctype/sms_log/sms_log.py"
  "frappe/desk/doctype/todo/todo_calendar.js"
  # Third-party derivatives (Zope Public License 2.1; Babel, BSD); not read by Karat.
  "frappe/utils/inplacevar.py"
  "frappe/gettext/extractors/javascript.py"
)

# License markers that are not the license of the file itself.
LICENSE_OK=(
  "frappe/core/doctype/package/package.json"      # Select options "License Type"
  "frappe/core/doctype/package/package.py"        # names of license templates
  "frappe/geo/country_info.json"                  # currency code BSD (Bahamas)
  "frappe/utils/boilerplate.py"                   # license choices of a new app
  "frappe/utils/sbom/licenses.py"                 # mapping of license names
  "frappe/utils/sbom/vendored_libraries.json"     # license inventory of public/js/lib
)
LICENSE_RE='GNU (Affero |Lesser )?General Public|\b[AL]?GPL|Mozilla Public|Zope Public|Apache (Software )?License|\bBSD\b|Creative Commons|CC-BY|SIL Open'

die() { echo "vendor-upstream: $*" >&2; exit 1; }

pinned() { sed -n 's/^| frappe | `\([^`]*\)` | `\([0-9a-f]*\)` |$/\1 \2/p' UPSTREAM.md; }

check_source() {
  local tag sha
  read -r tag sha < <(pinned) || die "UPSTREAM.md has no frappe line"
  [ -d "$SRC/.git" ] || die "$SRC does not exist (scripts/fetch-upstream.sh $tag)"
  [ "$(git -C "$SRC" rev-parse HEAD)" = "$sha" ] || die "$SRC is not at $tag ($sha)"
  [ -z "$(git -C "$SRC" status --porcelain --untracked-files=no)" ] || die "$SRC has local changes"
  TAG=$tag SHA=$sha TIME=$(git -C "$SRC" log -1 --format=%ct)
}

# Paths relative to $SRC, one per line, sorted by bytes.
list_files() {
  local f
  {
    git -C "$SRC" ls-files -- frappe | grep -E "\.($STATIC_EXT)$" |
      grep -v '^frappe/public/' | grep -vE '(^|/)(node_modules|tests|__pycache__)/'
    printf '%s\n' "${EXTRA[@]}"
  } | sed '/^$/d' | LC_ALL=C sort -u |
    grep -vxF -f <(printf '%s\n' "${EXCLUDE[@]}")
  for f in "${EXCLUDE[@]}" "${EXTRA[@]}" "${LICENSE_OK[@]}"; do
    [ -f "$SRC/$f" ] || die "the list names a file that does not exist: $f"
  done
}

check_licenses() { # $1 = list file
  local found
  found=$(tr '\n' '\0' <"$1" | (cd "$SRC" && xargs -0 grep -lIE "$LICENSE_RE") |
    grep -vxF -f <(printf '%s\n' "${LICENSE_OK[@]}") || true)
  [ -z "$found" ] || die "license markers other than MIT, decide first (EXCLUDE or LICENSE_OK):
$found"
}

manifest() { # $1 = root that contains frappe/, $2 = list; manifest paths are relative to the package frappe/
  tr '\n' '\0' <"$2" | (cd "$1" && xargs -0 sha256sum) | sed 's/^\([0-9a-f]*\)  frappe\//\1  /'
}

desk_bundle() {
  local from=$1 out=$2 path sources=()
  [ -f "$from/assets.json" ] || die "$from/assets.json does not exist (not the result of bench build)"
  [ ! -e "$out" ] || die "$out already exists"
  # `<app>/node_modules` in a bench contains all npm packages of the app (±390 for frappe). Only the DEV-39 allow list
  # is taken.
  while read -r path; do sources+=("$from/frappe/node_modules/./$path"); done < <(
    sed -n '/^node_modules_paths=(/,/^)/{//!p}' scripts/karat-env.sh | xargs -n 1)
  [ "${#sources[@]}" -gt 0 ] || die "the list node_modules_paths was not found in scripts/karat-env.sh"
  mkdir -p "$out/assets/frappe/node_modules"
  # The symlink app -> public/ is followed (nginx `disable_symlinks off`); source maps are not served to users.
  rsync -aL --exclude='*.map' --exclude='/*/node_modules' "$from/" "$out/assets/"
  rsync -aLR --exclude='*.map' "${sources[@]}" "$out/assets/frappe/node_modules/"
  (cd "$out/assets" && find . -type f -printf '%P\n' | LC_ALL=C sort >"../files.tmp" &&
    tr '\n' '\0' <../files.tmp | xargs -0 sha256sum >../MANIFEST.sha256 &&
    tr '\n' '\0' <../files.tmp | xargs -0 stat -L --format='%Y  %n' >../MTIMES && rm ../files.tmp)
  echo "bundle: $(wc -l <"$out/MANIFEST.sha256") files," \
    "$(find "$out/assets" -type f -printf '%s\n' | paste -sd+ | bc) bytes in $out"
}

case "${1:-}" in
  --desk-bundle)
    [ $# -eq 3 ] || die "usage: --desk-bundle <sites/assets> <output>"
    desk_bundle "$2" "$3"
    exit 0
    ;;
  "" | --check | --list) ;;
  *) die "unknown argument: $1" ;;
esac

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
check_source
list_files >"$TMP/list"
if [ "${1:-}" = --list ]; then
  cat "$TMP/list"
  exit 0
fi
check_licenses "$TMP/list"
printf 'tag=%s\ncommit=%s\ncommit_time=%s\n' "$TAG" "$SHA" "$TIME" >"$TMP/UPSTREAM"
manifest "$SRC" "$TMP/list" >"$TMP/MANIFEST.sha256"
# Part of the package as the fact "exists upstream, not shipped" (`karat_upstream::Pack::excluded`).
printf '%s\n' "${EXCLUDE[@]#frappe/}" | LC_ALL=C sort >"$TMP/EXCLUDED"

if [ "${1:-}" = --check ]; then
  cmp "$TMP/UPSTREAM" "$DATA/UPSTREAM" || die "data/UPSTREAM is out of date"
  cmp "$TMP/MANIFEST.sha256" "$DATA/MANIFEST.sha256" || die "the manifest differs from $SRC"
  cmp "$TMP/EXCLUDED" "$DATA/EXCLUDED" || die "data/EXCLUDED is out of date"
  cmp "$SRC/LICENSE" "$DATA/LICENSE" || die "data/LICENSE differs from $SRC"
  (cd "$DATA/frappe" && sha256sum --quiet --strict -c ../MANIFEST.sha256) ||
    die "the content of the vendored data differs from the manifest"
  diff <(cut -c67- "$DATA/MANIFEST.sha256") <(cd "$DATA/frappe" && find . -type f -printf '%P\n' | LC_ALL=C sort) ||
    die "files outside the manifest"
  echo "vendor-upstream: ok ($(wc -l <"$TMP/list") files, $TAG)"
  exit 0
fi

rm -rf "$DATA/frappe"
mkdir -p "$DATA"
rsync -a --files-from="$TMP/list" "$SRC/" "$DATA/"
find "$DATA/frappe" -type f -exec chmod 644 {} +
cp "$TMP/UPSTREAM" "$TMP/MANIFEST.sha256" "$TMP/EXCLUDED" "$SRC/LICENSE" "$DATA/"
echo "vendor-upstream: $(wc -l <"$TMP/list") files," \
  "$(find "$DATA/frappe" -type f -printf '%s\n' | paste -sd+ | bc) bytes, $TAG"
