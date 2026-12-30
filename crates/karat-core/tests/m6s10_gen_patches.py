# Generator of the golden `m6s10_patches.json` for `karat_core::patch::parse_patches_txt` (M6 S10, FR-CLI-3).
#
# `get_patches_from_app` and `parse_as_configfile` (`frappe/modules/patch_handler.py`) run as they are on top of
# `configparser` of the oracle interpreter. Only `import frappe` is replaced by a fake (`get_app_path`, `get_file_items`
# copied in behaviour from `frappe/__init__.py:get_file_items` and `frappe/utils/data.py:strip`, `throw`), so it needs
# neither a site nor a DB:
#
#   docker run --rm --network none -i --entrypoint python3 \
#     -v "$PWD/reference/frappe/frappe:/frappe:ro" -v "$PWD/crates/karat-core/tests:/t:ro" \
#     karat-oracle:v16.63.1 -I /t/m6s10_gen_patches.py /frappe > crates/karat-core/tests/m6s10_patches.json
import configparser
import hashlib
import json
import pathlib
import sys
import tempfile
import types

CASES = {
	"empty": "",
	"comments_only": "# a\n; b\n\n",
	"two_sections": "[pre_model_sync]\na.b\n\n[post_model_sync]\nc.d\n",
	"sections_reversed": "[post_model_sync]\nc.d\n[pre_model_sync]\na.b\n",
	"comments_in_section": "[pre_model_sync]\n# x\n  ; y\na.b #2\na.c ; z\n[post_model_sync]\n",
	"spaces_at_the_edges": "[pre_model_sync]\na.b  \t\n\n  \n[post_model_sync]\nc.d\n",
	"crlf": "[pre_model_sync]\r\na.b\r\n[post_model_sync]\r\nc.d\r\n",
	"cr_only": "[pre_model_sync]\ra.b\r[post_model_sync]\rc.d",
	"execute_with_colon": "[pre_model_sync]\nexecute:frappe.db.x('a', b = 1)\n[post_model_sync]\nfinally:c.d\n",
	"uppercase": "[pre_model_sync]\nA.B\na.b\n[post_model_sync]\n",
	"same_in_two_sections": "[pre_model_sync]\na.b\n[post_model_sync]\na.b\n",
	"text_after_section_header": "[pre_model_sync] # x\na.b\n[post_model_sync] y]\nc.d\n",
	"indented_section_header": "  [pre_model_sync]\n  a.b\n[post_model_sync]\nc.d\n",
	"uniform_indentation": "[pre_model_sync]\n    a.b\n    c.d\n[post_model_sync]\n\te.f\n",
	"decreasing_indentation": "[pre_model_sync]\n    a.b\nc.d\n[post_model_sync]\n",
	"continuation": "[pre_model_sync]\na.b\n  c.d\n[post_model_sync]\n",
	"continuation_after_blank_line": "[pre_model_sync]\na.b\n\n\tc.d\n[post_model_sync]\n",
	"section_header_as_continuation": "[pre_model_sync]\na.b\n [post_model_sync]\nc.d\n",
	"indented_comment_is_not_a_continuation": "[pre_model_sync]\na.b\n   # x\n[post_model_sync]\n",
	"duplicate_section": "[pre_model_sync]\na.b\n[pre_model_sync]\nc.d\n[post_model_sync]\n",
	"duplicate_line": "[pre_model_sync]\na.b\na.b\n[post_model_sync]\n",
	"without_post": "[pre_model_sync]\na.b\n",
	"without_pre": "[post_model_sync]\na.b\n",
	"other_section_only": "[lain]\na.b\n",
	"other_section_ignored": "[pre_model_sync]\na.b\n[lain]\nx.y\n[post_model_sync]\nc.d\n",
	"default_joins_every_section": "[DEFAULT]\nz.z\na.b\n[pre_model_sync]\na.b\n[post_model_sync]\nc.d\n",
	"default_only": "[DEFAULT]\nz.z\n",
	"default_repeated": "[DEFAULT]\nz.z\n[DEFAULT]\ny.y\n[pre_model_sync]\n[post_model_sync]\n",
	"default_duplicate_line": "[DEFAULT]\nz.z\n[DEFAULT]\nz.z\n[pre_model_sync]\n[post_model_sync]\n",
	"empty_brackets_in_section": "[pre_model_sync]\n[]\n[post_model_sync]\n",
	"empty_brackets_at_the_start": "[]\na.b\n",
	"old_format": "a.b\n\n# x\n  # y\n c.d \nexecute:e = 1\n",
	"old_format_section_becomes_patch": "a.b\n[pre_model_sync]\nc.d\n; e.f\n[post_model_sync]\n",
	"old_format_duplicate_line": "a.b\na.b\n",
	"old_format_python_separators": "a.b\x0bc.d\x0ce.f\x1cg.h\x85i.j\u2028k.l\n",
	"section_python_separators": "[pre_model_sync]\na.b\x0bc.d\n\x1ce.f\n[post_model_sync]\n",
	"bom": "\ufeff[pre_model_sync]\na.b\n",
	"bom_and_zwsp_old_format": "\ufeffa.\u200bb\nc.d\n",
	"interpolation": "[pre_model_sync]\n%(x)s\n100%\n[post_model_sync]\n",
	"unicode": "[pre_model_sync]\nexecute:print('é漢')\n\u00a0a.b\u3000\n[post_model_sync]\n",
	"without_final_newline": "[pre_model_sync]\na.b\n[post_model_sync]\nc.d",
}


class Throw(Exception):
	pass


def load(path):
	"""`patch_handler.py` with a fake `frappe`; `get_app_path` returns the path that it is given."""

	def throw(msg, *a, **k):
		raise Throw(msg)

	def get_file_items(p):
		content = open(p, encoding="utf-8").read()
		if not content:
			return []
		content = content.replace("\ufeff", "").replace("\u200b", "").strip()
		return [x.strip() for x in content.splitlines() if x.strip() and not x.startswith("#")]

	fake = types.ModuleType("frappe")
	fake.get_app_path = lambda app, *a: app
	fake.get_file_items = get_file_items
	fake.throw = throw
	fake._ = lambda s: s
	sys.modules["frappe"] = fake
	mod = types.ModuleType("patch_handler")
	exec(compile(path.read_text(encoding="utf-8"), str(path), "exec"), mod.__dict__)
	return mod


def run(mod, file):
	"""The order of `migrate.py:run_schema_updates`: pre then post. Error = class name and message without the path."""
	out = []
	for t in (mod.PatchType.pre_model_sync, mod.PatchType.post_model_sync):
		try:
			out += [[p, t.value] for p in mod.get_patches_from_app(str(file), patch_type=t)]
		except (configparser.Error, Throw) as e:
			return {"error": type(e).__name__, "message": str(e).replace(repr(str(file)), "<file>")}
	return {"lines": out}


def main():
	frappe = pathlib.Path(sys.argv[1])
	mod = load(frappe / "modules" / "patch_handler.py")
	cases = {}
	with tempfile.TemporaryDirectory() as tmp:
		file = pathlib.Path(tmp) / "patches.txt"
		for name, text in CASES.items():
			file.write_bytes(text.encode())
			cases[name] = {"text": text, **run(mod, file)}
	got = run(mod, frappe / "patches.txt")["lines"]
	listed = "".join(f"{phase}\t{line}\n" for line, phase in got)
	json.dump(
		{
			"python": sys.version.split()[0],
			"frappe": {
				"count": {
					t: sum(p == t for _, p in got) for t in ("pre_model_sync", "post_model_sync")
				},
				"sha256": hashlib.sha256(listed.encode()).hexdigest(),
				"first": got[0],
				"last": got[-1],
			},
			"cases": cases,
		},
		sys.stdout,
		indent=1,
		ensure_ascii=True,
	)
	sys.stdout.write("\n")


main()
