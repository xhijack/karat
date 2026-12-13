"""Fixture v2: data uji M2 (docs/m2/plan.md M2-D13, docs/m2/infra.md 5.3, perm.md 7.7, auth.md 5.4).
Fixture v3: data uji M3 (docs/m3/plan.md M3-D16), fungsi `seed_v3`.
Fixture v4: data uji M4 (docs/m4/plan.md tahap S2, U1), fungsi `seed_v4`.
Fixture v5: data uji M5 (docs/m5/plan.md tahap S4, U1), fungsi `seed_v5` di bagian akhir.

Idempoten. Dipanggil `setup.after_install` (site baru, `bench new-site`) dan patch
`karat_fixtures.patches.seed_v2`..`seed_v5` (site lama, `bench migrate`), jadi kedua jalur memberi isi yang sama.

Aturan:
- `kt-simple-seed-1..3`, password user uji, dan User Permission yang sudah ada tidak disentuh. Nama baru di luar
  pola `kt-simple-seed-%`.
- `creation`/`modified`/`owner` setiap dokumen seed ditetapkan (`flags.keep_user_and_timestamp`,
  model/document.py:Document.set_user_and_timestamp), unik per dokumen induk, sehingga urutan default
  (`creation desc`) deterministik dan isi tidak bergantung waktu pemasangan.
- Nilai NULL, string kosong, dan teks berisi `<`/`>` ditulis lewat `frappe.db.set_value` sesudah insert:
  `Document._sanitize_content` dilewati saat `in_install` tetapi jalan saat patch, jadi tanpa ini kedua jalur
  menyimpan teks berbeda.
- Nama berpola tahun (`KT-SER-.YYYY.-`) ditulis eksplisit untuk 2026 beserta penghitung `tabSeries`-nya.
"""

import json
from datetime import datetime, timedelta

import frappe
from frappe.utils.password import set_encrypted_password

# Fernet key tetap (urlsafe base64 dari b"karat-fixture-v2-encryption-key!"). Ditulis ke site_config oracle
# (`bench set-config` di prosedur, atau di sini bila belum ada) supaya api_secret di snapshot bisa didekripsi
# oleh config yang disalin ke Karat.
ENCRYPTION_KEY = "a2FyYXQtZml4dHVyZS12Mi1lbmNyeXB0aW9uLWtleSE="

ROLE = "KT User"
PASSWORD = "Karat#Test1"
LIMITED = "user_limited@example.com"
PERM = "user_perm@example.com"
WEBSITE = "user_website@example.com"
DISABLED = "user_disabled@example.com"

# api_key, api_secret (seperti user.py:generate_keys: api_key di tabUser, api_secret terenkripsi di __Auth).
API_KEYS = {
	LIMITED: ("ktlimitedkey001", "ktlimitedsec001"),
	PERM: ("ktpermkey000001", "ktpermsec000001"),
	DISABLED: ("ktdisabledkey01", "ktdisabledsec01"),
}

BASE = datetime(2026, 12, 1)


def ts(group: int, n: int) -> str:
	"""Timestamp unik: kelompok = jam pada 1 Des 2026, n = detik dan mikrodetik."""
	return (BASE + timedelta(hours=group, seconds=n, microseconds=n)).strftime("%Y-%m-%d %H:%M:%S.%f")


def seed_v2():
	ensure_encryption_key()
	seed_users()
	seed_kt_simple()
	seed_kt_tree()
	seed_kt_types()
	seed_kt_parent()
	seed_kt_submittable()
	seed_kt_series()
	seed_kt_single()
	seed_kt_owned()
	seed_kt_public()
	seed_docshare()
	seed_custom_docperm()
	seed_user_permissions()
	frappe.db.commit()


def ensure_encryption_key():
	"""utils/password.py:get_encryption_key membuat key acak bila belum ada; fixture memakai key tetap."""
	from frappe.installer import update_site_config

	current = frappe.get_site_config().get("encryption_key")
	if not current:
		update_site_config("encryption_key", ENCRYPTION_KEY)
		frappe.local.conf.encryption_key = ENCRYPTION_KEY
	elif current != ENCRYPTION_KEY:
		raise Exception("encryption_key site berbeda dari key fixture karat_fixtures.seed.ENCRYPTION_KEY")


def is_raw(value) -> bool:
	return value is None or value == "" or (isinstance(value, str) and ("<" in value or ">" in value))


def insert(
	values: dict, when: str, owner: str = "Administrator", name: str | None = None, reqd=("title",), keep=()
):
	"""Insert dengan timestamp/owner tetap; nilai mentah (NULL, "", HTML) ditulis sesudahnya lewat db.

	`keep`: field yang tetap dikirim ke insert walau berisi `<`/`>` (fieldtype Code, yang tidak disentuh
	`Document._sanitize_content`, dan yang divalidasi controller-nya, mis. Custom Icon.svg)."""
	raw = {
		k: v
		for k, v in values.items()
		if k != "doctype" and k not in keep and not isinstance(v, list) and is_raw(v)
	}
	clean = dict(values)
	for k in raw:
		clean[k] = "x" if k in reqd else None
	doc = frappe.get_doc(clean)
	doc.creation = doc.modified = when
	doc.owner = doc.modified_by = owner
	doc.flags.keep_user_and_timestamp = True
	doc.insert(ignore_permissions=True, set_name=name)
	if raw:
		frappe.db.set_value(doc.doctype, doc.name, raw, update_modified=False)
	return doc


def db_set(doctype: str, name: str, values: dict):
	frappe.db.set_value(doctype, name, values, update_modified=False)


# ---------------------------------------------------------------------------------------------------------------
# User: Website User, user nonaktif, API key (auth.md 5.4).


def seed_users():
	users = [
		(WEBSITE, "User Website", [], 1, ts(0, 1)),
		(DISABLED, "User Disabled", [ROLE], 0, ts(0, 2)),
	]
	for email, first_name, roles, enabled, when in users:
		if frappe.db.exists("User", email):
			continue
		insert(
			{
				"doctype": "User",
				"email": email,
				"first_name": first_name,
				"enabled": enabled,
				"send_welcome_email": 0,
				"new_password": PASSWORD,
				"roles": [{"role": r} for r in roles],
			},
			when,
			reqd=(),
		)

	for user, (api_key, api_secret) in API_KEYS.items():
		if frappe.db.get_value("User", user, "api_key"):
			continue
		# Sama dengan hasil generate_keys + Document._save_passwords, tanpa efek samping User.on_update.
		db_set("User", user, {"api_key": api_key, "api_secret": "*" * len(api_secret)})
		set_encrypted_password("User", user, api_secret, "api_secret")


# ---------------------------------------------------------------------------------------------------------------
# KT Simple kt-m2-001..040: variasi nilai operator filter (infra.md 5.3).

KT_SIMPLE_TITLES = [
	"Alpha",  # sama dengan judul kt-simple-seed-1
	"alpha",
	"ALPHA",
	"Alpha Beta",
	"Beta",
	"Gamma",
	"Delta",
	"Epsilon",
	"100% selesai",
	"50%% ganda",
	"snake_case_judul",
	"a_b_c",
	"back\\slash",
	"path\\to\\file",
	"O'Brien",
	'Say "hi"',
	"kutip 'tunggal' dan \"ganda\"",
	"Ünïcödé café",
	"Ñandú über",
	"日本語のタイトル",
	"中文标题",
	"emoji 😀 roket 🚀",
	"<b>tebal</b> judul",
	"  spasi di tepi  ",
	"L" + "x" * 139,
	"titik.koma;",
	"tab\tdi tengah",
	"Zeta",
	"zeta",
	"Eta",
	"Theta",
	"Iota",
	"Kappa",
	"Lambda",
	"Mu",
	"Nu",
	"Xi",
	"Omicron",
	"Pi",
	"Rho",
]
KT_SIMPLE_QTY = [-5, 0, 1, 2147483647, 2, 3, 7, 42, 100]
KT_SIMPLE_RATE = [0, 0.000000001, 1234567.123456789, -1, 1.5, 99.99, 1000.5]
KT_SIMPLE_AMOUNT = [0, 10.5, -3, 0.25, 1500, 0.000000001, 999.999, -0.5, 2, 3, 5, 8, 13]
KT_SIMPLE_STATUS = ["Open", "Closed", "", None]
KT_SIMPLE_DATE = [None, "1999-12-31", "2024-02-29", "2025-01-01", "2025-12-31", "2099-12-31"]
KT_SIMPLE_USER = [None, "Administrator", LIMITED, PERM, "Guest"]
KT_SIMPLE_NOTES = [None, "", "<p>Catatan <b>tebal</b> &amp; <i>miring</i></p>"]


def pick(values: list, i: int, shift: int = 0):
	"""Nilai ke-i dari siklus `values`; setiap blok len(values) baris digeser `shift`.

	Setiap blok tetap memuat semua nilai (cakupan penuh), sedangkan field dengan panjang daftar sama tetapi
	`shift` berbeda tidak saling menentukan, sehingga kombinasi filter lebih beragam.
	"""
	n = len(values)
	return values[(i + (i // n) * shift) % n]


def seed_kt_simple():
	for i, title in enumerate(KT_SIMPLE_TITLES):
		name = f"kt-m2-{i + 1:03d}"
		if frappe.db.exists("KT Simple", name):
			continue
		insert(
			{
				"doctype": "KT Simple",
				"title": title,
				"qty": pick(KT_SIMPLE_QTY, i),
				"rate": pick(KT_SIMPLE_RATE, i, 1),
				"amount": pick(KT_SIMPLE_AMOUNT, i, 2),
				"status": pick(KT_SIMPLE_STATUS, i, 1),
				"posting_date": pick(KT_SIMPLE_DATE, i, 1),
				"user": pick(KT_SIMPLE_USER, i, 2),
				"notes": pick(KT_SIMPLE_NOTES, i, 1),
				"secret_note": f"rahasia-{i + 1:03d}" if (i * 5) % 11 < 6 else None,
			},
			ts(1, i + 1),
			name=name,
		)


# ---------------------------------------------------------------------------------------------------------------
# KT Tree: 12 node, 3 tingkat. lft/rgt/old_parent ditulis langsung (tanpa controller NestedSet), seperti hasil
# utils/nestedset.py:update_nsm (old_parent = parent atau "" untuk akar).

KT_TREE = {
	"tree-root": ["tree-a", "tree-b", "tree-c"],
	"tree-a": ["tree-a-1", "tree-a-2", "tree-a-3"],
	"tree-b": ["tree-b-1", "tree-b-2"],
	"tree-c": ["tree-c-1", "tree-c-2", "tree-c-3"],
}


def seed_kt_tree():
	order = []  # (node, parent, lft, rgt) urutan DFS
	counter = [0]

	def walk(node, parent):
		counter[0] += 1
		lft = counter[0]
		slot = len(order)
		order.append(None)
		for child in KT_TREE.get(node, []):
			walk(child, node)
		counter[0] += 1
		order[slot] = (node, parent, lft, counter[0])

	walk("tree-root", None)
	for n, (node, parent, lft, rgt) in enumerate(order, start=1):
		if frappe.db.exists("KT Tree", node):
			continue
		insert(
			{
				"doctype": "KT Tree",
				"node_name": node,
				"is_group": 1 if node in KT_TREE else 0,
				"parent_kt_tree": parent,
			},
			ts(6, n),
			reqd=("node_name",),
		)
		db_set("KT Tree", node, {"lft": lft, "rgt": rgt, "old_parent": parent or ""})


# ---------------------------------------------------------------------------------------------------------------
# KT Types ktt-001..060: matriks nilai per fieldtype (NULL vs "" vs 0, batas tanggal, Time, Datetime
# bermikrodetik, Check, Dynamic Link, Table MultiSelect 0-3 baris).

KTT_KIND = [None, "", "Alpha", "Beta", "Gamma"]
KTT_COUNT = [0, 1, -1, 7, 2147483647, -2147483647, 100]
KTT_RATIO = [0, 0.5, 0.000000001, -2.25, 3, 123456789.123456789, 0.1, 0.3]
KTT_PCT = [0, 12.5, 100, -3, 33.333333333, 50, 0.01, 99.99, 1]
KTT_AMOUNT = [0, 1000.5, -1, 0.000000001, 1234567.123456789, 2.5, 10, 20, 30.75, 123456789012.5, 7]
KTT_DURATION = [None, 0, 1, 3600, 90061, 86400]
KTT_RATING = [None, 0, 0.6, 1]
KTT_DATE = [None, "1999-12-31", "2000-01-01", "2024-02-29", "2025-01-01", "2025-12-31", "2026-12-01", "2099-12-31"]
KTT_POSTING_DT_SPECIAL = [
	"2024-02-29 00:00:00",
	"2025-12-31 23:59:59.999999",
	"1999-12-31 12:34:56.123456",
	"2000-01-01 00:00:00.000001",
	"2099-12-31 23:59:59",
	"2026-01-01 00:00:00",
	"1900-01-01 00:00:00",
	"2026-12-01 00:00:00",
]
KTT_END_DT = [None, "2026-12-31 23:59:59", "2024-02-29 12:00:00.000001", "1999-12-31 00:00:00"]
KTT_TIME = [None, "00:00:00", "23:59:59.999999", "12:30:00", "08:00:00.5", "00:00:01"]
KTT_REF_SIMPLE = [None, "kt-simple-seed-1", "kt-simple-seed-2", "kt-simple-seed-3", "kt-m2-001", "kt-m2-002", "kt-m2-010"]
KTT_DYNAMIC = [
	(None, None),
	("KT Simple", "kt-simple-seed-1"),
	("User", LIMITED),
	("KT Simple", "kt-m2-005"),
	("DocType", "KT Simple"),
	("KT Tree", "tree-a-1"),
]
KTT_TREE_NODE = [None, "tree-root", "tree-a", "tree-a-1", "tree-b-2", "tree-c", "tree-c-3"]
KTT_EMAIL = [None, "", "a@example.com", "User.Mixed@Example.com", LIMITED]
KTT_PHONE = [None, "", "+16502530000", "+62 21 2992 4000"]
KTT_COLOR = [None, "#ff0000", "#00FF00"]
KTT_ICON = [None, "folder", "users"]
KTT_AUTOCOMPLETE = [None, "One", "Two", "Three", "Nilai bebas"]
KTT_READ_ONLY = [None, "teks hanya baca"]
KTT_SUMMARY = [None, "", "baris satu\nbaris dua", "ringkasan pendek"]
KTT_BODY = [None, "", "panjang " * 200]
KTT_TEXT = [None, "teks biasa", "multi\nbaris\nteks"]
KTT_CODE = [None, "print('halo')\n", "def f(x):\n    return x * 2\n"]
KTT_JSON = [None, '{"a": 1, "b": [1, 2, 3]}', "[]", '{"nested": {"k": "v"}}']
KTT_HTML = [None, '<div class="kt">HTML <b>tebal</b></div>']
KTT_MARKDOWN = [None, "# Judul\n\n*miring* dan **tebal**"]
KTT_TEXT_EDITOR = [None, "", "<p>Paragraf <em>miring</em></p>"]
KTT_ATTACH = [None, "https://example.com/files/doc.pdf"]
KTT_ATTACH_IMAGE = [None, "https://example.com/files/img.png"]
KTT_SIGNATURE = [None, "data:image/png;base64,iVBORw0KGgo="]
KTT_BARCODE = [None, '<svg xmlns="http://www.w3.org/2000/svg"><text>KT-0001</text></svg>']
KTT_GEO = [
	None,
	'{"type":"FeatureCollection","features":[{"type":"Feature","properties":{},'
	'"geometry":{"type":"Point","coordinates":[106.8456,-6.2088]}}]}',
]
KTT_HIDDEN_AMOUNT = [0, 500.25, -10, 77777.5]
KTT_MASKED = [None, "", "catatan rahasia", "0812-3456-7890"]
KTT_TAGS = [[], ["kt-simple-seed-1"], ["kt-simple-seed-2", "kt-m2-003"], ["kt-simple-seed-1", "kt-simple-seed-3", "kt-m2-004"]]


def ktt_posting_dt(i: int) -> str:
	if i < len(KTT_POSTING_DT_SPECIAL):
		return KTT_POSTING_DT_SPECIAL[i]
	# Unik per baris (sort_field KT Types = posting_dt ASC, urutan default harus deterministik).
	value = datetime(2025, 1, 1) + timedelta(days=i, hours=i, minutes=i, seconds=i)
	if i % 3 == 0:
		value += timedelta(microseconds=i)
	return value.strftime("%Y-%m-%d %H:%M:%S.%f")


def seed_kt_types():
	for i in range(60):
		name = f"ktt-{i + 1:03d}"
		if frappe.db.exists("KT Types", name):
			continue
		ref_doctype, ref_name = pick(KTT_DYNAMIC, i, 4)
		values = {
			"doctype": "KT Types",
			"title": f"Types {i + 1:03d}",
			"kind": pick(KTT_KIND, i),
			"flag": i % 2,
			"count": pick(KTT_COUNT, i, 1),
			"ratio": pick(KTT_RATIO, i, 2),
			"pct": pick(KTT_PCT, i, 3),
			"amount": pick(KTT_AMOUNT, i, 4),
			"duration": pick(KTT_DURATION, i, 1),
			"rating": pick(KTT_RATING, i, 2),
			"posting_date": pick(KTT_DATE, i, 3),
			"posting_dt": ktt_posting_dt(i),
			"end_dt": pick(KTT_END_DT, i, 1),
			"start_time": pick(KTT_TIME, i, 2),
			"ref_simple": pick(KTT_REF_SIMPLE, i, 3),
			"ref_doctype": ref_doctype,
			"ref_name": ref_name,
			"tree_node": pick(KTT_TREE_NODE, i, 2),
			"email": pick(KTT_EMAIL, i, 1),
			"phone": pick(KTT_PHONE, i, 3),
			"color": pick(KTT_COLOR, i, 1),
			"icon": pick(KTT_ICON, i, 2),
			"autocomplete": pick(KTT_AUTOCOMPLETE, i, 2),
			"read_only_text": pick(KTT_READ_ONLY, i, 1),
			"summary": pick(KTT_SUMMARY, i, 1),
			"body": pick(KTT_BODY, i, 1),
			"text": pick(KTT_TEXT, i, 2),
			"code": pick(KTT_CODE, i, 1),
			"json_data": pick(KTT_JSON, i, 2),
			"html_editor": pick(KTT_HTML, i, 1),
			"markdown": pick(KTT_MARKDOWN, i),
			"text_editor": pick(KTT_TEXT_EDITOR, i, 2),
			# URL http(s) di Attach membuat File + Comment "Attachment" (file/utils.py:attach_files_to_document);
			# cukup beberapa baris.
			"attach": KTT_ATTACH[1] if i % 10 == 1 else None,
			"attach_image": KTT_ATTACH_IMAGE[1] if i % 10 == 2 else None,
			"signature": pick(KTT_SIGNATURE, i, 1),
			"barcode": pick(KTT_BARCODE, i),
			"geolocation": pick(KTT_GEO, i, 1),
			"password": "Rahasia#1" if i % 10 == 0 else None,
			"hidden_amount": pick(KTT_HIDDEN_AMOUNT, i, 1),
			"masked_note": pick(KTT_MASKED, i, 2),
			"tags": [{"simple": s} for s in pick(KTT_TAGS, i, 3)],
		}
		# Password tidak boleh lewat db.set_value: Document._save_passwords menulis __Auth.
		if values["password"] is None:
			del values["password"]
		insert(values, ts(2, i + 1), name=name)


# ---------------------------------------------------------------------------------------------------------------
# KT Parent KTP-00001..00012 dengan 0-4 KT Child (25 baris).

KTP_SIMPLE = [
	"kt-simple-seed-1",
	"kt-simple-seed-2",
	"kt-simple-seed-3",
	None,
	"kt-m2-001",
	"kt-m2-002",
	"kt-simple-seed-1",
	"kt-simple-seed-2",
	None,
	"kt-m2-003",
	"kt-simple-seed-3",
	"kt-m2-002",
]
KTP_CHILDREN = [2, 0, 1, 3, 4, 2, 1, 0, 3, 2, 4, 3]
KTC_QTY = [0.5, 0.000000001, -2, 3.0, 10, 0]
KTC_RATE = [100, 0, 2.5, -1]


def seed_kt_parent():
	c = 0
	for p, (simple, n_children) in enumerate(zip(KTP_SIMPLE, KTP_CHILDREN, strict=True), start=1):
		title = f"KT Parent {p:02d}"
		items = []
		for k in range(n_children):
			qty = KTC_QTY[c % len(KTC_QTY)]
			rate = KTC_RATE[c % len(KTC_RATE)]
			items.append({"item": f"item-{p:02d}-{k + 1}", "qty": qty, "rate": rate, "amount": qty * rate})
			c += 1
		if frappe.db.exists("KT Parent", {"title": title}):
			continue
		insert(
			{
				"doctype": "KT Parent",
				"title": title,
				"simple": simple,
				"items": items,
				"total": sum(i["amount"] for i in items),
			},
			ts(3, p),
		)


# ---------------------------------------------------------------------------------------------------------------
# KT Submittable: draft 3, submitted 3, cancelled 1 (KTS-00007), amended draft 1 (KTS-00007-1).


def seed_kt_submittable():
	if frappe.db.exists("KT Submittable", {"title": "KTS draft 1"}):
		return
	plan = [
		("KTS draft 1", 100, 0),
		("KTS draft 2", 0, 0),
		("KTS draft 3", -5.5, 0),
		("KTS submitted 1", 250.75, 1),
		("KTS submitted 2", 1000, 1),
		("KTS submitted 3", 0.000000001, 1),
		("KTS cancelled", 42, 1),
	]
	cancelled = None
	for n, (title, amount, docstatus) in enumerate(plan, start=1):
		doc = insert(
			{"doctype": "KT Submittable", "title": title, "amount": amount, "docstatus": docstatus},
			ts(4, n),
		)
		cancelled = doc
	cancelled.cancel()
	db_set("KT Submittable", cancelled.name, {"modified": ts(4, 20)})
	# Document.save_version menulis Version untuk cancel saat patch tetapi tidak saat in_install; dihapus supaya
	# kedua jalur sama.
	frappe.db.delete("Version", {"ref_doctype": "KT Submittable", "docname": cancelled.name})
	amended = frappe.copy_doc(cancelled)
	amended.amended_from = cancelled.name
	amended.title = "KTS amended"
	amended.docstatus = 0
	amended.creation = amended.modified = ts(4, 8)
	amended.owner = amended.modified_by = "Administrator"
	amended.flags.keep_user_and_timestamp = True
	amended.insert(ignore_permissions=True)


# ---------------------------------------------------------------------------------------------------------------
# KT Series: tiga KT-SER-.YYYY.- (nama tahun 2026 eksplisit) dan dua KT-.#### (penamaan alami).


def seed_kt_series():
	for n in range(1, 4):
		name = f"KT-SER-2026-{n:05d}"
		if frappe.db.exists("KT Series", name):
			continue
		insert(
			{"doctype": "KT Series", "naming_series": "KT-SER-.YYYY.-", "title": f"Series tahun {n}"},
			ts(5, n),
			name=name,
		)
	frappe.db.sql(
		"INSERT INTO `tabSeries` (`name`, `current`) VALUES ('KT-SER-2026-', 3) "
		"ON DUPLICATE KEY UPDATE `current` = GREATEST(`current`, 3)"
	)
	for n in range(1, 3):
		if frappe.db.exists("KT Series", {"title": f"Series hash {n}"}):
			continue
		insert({"doctype": "KT Series", "naming_series": "KT-.####", "title": f"Series hash {n}"}, ts(5, 10 + n))


def seed_kt_single():
	if frappe.db.get_single_value("KT Single", "company_name"):
		return
	doc = frappe.get_single("KT Single")
	doc.update(
		{
			"company_name": "PT Karat Fixture",
			"max_items": 25,
			"enabled": 1,
			"rate": 1234.5,
			"start_date": "2026-01-01",
		}
	)
	doc.save(ignore_permissions=True)
	frappe.db.set_single_value("KT Single", "modified", ts(5, 30), update_modified=False)


# ---------------------------------------------------------------------------------------------------------------
# KT Owned: 3 dokumen per owner (if_owner); KT Public: 3 dokumen Guest.

KT_OWNED = [("admin", "Administrator"), ("limited", LIMITED), ("perm", PERM)]


def seed_kt_owned():
	n = 0
	for key, owner in KT_OWNED:
		for k in range(1, 4):
			n += 1
			name = f"kto-{key}-{k}"
			if frappe.db.exists("KT Owned", name):
				continue
			insert(
				{"doctype": "KT Owned", "title": f"Owned {key} {k}", "qty": n},
				ts(7, n),
				owner=owner,
				name=name,
			)


def seed_kt_public():
	for n, (title, body) in enumerate(
		[("Public One", "Dapat dibaca Guest."), ("Public Two", ""), ("Public Three", None)], start=1
	):
		name = f"ktpub-{n}"
		if frappe.db.exists("KT Public", name):
			continue
		insert({"doctype": "KT Public", "title": title, "body": body}, ts(8, n), name=name)


# ---------------------------------------------------------------------------------------------------------------
# Permission (perm.md 7.7): DocShare, Custom DocPerm KT Series, User Permission tambahan user_perm.


def seed_docshare():
	from frappe.share import add_docshare

	if not frappe.db.exists("DocShare", {"share_doctype": "KT Owned", "share_name": "kto-admin-1", "user": LIMITED}):
		add_docshare("KT Owned", "kto-admin-1", LIMITED, read=1, flags={"ignore_share_permission": True})
	if not frappe.db.exists("DocShare", {"share_doctype": "KT Owned", "share_name": "kto-admin-2", "everyone": 1}):
		add_docshare("KT Owned", "kto-admin-2", None, read=1, everyone=1, flags={"ignore_share_permission": True})


def seed_custom_docperm():
	"""KT User hanya read di KT Series lewat Role Permission Manager (permissions.py:update_permission_property)."""
	from frappe.core.doctype.custom_docperm.custom_docperm import update_custom_docperm
	from frappe.permissions import setup_custom_perms

	if not setup_custom_perms("KT Series"):
		return
	name = frappe.db.get_value("Custom DocPerm", {"parent": "KT Series", "role": ROLE, "permlevel": 0})
	update_custom_docperm(
		name,
		{
			"write": 0,
			"create": 0,
			"delete": 0,
			"report": 0,
			"export": 0,
			"share": 0,
			"print": 0,
			"email": 0,
		},
	)


USER_PERMISSIONS = [
	# (allow, for_value, applicable_for, apply_to_all_doctypes, is_default, hide_descendants)
	("KT Simple", "kt-simple-seed-3", "KT Parent", 0, 0, 0),
	("KT Simple", "kt-m2-002", None, 1, 1, 0),
	("KT Tree", "tree-a", None, 1, 0, 0),
	("KT Tree", "tree-c", None, 1, 0, 1),
]


def seed_user_permissions():
	for n, (allow, for_value, applicable_for, to_all, is_default, hide) in enumerate(USER_PERMISSIONS, start=1):
		if frappe.db.exists("User Permission", {"user": PERM, "allow": allow, "for_value": for_value}):
			continue
		insert(
			{
				"doctype": "User Permission",
				"user": PERM,
				"allow": allow,
				"for_value": for_value,
				"applicable_for": applicable_for,
				"apply_to_all_doctypes": to_all,
				"is_default": is_default,
				"hide_descendants": hide,
			},
			ts(9, n),
			reqd=(),
		)


# ===============================================================================================================
# Fixture v3: data uji M3 (docs/m3/plan.md M3-D16). DocType baru: KT Validate (+ child KT Validate Row dan KT Validate
# Tag), KT Titled, KT Disable, KT Ref Doc (+ KT Ref Doc Item), KT AutoInc, KT UUID, KT Format, KT Rule (+ satu Document
# Naming Rule).
#
# Seed v1/v2 tidak disentuh: nama, creation, dan counter tabSeries (`KTS-`, `KT-`, `KT-SER-2026-`, `""`) tetap. Nama
# seed v3 di luar pola seed lama kecuali dua dokumen yang ditetapkan M3-D16 (d): `kto-admin-4` dan `ktt-shared-1`.
# Timestamp kelompok 10-17 (jam 10-17 pada 1 Des 2026), unik per dokumen induk. Field ber-default dinamis
# (`Today`, `now`, `Now`, `__user`, `:KT Simple`) diisi eksplisit supaya isi tidak bergantung waktu pemasangan.
# Tidak ada cancel (Version cancel ditulis saat patch tetapi tidak saat in_install, model/document.py:save_version)
# dan tidak ada nilai HTML/kosong lewat Document (Document._sanitize_content dilewati saat in_install).

GLOBAL_DEFAULT_KT_SIMPLE = "kt-simple-seed-2"


def seed_v3():
	ensure_encryption_key()
	seed_global_default()
	seed_kt_titled()
	seed_kt_disable()
	seed_kt_validate()
	seed_kt_autoinc()
	seed_kt_uuid()
	seed_shared_write()
	seed_naming_rule()
	frappe.db.commit()


def seed_global_default():
	"""DefaultValue global `kt_simple` (parent `__default`, defaults.py:set_global_default).

	Dipakai default `:KT Simple` (model/create_new.py:get_default_based_on_another_field -> frappe.db.get_default) dan
	default user Link bernama `kt_simple` (create_new.py:get_user_default_value, `frappe.defaults.get_defaults()`).
	"""
	filters = {"parent": "__default", "defkey": "kt_simple"}
	if frappe.db.exists("DefaultValue", filters):
		return
	frappe.defaults.set_global_default("kt_simple", GLOBAL_DEFAULT_KT_SIMPLE)
	name = frappe.db.get_value("DefaultValue", filters)
	db_set("DefaultValue", name, {"creation": ts(17, 2), "modified": ts(17, 2)})


def seed_kt_titled():
	for n, title in enumerate(["Titled One", "Titled Two", "Titled Three"], start=1):
		name = f"kt-titled-{n}"
		if not frappe.db.exists("KT Titled", name):
			insert({"doctype": "KT Titled", "title": title}, ts(10, n), name=name)


def seed_kt_disable():
	for n, (title, disabled) in enumerate([("Disable Aktif", 0), ("Disable Nonaktif", 1)], start=1):
		name = f"kt-disable-{n}"
		if not frappe.db.exists("KT Disable", name):
			insert({"doctype": "KT Disable", "title": title, "disabled": disabled}, ts(11, n), name=name)


# KT Validate: satu draft (milik Administrator) dan satu submitted (milik user_limited, insert langsung dengan
# docstatus 1, jadi tanpa Version). `kt_simple` kt-m2-003 bercatatan HTML: fetch_from Text Editor -> Data/Small Text
# melewati unescape_html(strip_html(...)) (model/document.py:set_fetch_from_value). Table MultiSelect `tags` dan Table
# set_only_once `fixed_tags` memakai child KT Validate Tag.
KT_VALIDATE = [
	(
		"ktv-seed-1",
		"Administrator",
		{
			"title": "Validate draft 1",
			"kt_simple": "kt-m2-003",
			"posting_date": "2026-12-01",
			"posting_dt": "2026-12-01 10:30:00",
			"start_time": "08:15:00",
			"duration": 5400,
			"requested_by": "Administrator",
			"rate": 2000.5,
			"priority": "Medium",
			"code": "KTV-001",
			"fixed_on": "2026-12-01",
			"qty": 3.5,
			"ratio": 1.25,
			"currency": "USD",
			"price": 99.99,
			"big_count": 123456789012,
			# ignore_xss_filter: tersimpan mentah (lewat db_set seperti nilai HTML seed lain).
			"raw_html": '<p onclick="x()">mentah <script>alert(1)</script></p>',
			"markdown": "# Judul\n\n**tebal** dan *miring*",
			"email": "valid@example.com",
			"person_name": "Budi Santoso",
			"phone": "+62 21 5550100",
			"website": "https://example.com/karat",
			"iban": "DE89370400440532013000",
			"titled": "kt-titled-1",
			"remarks": "Catatan awal",
			"level1_note": "level satu",
			"level2_note": "level dua",
			"masked_note": "rahasia validate",
			"items": [
				{
					"item": "row-1",
					"simple": "kt-simple-seed-1",
					"qty": 4,
					"rate": 10,
					"note": "catatan baris",
					"row_secret": "rahasia baris 1",
					"row_level2": "level dua baris 1",
					"row_masked": "mask baris 1",
				},
				{
					"item": "row-2",
					"simple": "kt-simple-seed-3",
					"qty": 0,
					"rate": 2.5,
					"note": "baris dua",
					"row_secret": "rahasia baris 2",
					"row_level2": "level dua baris 2",
					"row_masked": "mask baris 2",
				},
			],
			"tags": [{"simple": "kt-simple-seed-2"}],
			"fixed_tags": [{"simple": "kt-simple-seed-1"}],
		},
	),
	(
		"ktv-seed-2",
		LIMITED,
		{
			"title": "Validate submitted 1",
			"kt_simple": "kt-simple-seed-2",
			"posting_date": "2026-12-02",
			"posting_dt": "2026-12-02 09:00:00.000001",
			"start_time": "23:59:59.999999",
			"duration": 0,
			"requested_by": LIMITED,
			"rate": 2000.5,
			"priority": "High",
			"code": "KTV-002",
			"fixed_on": "2026-12-02",
			"qty": 0,
			"ratio": 0,
			"currency": "IDR",
			"price": 150000,
			"big_count": -1,
			"email": LIMITED,
			"titled": "kt-titled-2",
			"remarks": "boleh diubah setelah submit",
			"level1_note": "level satu submit",
			"level2_note": "level dua submit",
			"masked_note": "rahasia submit",
			"docstatus": 1,
			"items": [
				{
					"item": "row-a",
					"simple": "kt-simple-seed-2",
					"qty": 2,
					"rate": 0,
					"note": "catatan submit",
					"row_secret": "rahasia baris a",
					"row_level2": "level dua baris a",
					"row_masked": "mask baris a",
				},
			],
			"tags": [],
			"fixed_tags": [],
		},
	),
]


def seed_kt_validate():
	for n, (name, owner, values) in enumerate(KT_VALIDATE, start=1):
		if frappe.db.exists("KT Validate", name):
			continue
		insert({"doctype": "KT Validate", **values}, ts(12, n), owner=owner, name=name)


def seed_kt_autoinc():
	"""Nama 1 dan 2 dari sequence `kt_autoinc_id_seq` (model/naming.py:set_new_name, autoincrement).

	nextval berikutnya 3."""
	if frappe.db.count("KT AutoInc"):
		return
	for n in range(1, 3):
		insert({"doctype": "KT AutoInc", "title": f"AutoInc {n}"}, ts(13, n))


# Nama berbentuk uuid7 (48 bit milidetik 1 Des 2026 14:00:0n UTC, versi 7, varian RFC) yang tetap, supaya isi tidak
# acak (model/naming.py:set_new_name memvalidasi nama str dengan UUID()). Kolom `name` bertipe MariaDB `uuid`.
KT_UUID = ["01a231e7-bee8-7000-8000-000000000001", "01a231e7-c2d0-7000-8000-000000000002"]


def seed_kt_uuid():
	for n, name in enumerate(KT_UUID, start=1):
		if not frappe.db.exists("KT UUID", name):
			insert({"doctype": "KT UUID", "title": f"UUID {n}"}, ts(14, n), name=name)


def seed_shared_write():
	"""M3-D16 (d): `kto-admin-4` (KT Owned milik Administrator) dan `ktt-shared-1` (KT Types dengan field mask dan
	permlevel 2 terisi), keduanya di-share `write` ke user_limited (share.py:add_docshare; DocShare.after_insert menulis
	Comment `Shared`). Timestamp DocShare dan Comment ditetapkan sesudahnya."""
	from frappe.share import add_docshare

	if not frappe.db.exists("KT Owned", "kto-admin-4"):
		insert({"doctype": "KT Owned", "title": "Owned admin 4", "qty": 10}, ts(15, 1), name="kto-admin-4")
	if not frappe.db.exists("KT Types", "ktt-shared-1"):
		insert(
			{
				"doctype": "KT Types",
				"title": "Types shared 1",
				"kind": "Alpha",
				"flag": 1,
				"count": 5,
				"ratio": 0.5,
				"amount": 100,
				"posting_date": "2026-12-02",
				"posting_dt": "2026-12-02 10:00:00",
				"ref_simple": "kt-simple-seed-1",
				"email": "shared@example.com",
				"hidden_amount": 4321.5,
				"masked_note": "rahasia bersama",
				"tags": [],
			},
			ts(15, 2),
			name="ktt-shared-1",
		)

	for n, (doctype, name) in enumerate([("KT Owned", "kto-admin-4"), ("KT Types", "ktt-shared-1")], start=1):
		filters = {"share_doctype": doctype, "share_name": name, "user": LIMITED}
		if frappe.db.exists("DocShare", filters):
			continue
		share = add_docshare(doctype, name, LIMITED, write=1, flags={"ignore_share_permission": True})
		db_set("DocShare", share.name, {"creation": ts(16, n), "modified": ts(16, n)})
		comment = frappe.db.get_value(
			"Comment", {"reference_doctype": doctype, "reference_name": name, "comment_type": "Shared"}
		)
		db_set("Comment", comment, {"creation": ts(16, 10 + n), "modified": ts(16, 10 + n)})


def seed_naming_rule():
	"""Satu Document Naming Rule untuk KT Rule (autoname hash): prefix `KTR-`, 4 digit, kondisi `category = Rule`
	(core/doctype/document_naming_rule/document_naming_rule.py:apply). Kategori `Plain` jatuh ke hash."""
	name = "kt-rule-naming"
	if frappe.db.exists("Document Naming Rule", name):
		return
	insert(
		{
			"doctype": "Document Naming Rule",
			"document_type": "KT Rule",
			"prefix": "KTR-",
			"prefix_digits": 4,
			"priority": 1,
			"conditions": [{"field": "category", "condition": "=", "value": "Rule"}],
		},
		ts(17, 1),
		name=name,
		reqd=(),
	)


# ===============================================================================================================
# Fixture v4: data uji M4 (docs/m4/plan.md S2, acceptance.md 5.5 F1-F12, boot.md 5.4 B1-B12, list.md 5.4,
# files.md 5.4, realtime.md 5.4, www.md 5.4 W1-W2). DocType baru di modul `Karat Fixtures V4`
# (`karat_fixtures_v4/doctype/*`) dan dokumen `Sidebar` standar `KT Sidebar` (`karat_fixtures/sidebar/kt_sidebar`).
#
# Seed v1-v3 tidak disentuh: nama, creation, counter tabSeries (`""` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7), sequence
# `kt_autoinc_id_seq`, dan counter DNR `kt-rule-naming`. Semua nama seed v4 berawalan `kt4-` (kecuali dokumen yang namanya
# ditentukan upstream: Workspace = label, Custom Workspace = workspace, List View Settings = DocType, Website Route
# Meta = route, Tag = teks tag, Notification Settings = user). DocType baru tidak memakai tabSeries atau sequence.
# Timestamp kelompok 18-23 (jam 18-23 pada 1 Des 2026), unik per dokumen induk. Baris efek samping upstream (Comment
# lampiran/assign/share, DocShare, Tag Link, File lampiran remote, Custom Sidebar, Dock, Module Def) diberi timestamp
# dan, bila bernama hash, nama tetap sesudahnya (`fix_rows`), supaya isi tidak bergantung waktu pemasangan.

PERM2 = "user_perm2@example.com"
NOSETTINGS = "user_nosettings@example.com"
V4_MODULE = "Karat Fixtures V4"

# PNG 1x1 RGBA transparan (68 byte, zlib level 9), untuk F4 (thumbnail/gambar).
PIXEL_PNG = bytes.fromhex(
	"89504e470d0a1a0a0000000d4948445200000001000000010806000000"
	"1f15c4890000000b4944415478da636000020000050001e9fadcd80000000049454e44ae426082"
)


def seed_v4():
	ensure_encryption_key()
	seed_v4_users()
	seed_v4_docs()
	seed_v4_files()
	seed_v4_desk_items()
	seed_v4_naming_rules()
	seed_v4_navigation()
	seed_v4_layers()
	seed_v4_misc()
	fix_v4_side_rows()
	fix_v4_children()
	frappe.db.commit()
	# Nama Dock/Custom Sidebar/Comment/DocShare diganti lewat SQL (fix_v4_side_rows), padahal cache Redis
	# (`dock_layers`, dokumen ter-cache, bootinfo) sudah memegang nama hash lama: tanpa ini boot Desk pertama gagal
	# "Dock <hash> not found" (dock.py:get_dock -> get_cached_doc) sampai cache dikosongkan.
	frappe.clear_cache()


def seed_v4_users():
	"""`user_perm2` (KT User, User Permission KT Submittable/KT Titled, block_modules Website, time_zone W2) dan
	`user_nosettings` (KT User, Notification Settings dihapus sesudah dibuat; M4-D4 g)."""
	users = [
		(PERM2, "User Perm2", ts(18, 1), {"time_zone": "Asia/Makassar", "block_modules": [{"module": "Website"}]}),
		(NOSETTINGS, "User NoSettings", ts(18, 2), {}),
	]
	for email, first_name, when, extra in users:
		if frappe.db.exists("User", email):
			continue
		insert(
			{
				"doctype": "User",
				"email": email,
				"first_name": first_name,
				"send_welcome_email": 0,
				"new_password": PASSWORD,
				"roles": [{"role": ROLE}],
				**extra,
			},
			when,
			reqd=(),
		)
		# User.after_insert membuat Notification Settings (core/doctype/user/user.py:after_insert ->
		# create_notification_settings). Timestamp ditetapkan; milik user_nosettings dihapus (boot pertama membuatnya
		# lagi dan commit, boot.py:get_notification_settings).
		if frappe.db.exists("Notification Settings", email):
			if email == NOSETTINGS:
				# Baris child ikut dihapus; tanpa ini insert ulang saat boot pertama menggandakan baris child.
				for df in frappe.get_meta("Notification Settings").get_table_fields():
					frappe.db.delete(df.options, {"parent": email, "parenttype": "Notification Settings"})
				frappe.db.delete("Notification Settings", {"name": email})
			else:
				db_set("Notification Settings", email, {"creation": when, "modified": when})

	for n, (allow, for_value) in enumerate(
		[("KT Submittable", "KTS-00004"), ("KT Titled", "kt-titled-1")], start=1
	):
		if frappe.db.exists("User Permission", {"user": PERM2, "allow": allow, "for_value": for_value}):
			continue
		insert(
			{
				"doctype": "User Permission",
				"user": PERM2,
				"allow": allow,
				"for_value": for_value,
				"apply_to_all_doctypes": 1,
			},
			ts(18, 10 + n),
			reqd=(),
		)


KT4_DOCS = [
	# (doctype, name, owner, values)
	("KT Restricted", "kt4-restricted-1", "Administrator", {"title": "Restricted 1"}),
	(
		"KT Attach",
		"kt4-attach-1",
		"Administrator",
		{
			"title": "Attach draft 1",
			"attach": "https://example.com/files/kt4-remote-1.pdf",
			"simple": "kt-simple-seed-1",
			"restricted": "kt4-restricted-1",
			"tree": "tree-a",
			"masked_amount": 1234.5,
			"rows": [{"file": "https://example.com/files/kt4-row-1.txt", "note": "baris 1"}],
		},
	),
	(
		"KT Attach",
		"kt4-attach-2",
		LIMITED,
		{
			"title": "Attach submitted 1",
			"attach": "https://example.com/files/kt4-remote-2.pdf",
			"simple": "kt-simple-seed-2",
			"tree": "tree-b",
			"masked_amount": 99.5,
			"docstatus": 1,
			"rows": [],
		},
	),
	("KT Attach Public", "kt4-attach-public-1", "Administrator", {"title": "Attach public 1"}),
	("KT Sub Hash", "kt4-subhash-1", "Administrator", {"title": "Sub hash draft 1", "amount": 10}),
	("KT Sub Hash", "kt4-subhash-2", LIMITED, {"title": "Sub hash submitted 1", "amount": 20, "docstatus": 1}),
	("KT Sub NoSubmit", "kt4-nosubmit-1", "Administrator", {"title": "NoSubmit draft 1", "amount": 1}),
	("KT Sub NoSubmit", "kt4-nosubmit-2", LIMITED, {"title": "NoSubmit draft 2", "amount": 2}),
	("KT Sub NoSubmit", "kt4-nosubmit-3", "Administrator", {"title": "NoSubmit submitted 1", "amount": 3, "docstatus": 1}),
	(
		"KT Link V4",
		"kt4-link-1",
		"Administrator",
		{
			"title": "Link aktif",
			"enabled": 1,
			"any_simple": "kt-simple-seed-3",
			"titled": "kt-titled-1",
			"submittable": "KTS-00004",
			"rows": [{"any_simple": "kt-simple-seed-3", "note": "baris"}],
			"tags": [{"any_simple": "kt-simple-seed-2"}],
		},
	),
	("KT Link V4", "kt4-link-2", "Administrator", {"title": "Link nonaktif", "enabled": 0, "link_v4": "kt4-link-1"}),
	("KT Owned Export", "kt4-ownexp-admin-1", "Administrator", {"title": "Owned export admin 1", "qty": 1}),
	("KT Owned Export", "kt4-ownexp-limited-1", LIMITED, {"title": "Owned export limited 1", "qty": 2}),
	("KT Read Only", "kt4-readonly-1", "Administrator", {"title": "Read only 1"}),
	(
		"KT Validate",
		"kt4-validate-1",
		"Administrator",
		{
			"title": "Validate v4 share",
			"kt_simple": "kt-simple-seed-1",
			"posting_date": "2026-12-03",
			"posting_dt": "2026-12-03 10:00:00",
			"start_time": "09:00:00",
			"requested_by": "Administrator",
			"rate": 1000.5,
			"code": "KTV-401",
			"fixed_on": "2026-12-03",
			"items": [],
			"tags": [],
			"fixed_tags": [],
		},
	),
	("KT Simple", "kt4-simple-tag-1", "Administrator", {"title": "Tag satu", "qty": 1}),
	("KT Simple", "kt4-simple-tag-2", "Administrator", {"title": "Tag dua", "qty": 2}),
	("KT Simple", "kt4-simple-tag-3", LIMITED, {"title": "Tag tiga", "qty": 3}),
]


def seed_v4_docs():
	for n, (doctype, name, owner, values) in enumerate(KT4_DOCS, start=1):
		if not frappe.db.exists(doctype, name):
			insert({"doctype": doctype, **values}, ts(19, n), owner=owner, name=name)
	# Raw (lewat db) supaya kedua jalur pemasangan menyimpan teks yang sama (lihat docstring modul).
	db_set("KT Attach", "kt4-attach-1", {"notes": "<p>Catatan <b>lampiran</b></p>"})
	# image_field KT Link V4 menunjuk berkas F4; lewat db supaya hook attach_files_to_document tidak melampirkannya.
	db_set("KT Link V4", "kt4-link-1", {"image": "/files/kt4-pixel.png"})
	# F12: hanya lewat set_single_value (tanpa baris `name` dan `modified` di tabSingles).
	if not frappe.db.get_single_value("KT Single V4", "title"):
		frappe.db.set_single_value("KT Single V4", {"title": "Single V4", "count": 7}, update_modified=False)


# F4: berkas di disk. (nama File, file_name, privat, owner, lampiran (doctype, name) atau None, folder, isi)
KT4_FILES = [
	("kt4-file-public", "kt4-public.txt", 0, "Administrator", ("KT Attach", "kt4-attach-1"), None, b"kt4 berkas publik\n"),
	("kt4-file-private", "kt4-private.txt", 1, "Administrator", ("KT Attach", "kt4-attach-1"), None, b"kt4 berkas privat\n"),
	(
		"kt4-file-restricted",
		"kt4-restricted.txt",
		1,
		"Administrator",
		("KT Restricted", "kt4-restricted-1"),
		None,
		b"kt4 berkas privat KT Restricted\n",
	),
	("kt4-file-admin-only", "kt4-admin-only.txt", 1, "Administrator", None, None, b"kt4 privat milik Administrator\n"),
	("kt4-file-limited", "kt4-limited.txt", 1, LIMITED, None, None, b"kt4 privat milik user_limited\n"),
	("kt4-file-pixel", "kt4-pixel.png", 0, "Administrator", None, "Home/kt4-folder", PIXEL_PNG),
]


def seed_v4_files():
	if not frappe.db.exists("File", "Home/kt4-folder"):
		insert(
			{"doctype": "File", "file_name": "kt4-folder", "is_folder": 1, "folder": "Home"},
			ts(20, 1),
			reqd=(),
		)
	for n, (name, file_name, private, owner, attached, folder, content) in enumerate(KT4_FILES, start=2):
		if frappe.db.exists("File", name):
			continue
		values = {"doctype": "File", "file_name": file_name, "is_private": private, "content": content}
		if attached:
			values.update({"attached_to_doctype": attached[0], "attached_to_name": attached[1]})
		if folder:
			values["folder"] = folder
		insert(values, ts(20, n), owner=owner, name=name, reqd=())


def seed_v4_naming_rules():
	"""F5-F7: DNR hanya di DocType baru (counter 0). Kondisi yang ditolak `validate_fields_in_conditions`
	(document_naming_rule.py, field harus ada di meta: `docstatus`, `Category`, `a,b`) ditulis lewat db sesudah insert."""
	rules = [
		# (nama, DocType, prefix, prioritas, kondisi valid, kondisi mentah (ditulis lewat db))
		("kt4-dnr-table", "KT Rule V4", "KT4T-", 4, [("category", "=", "Table"), ("rows", "!=", "kt4-none")], []),
		("kt4-dnr-json", "KT Rule V4", "KT4J-", 3, [("category", "=", "Json"), ("payload", "=", '{"k": 1}')], []),
		("kt4-dnr-repr", "KT Rule V4", "KT4R-", 2, [("category", "=", "Json"), ("code", "=", "{'k': 1}")], []),
		("kt4-dnr-when", "KT Rule V4", "KT4W-", 1, [("category", "=", "When"), ("when", ">", "2026-01-01 00:00:00")], []),
		("kt4-dnr-err", "KT Rule Err", "KT4E-", 1, [], [("docstatus", ">", "0")]),
		("kt4-dnr-upper", "KT Rule Col", "KT4U-", 1, [], [("Category", "=", "Upper")]),
		("kt4-dnr-comma", "KT Rule Comma", "KT4K-", 1, [], [("a,b", "=", "x")]),
	]
	for n, (name, doctype, prefix, priority, conditions, raw) in enumerate(rules, start=1):
		if frappe.db.exists("Document Naming Rule", name):
			continue
		placeholder = [("title", "=", "kt4-placeholder")] * len(raw)
		insert(
			{
				"doctype": "Document Naming Rule",
				"document_type": doctype,
				"prefix": prefix,
				"prefix_digits": 4,
				"priority": priority,
				"conditions": [
					{"field": f, "condition": c, "value": v} for f, c, v in conditions + placeholder
				],
			},
			ts(21, n),
			name=name,
			reqd=(),
		)
		rows = frappe.get_all(
			"Document Naming Rule Condition", {"parent": name}, ["name", "idx"], order_by="idx asc"
		)
		for row, (f, c, v) in zip(rows[len(conditions) :], raw, strict=True):
			db_set("Document Naming Rule Condition", row.name, {"field": f, "condition": c, "value": v})


KT4_REPORT_JSON = (
	'{"columns": [["name", "KT Simple"], ["title", "KT Simple"], ["qty", "KT Simple"]], "filters": [], '
	'"order_by": "`tabKT Simple`.`creation` desc", "add_totals_row": 0}'
)
KT4_SVG_STROKE = (
	'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" '
	'stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/>'
	'<path d="M12 8v8"/></svg>'
)
KT4_SVG_PLAIN = (
	'<svg id="kt4-plain" width="16" height="16" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg">'
	'<rect x="2" y="2" width="12" height="12" fill="#2490ef"/></svg>'
)


def seed_v4_desk_items():
	"""B4-B6, B10, B11 (boot.md 5.4), list.md 5.4 butir 6-7, www.md 5.4 butir 1."""
	items = [
		# Report Builder non-standar (list 5.4 butir 6, boot B4).
		(
			"Report",
			"kt4-report-admin",
			"Administrator",
			{
				"report_name": "kt4-report-admin",
				"ref_doctype": "KT Simple",
				"report_type": "Report Builder",
				"is_standard": "No",
				"module": "Karat Fixtures",
				"json": KT4_REPORT_JSON,
				"roles": [{"role": ROLE}],
			},
		),
		(
			"Report",
			"kt4-report-limited",
			LIMITED,
			{
				"report_name": "kt4-report-limited",
				"ref_doctype": "KT Simple",
				"report_type": "Report Builder",
				"is_standard": "No",
				"module": "Karat Fixtures",
				"json": KT4_REPORT_JSON,
			},
		),
		(
			"Report",
			"kt4-report-norole",
			"Administrator",
			{
				"report_name": "kt4-report-norole",
				"ref_doctype": "KT Simple",
				"report_type": "Report Builder",
				"is_standard": "No",
				"module": "Karat Fixtures",
				"json": KT4_REPORT_JSON,
			},
		),
		# B5: Custom Role untuk Report tanpa role.
		(
			"Custom Role",
			"kt4-custom-role",
			"Administrator",
			{"report": "kt4-report-norole", "roles": [{"role": ROLE}]},
		),
		# B1/B6: Number Card dan Dashboard Chart (Document Type) atas KT Simple dan Error Log.
		(
			"Number Card",
			"kt4-card-simple",
			"Administrator",
			{
				"label": "kt4-card-simple",
				"type": "Document Type",
				"document_type": "KT Simple",
				"function": "Count",
				"is_public": 1,
				"module": "Karat Fixtures",
				"filters_json": "[]",
				"dynamic_filters_json": "[]",
				"show_percentage_stats": 1,
				"stats_time_interval": "Daily",
			},
		),
		(
			"Number Card",
			"kt4-card-errorlog",
			"Administrator",
			{
				"label": "kt4-card-errorlog",
				"type": "Document Type",
				"document_type": "Error Log",
				"function": "Count",
				"is_public": 1,
				"module": "Karat Fixtures",
				"filters_json": "[]",
				"dynamic_filters_json": "[]",
				"show_percentage_stats": 1,
				"stats_time_interval": "Daily",
			},
		),
		(
			"Dashboard Chart",
			"kt4-chart-simple",
			"Administrator",
			{
				"chart_name": "kt4-chart-simple",
				"chart_type": "Group By",
				"document_type": "KT Simple",
				"group_by_based_on": "status",
				"group_by_type": "Count",
				"type": "Bar",
				"is_public": 1,
				"module": "Karat Fixtures",
				"filters_json": "[]",
				"dynamic_filters_json": "[]",
				"timespan": "Last Year",
				"time_interval": "Yearly",
			},
		),
		(
			"Dashboard Chart",
			"kt4-chart-errorlog",
			"Administrator",
			{
				"chart_name": "kt4-chart-errorlog",
				"chart_type": "Count",
				"document_type": "Error Log",
				"based_on": "creation",
				"timeseries": 1,
				"type": "Line",
				"is_public": 1,
				"module": "Karat Fixtures",
				"filters_json": "[]",
				"dynamic_filters_json": "[]",
				"timespan": "Last Year",
				"time_interval": "Monthly",
			},
		),
		(
			"Dashboard",
			"kt4-dashboard",
			"Administrator",
			{
				"dashboard_name": "kt4-dashboard",
				"module": "Karat Fixtures",
				"is_standard": 0,
				"charts": [{"chart": "kt4-chart-simple", "width": "Full"}],
				"cards": [{"card": "kt4-card-simple"}],
			},
		),
		# B1: Custom HTML Block ber-role.
		(
			"Custom HTML Block",
			"kt4-html-user",
			"Administrator",
			{"html": '<div class="kt4-block">Blok KT User</div>', "roles": [{"role": ROLE}]},
		),
		(
			"Custom HTML Block",
			"kt4-html-admin",
			"Administrator",
			{"html": '<div class="kt4-block">Blok System Manager</div>', "roles": [{"role": "System Manager"}]},
		),
		# B10: Custom Icon dengan dan tanpa `stroke`.
		("Custom Icon", "kt4-icon-stroke", "Administrator", {"icon_name": "kt4-icon-stroke", "svg": KT4_SVG_STROKE}),
		("Custom Icon", "kt4-icon-plain", "Administrator", {"icon_name": "kt4-icon-plain", "svg": KT4_SVG_PLAIN}),
		# B11: Letter Head non-default dan Web Form `key_required` + `allow_edit` terbit.
		(
			"Letter Head",
			"kt4-letter-head",
			"Administrator",
			{
				"letter_head_name": "kt4-letter-head",
				"source": "HTML",
				"footer_source": "HTML",
				"content": "<p>KT4 Letter Head</p>",
				"footer": "<p>KT4 footer</p>",
				"is_default": 0,
			},
		),
		(
			"Web Form",
			"kt4-web-form",
			"Administrator",
			{
				"title": "KT4 Web Form",
				"route": "kt4-web-form",
				"doc_type": "KT Simple",
				"module": "Karat Fixtures",
				"is_standard": 0,
				"published": 1,
				"key_required": 1,
				"allow_edit": 1,
				"web_form_fields": [{"fieldname": "title", "fieldtype": "Data", "label": "Title", "reqd": 1}],
			},
		),
		# list 5.4 butir 7.
		(
			"List View Settings",
			"KT Link V4",
			"Administrator",
			{"disable_count": 1, "disable_comment_count": 1},
		),
		# www.md 5.4 butir 1 (W1).
		(
			"Website Route Meta",
			"me",
			"Administrator",
			{"meta_tags": [{"key": "description", "value": "Halaman akun fixture KT4"}]},
		),
	]
	for n, (doctype, name, owner, values) in enumerate(items, start=1):
		if frappe.db.exists(doctype, name):
			continue
		insert({"doctype": doctype, **values}, ts(21, 20 + n), owner=owner, name=name, reqd=(), keep=("svg", "html"))
	# B4: Report tanpa role (Report.before_insert -> set_doctype_roles mengisinya dari DocPerm KT Simple).
	frappe.db.delete("Has Role", {"parenttype": "Report", "parent": "kt4-report-norole"})


def workspace_content(blocks):
	return frappe.as_json(
		[{"id": f"kt4w{n:06d}", "type": kind, "data": {**data, "col": col}} for n, (kind, data, col) in enumerate(blocks, 1)],
		indent=None,
	)


def seed_v4_navigation():
	"""B1-B2, B7 (Custom Workspace). Workspace non-standar dibuat seed (Workspace standar harus berkas app:
	model/sync.py:remove_orphan_entities). `KT Workspace` tanpa chart supaya membukanya di oracle hidup tidak menulis
	Dashboard Settings (M4-D4 b); chart ada di `KT Workspace Charts`."""
	workspaces = [
		(
			"KT Workspace",
			ts(22, 1),
			"Administrator",
			{
				"title": "KT Workspace",
				"label": "KT Workspace",
				"module": "Karat Fixtures",
				"public": 1,
				"icon": "box",
				"sequence_id": 60,
				"hide_custom": 0,
				"shortcuts": [
					{
						"type": "DocType",
						"link_to": "KT Simple",
						"label": "KT Simple",
						"doc_view": "List",
						"stats_filter": '{"status": "Open"}',
						"color": "Blue",
						"format": "{} Open",
					},
					{"type": "DocType", "link_to": "KT Submittable", "label": "KT Submittable", "doc_view": "List"},
					{"type": "DocType", "link_to": "DocType", "label": "DocType", "doc_view": "List"},
				],
				"links": [
					{"type": "Card Break", "label": "KT Cards"},
					{"type": "Link", "label": "KT Simple", "link_type": "DocType", "link_to": "KT Simple", "onboard": 1},
					{
						"type": "Link",
						"label": "KT Parent",
						"link_type": "DocType",
						"link_to": "KT Parent",
						"dependencies": "KT Simple",
					},
					{"type": "Link", "label": "Error Log", "link_type": "DocType", "link_to": "Error Log"},
					{"type": "Link", "label": "kt4-report-admin", "link_type": "Report", "link_to": "kt4-report-admin"},
				],
				"quick_lists": [
					{
						"document_type": "KT Simple",
						"label": "KT Simple Terbuka",
						"quick_list_filter": '[["KT Simple","status","=","Open",false]]',
					}
				],
				"number_cards": [
					{"number_card_name": "kt4-card-simple", "label": "kt4-card-simple"},
					{"number_card_name": "kt4-card-errorlog", "label": "kt4-card-errorlog"},
				],
				"custom_blocks": [
					{"custom_block_name": "kt4-html-user", "label": "kt4-html-user"},
					{"custom_block_name": "kt4-html-admin", "label": "kt4-html-admin"},
				],
				"content": workspace_content(
					[
						("header", {"text": "KT Workspace"}, 12),
						("shortcut", {"shortcut_name": "KT Simple"}, 3),
						("shortcut", {"shortcut_name": "KT Submittable"}, 3),
						("shortcut", {"shortcut_name": "DocType"}, 3),
						("spacer", {}, 12),
						("card", {"card_name": "KT Cards"}, 4),
						("quick_list", {"quick_list_name": "KT Simple Terbuka"}, 4),
						("number_card", {"number_card_name": "kt4-card-simple"}, 4),
						("number_card", {"number_card_name": "kt4-card-errorlog"}, 4),
						("custom_block", {"custom_block_name": "kt4-html-user"}, 6),
						("custom_block", {"custom_block_name": "kt4-html-admin"}, 6),
					]
				),
			},
		),
		(
			"KT Workspace Charts",
			ts(22, 2),
			"Administrator",
			{
				"title": "KT Workspace Charts",
				"label": "KT Workspace Charts",
				"module": "Karat Fixtures",
				"public": 1,
				"icon": "chart-line",
				"sequence_id": 61,
				"charts": [
					{"chart_name": "kt4-chart-simple", "label": "kt4-chart-simple"},
					{"chart_name": "kt4-chart-errorlog", "label": "kt4-chart-errorlog"},
				],
				"content": workspace_content(
					[("chart", {"chart_name": "kt4-chart-simple"}, 6), ("chart", {"chart_name": "kt4-chart-errorlog"}, 6)]
				),
			},
		),
		(
			"KT Role Workspace",
			ts(22, 3),
			"Administrator",
			{
				"title": "KT Role Workspace",
				"label": "KT Role Workspace",
				"module": "Karat Fixtures",
				"public": 1,
				"icon": "users",
				"sequence_id": 62,
				"roles": [{"role": ROLE}],
				"shortcuts": [{"type": "DocType", "link_to": "KT Simple", "label": "KT Simple", "doc_view": "List"}],
				"content": workspace_content([("shortcut", {"shortcut_name": "KT Simple"}, 4)]),
			},
		),
		(
			f"KT Private-{LIMITED}",
			ts(22, 4),
			LIMITED,
			{
				"title": "KT Private",
				"label": f"KT Private-{LIMITED}",
				"module": "Karat Fixtures",
				"public": 0,
				"for_user": LIMITED,
				"icon": "lock",
				"sequence_id": 63,
				"shortcuts": [{"type": "DocType", "link_to": "KT Simple", "label": "KT Simple", "doc_view": "List"}],
				"content": workspace_content([("shortcut", {"shortcut_name": "KT Simple"}, 4)]),
			},
		),
	]
	for name, when, owner, values in workspaces:
		if not frappe.db.exists("Workspace", name):
			insert({"doctype": "Workspace", **values}, when, owner=owner, reqd=())

	custom = [
		("Printing", ts(22, 11), {"workspace": "Printing", "visibility": "Hidden"}),
		(
			"Email",
			ts(22, 12),
			{"workspace": "Email", "visibility": "Inherit", "icon": "mail-open", "override_sequence": 1, "sequence_id": 2},
		),
	]
	for name, when, values in custom:
		if not frappe.db.exists("Custom Workspace", name):
			insert({"doctype": "Custom Workspace", **values}, when, reqd=())


def arranged(items, changes):
	"""Salinan baris arrangement dengan perubahan per `key` (dict field) atau `None` untuk dibuang."""
	out = []
	for item in items:
		change = changes.get(item.get("key"), {})
		if change is None:
			continue
		out.append({**item, **change})
	return out


def seed_v4_layers():
	"""B7-B8: layer Custom Sidebar dan Dock situs dan `user_perm2`, lewat API simpan upstream yang dipakai Desk
	(desk/doctype/custom_sidebar/custom_sidebar.py:save_site_sidebar/save_sidebar_customization,
	desk/doctype/dock/dock.py:save_site_dock/save_user_dock), sehingga bentuk barisnya sama dengan hasil editor."""
	from frappe.desk.doctype.custom_sidebar import custom_sidebar
	from frappe.desk.doctype.dock import dock

	if not frappe.db.exists("Custom Sidebar", {"sidebar": "KT Sidebar", "user": ["is", "not set"]}):
		items = custom_sidebar.get_site_sidebar_layer(sidebar="KT Sidebar")
		custom_sidebar.save_site_sidebar(
			sidebar="KT Sidebar",
			items=arranged(
				items,
				{"Link|DocType|KT Simple||": {"label": "KT Simple Situs"}, "Link|DocType|ToDo||": {"hidden": 1}},
			),
		)
	if not frappe.db.exists("Dock", {"app": "frappe", "user": ["is", "not set"], "standard": 0}):
		rows = dock.resolve_app_dock("frappe", gated=False)
		dock.save_site_dock("frappe", [{**r, "hidden": 1} if r.get("link_to") == "Geo" else r for r in rows])

	user = frappe.session.user
	build_desk_view_caches()
	try:
		frappe.set_user(PERM2)
		if not frappe.db.exists("Custom Sidebar", {"sidebar": "KT Sidebar", "user": PERM2}):
			items = custom_sidebar.get_user_sidebar_layer(sidebar="KT Sidebar")
			first, rest = items[:1], items[1:]
			mine = arranged(
				rest + first,
				{
					"Link|DocType|KT Validate||": {"hidden": 1},
					"Link|DocType|KT Submittable||": {"label": "Submittable Saya"},
				},
			)
			mine.append(
				{"added": 1, "type": "Link", "link_type": "DocType", "link_to": "KT Owned Export", "label": "KT Owned Export"}
			)
			custom_sidebar.save_sidebar_customization(sidebar="KT Sidebar", items=mine)
		if not frappe.db.exists("Dock", {"app": "frappe", "user": PERM2}):
			rows = dock.resolve_app_dock("frappe")
			system = [r for r in rows if r.get("link_to") == "System"]
			dock.save_user_dock("frappe", system + [r for r in rows if r.get("link_to") != "System"])
	finally:
		frappe.set_user(user)


def build_desk_view_caches():
	"""Isi cache `domain_restricted_doctypes`/`domain_restricted_pages` di luar flag patch.

	cache_manager.py:build_domain_restricted_doctype_cache/build_domain_restricted_page_cache mengembalikan None
	selama `in_patch`/`in_migrate`/`in_install`, sehingga DeskViews.restricted_doctypes kosong dan
	desk/utils.py:is_item_allowed menyaring semua item DocType/Page dari layer user (custom_sidebar.py:resolved_for).
	Tanpa ini layer `user_perm2` yang disimpan lewat `bench migrate` kehilangan baris hidden/relabel, padahal lewat
	editor Desk barisnya tersimpan."""
	from frappe.cache_manager import build_domain_restricted_doctype_cache, build_domain_restricted_page_cache

	flags = ("in_patch", "in_install", "in_migrate", "in_import", "in_setup_wizard")
	saved = {f: frappe.flags.get(f) for f in flags}
	try:
		for f in flags:
			frappe.flags[f] = False
		build_domain_restricted_doctype_cache()
		build_domain_restricted_page_cache()
	finally:
		frappe.flags.update(saved)


def seed_v4_misc():
	"""list.md 5.4 butir 5 (`_user_tags`, ToDo System User dan Website User) dan butir 9 (DocShare satu KT Validate ke
	user_limited; share.py:add_docshare menulis Comment `Shared`)."""
	from frappe.desk.doctype.tag.tag import add_tag
	from frappe.share import add_docshare

	if not frappe.db.exists("DocShare", {"share_doctype": "KT Validate", "share_name": "kt4-validate-1"}):
		add_docshare("KT Validate", "kt4-validate-1", LIMITED, read=1, flags={"ignore_share_permission": True})
	for tag, name in [("kt4-tag-a", "kt4-simple-tag-1"), ("kt4-tag-b", "kt4-simple-tag-1"), ("kt4-tag-a", "kt4-simple-tag-2")]:
		add_tag(tag, "KT Simple", name)
	todos = [
		("kt4-todo-1", "Administrator", "kt4-simple-tag-1", "kt4 todo Administrator"),
		("kt4-todo-2", WEBSITE, "kt4-simple-tag-2", "kt4 todo user_website"),
	]
	for n, (name, allocated_to, reference, description) in enumerate(todos, start=1):
		if frappe.db.exists("ToDo", name):
			continue
		insert(
			{
				"doctype": "ToDo",
				"allocated_to": allocated_to,
				"assigned_by": "Administrator",
				"reference_type": "KT Simple",
				"reference_name": reference,
				"description": description,
				"status": "Open",
				"priority": "Medium",
				"date": "2026-12-31",
			},
			ts(20, 20 + n),
			name=name,
			reqd=(),
		)


# Baris efek samping: (DocType, filter SQL, prefix nama baru atau None bila nama tetap). Urutan diberi oleh
# (creation, name) saat pemasangan; isinya deterministik karena seed berurutan.
V4_USERS_SQL = f"('{PERM2}', '{NOSETTINGS}')"
V4_SIDE_ROWS = [
	("File", "attached_to_name like 'kt4-%%' and name not like 'kt4-%%'", "kt4-file-remote-"),
	# Comment `Shared` dan DocShare User ke dirinya sendiri: User.on_update -> share_with_self (user.py).
	(
		"Comment",
		f"reference_name like 'kt4-%%' or (reference_doctype = 'User' and reference_name in {V4_USERS_SQL})",
		"kt4-comment-",
	),
	(
		"DocShare",
		f"share_name like 'kt4-%%' or (share_doctype = 'User' and share_name in {V4_USERS_SQL})",
		"kt4-share-",
	),
	("Tag Link", "document_name like 'kt4-%%'", "kt4-taglink-"),
	("Tag", "name like 'kt4-%%'", None),
	("Custom Sidebar", "sidebar = 'KT Sidebar' or user = 'user_limited@example.com'", "kt4-layer-"),
	("Dock", "standard = 0", "kt4-dock-"),
	# `Private`: dibuat saat workspace privat pertama disimpan (shell Private, boot.md 5.4 butir 2).
	("Module Def", "name in ('Karat Fixtures V4', 'Private')", None),
	# time_zone user baru: User.on_update -> frappe.defaults.set_default (user.py).
	("DefaultValue", f"parent in {V4_USERS_SQL} and defkey = 'time_zone'", "kt4-default-"),
]


def fix_v4_side_rows():
	for k, (doctype, where, prefix) in enumerate(V4_SIDE_ROWS):
		rows = frappe.db.sql(f"select name from `tab{doctype}` where {where} order by creation, name", pluck=True)
		for n, name in enumerate(rows, start=1):
			when = ts(23, k * 100 + n)
			new = f"{prefix}{n}" if prefix and not name.startswith(prefix) else name
			frappe.db.sql(
				f"update `tab{doctype}` set name=%s, creation=%s, modified=%s where name=%s", (new, when, when, name)
			)
			if new != name:
				frappe.db.sql(
					"update `tabSidebar Item` set parent=%s where parenttype=%s and parent=%s", (new, doctype, name)
				)
				frappe.db.sql("update `tabDock Item` set parent=%s where parenttype=%s and parent=%s", (new, doctype, name))


# Induk v4 yang child-nya ditambahkan hook upstream sesudah timestamp induk ditetapkan (Has Role Report dari
# report.py:set_doctype_roles, User Social Login dari user.py:validate, Notification Type Preference, Sidebar Item
# layer, Dock Item): creation/modified child disamakan dengan induknya. Nama child tetap hash (tidak dirujuk uji).
V4_CHILD_PARENTS = [
	("User", f"p.name in {V4_USERS_SQL}"),
	("Notification Settings", f"p.name in {V4_USERS_SQL}"),
	("Report", "p.name like 'kt4-%%'"),
	("Custom Sidebar", "p.name like 'kt4-layer-%%'"),
	("Dock", "p.name like 'kt4-dock-%%'"),
]


def fix_v4_children():
	for parent_doctype, where in V4_CHILD_PARENTS:
		for df in frappe.get_meta(parent_doctype).get_table_fields():
			frappe.db.sql(
				f"""update `tab{df.options}` c join `tab{parent_doctype}` p on p.name = c.parent
				set c.creation = p.creation, c.modified = p.modified
				where c.parenttype = %s and c.parentfield = %s and ({where})""",
				(parent_doctype, df.fieldname),
			)


# ===============================================================================================================
# Fixture v5: data uji M5 (docs/m5/plan.md U1 F1-F12 dan tahap S4; acceptance.md 5.3.1, customize.md 5.4, users.md
# 5.4, timeline.md 5.4, auth.md 5.4, jobs.md 5.4). DocType baru di modul `Karat Fixtures V5`
# (`karat_fixtures_v5/doctype/*`, semua bernama hash, controller `pass`). Pilihan rincian dan alasannya:
# docs/m5/handoff-s04.md bagian 1.
#
# Seed v1-v4 tidak disentuh: nama, isi, creation, counter tabSeries (`""` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7),
# sequence `kt_autoinc_id_seq`, dan counter DNR (`kt-rule-naming`, `kt4-dnr-*`). Tidak ada dokumen baru di DocType
# v1-v4 kecuali KT Types `kt5-badtoken` (F7, nama Prompt). Tanpa `scheduler_events`, Email Account, perubahan System
# Settings, Tag baru, seri, DNR, atau autoincrement baru. Semua nama seed berawalan `kt5-`, kecuali dokumen yang namanya
# ditentukan upstream (User = email, Role = role_name, Role Profile = role_profile, Notification Settings = user,
# Custom Field = `<dt>-<fieldname>`, Property Setter = `<dt>-<field>-<property>`, Module Def). Timestamp kelompok
# 0-23 pada 2 Des 2026 (`ts5`), unik per dokumen induk. Baris efek samping upstream (Comment Assigned/Assignment
# Completed/Shared/Attachment, DocShare, DefaultValue `time_zone`, Module Def) diberi nama dan timestamp tetap sesudahnya
# (`fix_v5_side_rows`, `fix_v5_children`). Like, Version, dan Session Default ditulis langsung (bentuk sama dengan jalur
# upstream yang disebut di masing-masing fungsi) supaya tanpa Notification Log dan sama di jalur patch maupun install.

V5_MODULE = "Karat Fixtures V5"
SYSMGR = "user_sysmgr@example.com"
LOCKOUT = "user_lockout@example.com"
FOLLOW = "user_follow@example.com"
NONOTIF = "user_nonotif@example.com"
V5_USERS = (SYSMGR, LOCKOUT, FOLLOW, NONOTIF)
V5_API_KEYS = {SYSMGR: ("ktsysmgrkey0001", "ktsysmgrsec0001")}
BASE5 = datetime(2026, 12, 2)

# F7: token Fernet untuk teks `kt5 sandi kunci lain` dengan key LAIN (urlsafe base64 dari
# b"karat-fixture-v5-other-fernetkey", waktu 1764633600, IV nol; dibuat sekali dengan cryptography
# `Fernet._encrypt_from_parts`). Dekripsi dengan ENCRYPTION_KEY gagal InvalidToken
# (utils/password.py:decrypt -> frappe.throw, auth.md 5.4 butir 2).
BADTOKEN = (
	"gAAAAABpLiwAAAAAAAAAAAAAAAAAAAAAABvOxqql6glKC3nYSR_dSWFpp3hY5QDzeYspJ4YmfBqnB9C2_fxGaDsvJeCNenZrFjOXW_LPvUmrX2gOgJJJ5oc="
)


def ts5(group: int, n: int) -> str:
	"""Timestamp unik fixture v5: kelompok = jam pada 2 Des 2026, n = detik dan mikrodetik."""
	return (BASE5 + timedelta(hours=group, seconds=n, microseconds=n)).strftime("%Y-%m-%d %H:%M:%S.%f")


def seed_v5():
	ensure_encryption_key()
	seed_v5_roles()
	seed_v5_users()
	seed_v5_groups()
	seed_v5_customize()
	seed_v5_customized()
	seed_v5_docs()
	seed_v5_badtoken()
	seed_v5_timeline()
	seed_v5_communications()
	fix_v5_side_rows()
	fix_v5_children()
	frappe.db.commit()
	# Nama Comment/DocShare diganti lewat SQL dan meta KT Customized berubah (Custom Field, Property Setter): cache
	# dokumen dan meta di Redis dibuang supaya boot dan getdoctype pertama membaca keadaan baru.
	frappe.clear_cache()


def seed_v5_roles():
	"""F4: `KT Manager` (desk_access, tanpa user dan DocPerm) dan `KT Custom Role` (`is_custom`), users.md 5.4 butir 2."""
	for n, (role, extra) in enumerate([("KT Manager", {}), ("KT Custom Role", {"is_custom": 1})], start=1):
		if frappe.db.exists("Role", role):
			continue
		insert({"doctype": "Role", "role_name": role, "desk_access": 1, **extra}, ts5(0, n), reqd=())


V5_USER_ROWS = [
	# (email, first_name, roles, extra)
	(SYSMGR, "User SysMgr", ["System Manager", ROLE], {}),
	(LOCKOUT, "User Lockout", [ROLE], {}),
	(
		FOLLOW,
		"User Follow",
		[ROLE],
		{
			"document_follow_notify": 1,
			"document_follow_frequency": "Daily",
			"follow_created_documents": 1,
			"follow_commented_documents": 1,
			"follow_liked_documents": 1,
			"follow_shared_documents": 1,
			"follow_assigned_documents": 1,
		},
	),
	(NONOTIF, "User NoNotif", [ROLE], {}),
]


def seed_v5_users():
	"""F3 `user_sysmgr` (System Manager + KT User, API key), F6 `user_lockout` (KT User, tanpa API key), F9
	`user_follow` (follow aktif) dan `user_nonotif` (Notification Settings `enabled` 0).

	User.after_insert membuat Notification Settings (core/doctype/user/user.py:after_insert ->
	create_notification_settings); semua user v5 memilikinya (timestamp tetap), supaya `/desk` pertama tidak menulis
	(boot.py:get_notification_settings, M5-D5 h). Contact dibuat job `create_contact` sesudah commit (user.py:on_update)."""
	for n, (email, first_name, roles, extra) in enumerate(V5_USER_ROWS, start=1):
		when = ts5(1, n)
		if frappe.db.exists("User", email):
			continue
		insert(
			{
				"doctype": "User",
				"email": email,
				"first_name": first_name,
				"send_welcome_email": 0,
				"new_password": PASSWORD,
				"roles": [{"role": r} for r in roles],
				**extra,
			},
			when,
			reqd=(),
		)
		if frappe.db.exists("Notification Settings", email):
			values = {"creation": when, "modified": when}
			if email == NONOTIF:
				# notification_settings.py:is_notifications_enabled membaca kolom ini (timeline.md 5.4 butir 4).
				values["enabled"] = 0
			db_set("Notification Settings", email, values)

	for user, (api_key, api_secret) in V5_API_KEYS.items():
		if frappe.db.get_value("User", user, "api_key"):
			continue
		# Sama dengan seed_users (v2): hasil generate_keys + Document._save_passwords tanpa efek samping on_update.
		db_set("User", user, {"api_key": api_key, "api_secret": "*" * len(api_secret)})
		set_encrypted_password("User", user, api_secret, "api_secret")


def seed_v5_groups():
	"""F11: Role Profile `KT Profile` (role KT User; role_profile.py:on_update mengantre update_all_users yang tanpa
	user), User Group `kt5-group` (anggota user_limited dan user_follow; mention grup), dan satu baris Session Default
	`KT Simple` di Single Session Default Settings (session_default_settings.py:get_session_default_values,
	clear_session_defaults saat logout). Baris Session Default disisipkan langsung (Single tanpa controller) supaya
	`tabSingles` tidak mendapat `modified` waktu pasang."""
	if not frappe.db.exists("Role Profile", "KT Profile"):
		insert({"doctype": "Role Profile", "role_profile": "KT Profile", "roles": [{"role": ROLE}]}, ts5(2, 1), reqd=())
	if not frappe.db.exists("User Group", "kt5-group"):
		insert(
			{"doctype": "User Group", "user_group_members": [{"user": LIMITED}, {"user": FOLLOW}]},
			ts5(2, 2),
			name="kt5-group",
			reqd=(),
		)
	if not frappe.db.exists("Session Default", "kt5-session-default-1"):
		row = frappe.get_doc(
			{
				"doctype": "Session Default",
				"parent": "Session Default Settings",
				"parenttype": "Session Default Settings",
				"parentfield": "session_defaults",
				"idx": 1,
				"ref_doctype": "KT Simple",
			}
		)
		row.name = "kt5-session-default-1"
		row.creation = row.modified = ts5(2, 3)
		row.owner = row.modified_by = "Administrator"
		row.db_insert()


KT5_LONG_TEXT = (
	"Deskripsi panjang kt5 untuk uji perubahan tipe kolom: teks ini sengaja lebih dari seratus empat puluh karakter "
	"supaya varchar(140) menolak nilai yang sudah tersimpan di tabel."
)


def seed_v5_customize():
	"""F1: KT Customize (acceptance 1; customize.md 5.4 butir 1). `kt5-cust-1` dan `-2` ber-`code` sama (unique gagal),
	`kt5-cust-1.description` > 140 karakter (perubahan ke Data gagal "Data Too Long")."""
	docs = [
		(
			"kt5-cust-1",
			"Administrator",
			{
				"title": "Customize satu",
				"code": "KT5-DUP",
				"qty": 1,
				"rate": 10.125,
				"status": "Open",
				"simple": "kt-simple-seed-1",
				"flag": 1,
				"posting_date": "2026-12-02",
				"description": KT5_LONG_TEXT,
				"rows": [{"item": "baris 1", "qty": 1}, {"item": "baris 2", "qty": 2}],
			},
		),
		(
			"kt5-cust-2",
			LIMITED,
			{"title": "Customize dua", "code": "KT5-DUP", "qty": 2, "status": "Closed", "rows": []},
		),
		(
			"kt5-cust-3",
			"Administrator",
			{"title": "Customize tiga", "code": "KT5-UNIK", "qty": 0, "description": "pendek", "rows": [{"item": "baris 3"}]},
		),
	]
	for n, (name, owner, values) in enumerate(docs, start=1):
		if not frappe.db.exists("KT Customize", name):
			insert({"doctype": "KT Customize", **values}, ts5(3, n), owner=owner, name=name)
	db_set("KT Customize", "kt5-cust-3", {"notes": "<p>Catatan <b>kustom</b></p>"})


# F2: kustomisasi bawaan KT Customized (customize.md 3.1: snapshot v4 tanpa kustomisasi KT). Property Setter ditulis
# lebih dulu, lalu Custom Field (custom_field.py:CustomField.on_update -> frappe.db.updatedb), jadi tabel disinkronkan
# terhadap meta gabungan termasuk Property Setter; schema sync Karat atas DocType ini seharusnya tanpa perubahan.
# (field_name, property, value, property_type); field_name None = properti DocType.
V5_PROPERTY_SETTERS = [
	("title", "label", "Judul Kustom", "Data"),
	("description", "hidden", "1", "Check"),
	("category", "reqd", "1", "Check"),
	("status", "options", "Draft\nActive\nArchived\nCustom", "Text"),
	("status", "default", "Active", "Text"),
	(None, "search_fields", "category,status", "Data"),
	(None, "sort_field", "title", "Data"),
	(None, "sort_order", "ASC", "Data"),
	(None, "title_field", "category", "Data"),
]
# (dt, fieldname, label, fieldtype, extra)
V5_CUSTOM_FIELDS = [
	("KT Customized", "custom_note", "Note", "Data", {"insert_after": "title", "in_list_view": 1}),
	("KT Customized", "custom_score", "Score", "Int", {"insert_after": "amount", "search_index": 1}),
	("KT Customized", "custom_grade", "Grade", "Select", {"insert_after": "custom_score", "options": "A\nB\nC"}),
	("KT Customized Row", "custom_row_note", "Row Note", "Data", {"insert_after": "item"}),
]
# Urutan dari Customize Form (customize_form.py:set_property_setter_for_field_order, JSON semua fieldname).
V5_FIELD_ORDER = [
	"title",
	"custom_note",
	"category",
	"status",
	"amount",
	"custom_score",
	"custom_grade",
	"column_break_1",
	"simple",
	"description",
	"rows",
]


def seed_v5_customized():
	"""F2: Property Setter (label, hidden, reqd, options Select, default, field_order, search_fields, sort_field,
	sort_order, title_field) dan Custom Field (Data `in_list_view`, Int `search_index`, Select, Data di child) seperti
	hasil Customize Form (`is_system_generated` 0), lalu tiga dokumen `kt5-customized-*` bernilai kolom kustom."""
	from frappe.custom.doctype.property_setter.property_setter import make_property_setter

	n = 0
	for field_name, prop, value, prop_type in V5_PROPERTY_SETTERS:
		n += 1
		name = f"KT Customized-{field_name or 'main'}-{prop}"
		if frappe.db.exists("Property Setter", name):
			continue
		make_property_setter(
			"KT Customized",
			field_name,
			prop,
			value,
			prop_type,
			for_doctype=field_name is None,
			is_system_generated=False,
		)
		db_set("Property Setter", name, {"creation": ts5(4, n), "modified": ts5(4, n)})

	for dt, fieldname, label, fieldtype, extra in V5_CUSTOM_FIELDS:
		n += 1
		if frappe.db.exists("Custom Field", f"{dt}-{fieldname}"):
			continue
		insert(
			{
				"doctype": "Custom Field",
				"dt": dt,
				"fieldname": fieldname,
				"label": label,
				"fieldtype": fieldtype,
				"is_system_generated": 0,
				**extra,
			},
			ts5(4, n),
			reqd=(),
		)

	n += 1
	name = "KT Customized-main-field_order"
	if not frappe.db.exists("Property Setter", name):
		make_property_setter(
			"KT Customized",
			None,
			"field_order",
			json.dumps(V5_FIELD_ORDER),
			"Data",
			for_doctype=True,
			is_system_generated=False,
		)
		db_set("Property Setter", name, {"creation": ts5(4, n), "modified": ts5(4, n)})
	frappe.clear_cache(doctype="KT Customized")

	docs = [
		(
			"kt5-customized-1",
			"Administrator",
			{
				"title": "Customized satu",
				"category": "Alpha",
				"status": "Active",
				"amount": 100.5,
				"simple": "kt-simple-seed-1",
				"description": "tersembunyi lewat Property Setter",
				"custom_note": "catatan kustom 1",
				"custom_score": 10,
				"custom_grade": "A",
				"rows": [{"item": "isi 1", "qty": 1, "custom_row_note": "catatan baris 1"}],
			},
		),
		(
			"kt5-customized-2",
			LIMITED,
			{
				"title": "Customized dua",
				"category": "Beta",
				"status": "Custom",
				"amount": 0,
				"simple": "kt-simple-seed-2",
				"custom_note": "catatan kustom 2",
				"custom_score": 20,
				"custom_grade": "B",
				"rows": [],
			},
		),
		(
			"kt5-customized-3",
			"Administrator",
			{"title": "Customized tiga", "category": "Gamma", "custom_score": 0, "rows": []},
		),
	]
	for k, (name, owner, values) in enumerate(docs, start=1):
		if not frappe.db.exists("KT Customized", name):
			insert({"doctype": "KT Customized", **values}, ts5(5, k), owner=owner, name=name)


V5_DOCS = [
	# (doctype, name, owner, values)
	# F5: Role Permission Manager `isolation: reset` (users.md 5.4 butir 3); DocPerm hanya System Manager.
	("KT Perm Target", "kt5-permtarget-1", "Administrator", {"title": "Target satu", "simple": "kt-simple-seed-1", "secret": "rahasia satu"}),
	("KT Perm Target", "kt5-permtarget-2", "Administrator", {"title": "Target dua", "secret": "rahasia dua"}),
	# F12: Submission Queue (`queue_in_background`), draf untuk form dan get_latest_submissions (jobs.md 5.4).
	("KT Queued Submit", "kt5-queued-1", "Administrator", {"title": "Queued draft 1", "amount": 5}),
]


def seed_v5_docs():
	for n, (doctype, name, owner, values) in enumerate(V5_DOCS, start=1):
		if not frappe.db.exists(doctype, name):
			insert({"doctype": doctype, **values}, ts5(6, n), owner=owner, name=name)


def seed_v5_badtoken():
	"""F7: KT Types `kt5-badtoken`: kolom `password` berisi `*****` dan baris `__Auth` terenkripsi key lain (BADTOKEN),
	jadi `frappe.client.get_password` membaca jalur InvalidToken tanpa menulis (auth.md 5.4 butir 2)."""
	name = "kt5-badtoken"
	if not frappe.db.exists("KT Types", name):
		insert({"doctype": "KT Types", "title": "Types bad token", "tags": []}, ts5(7, 1), name=name)
	db_set("KT Types", name, {"password": "*****"})
	frappe.db.sql(
		"""insert into `__Auth` (`doctype`, `name`, `fieldname`, `password`, `encrypted`)
		values ('KT Types', %s, 'password', %s, 1)
		on duplicate key update `password` = values(`password`), `encrypted` = 1""",
		(name, BADTOKEN),
	)


def seed_v5_timeline():
	"""F8 (timeline.md 5.4 butir 1) di KT Timeline (bukan KT Simple: DocShare `everyone` di KT Simple akan menambah
	dokumen di daftar dan opsi Link `user_perm`, db_query.py:build_match_conditions `shared`), ditambah F9 Document
	Follow `user_follow` atas `kt5-timeline-1`.

	`kt5-timeline-1`: Comment `Comment` HTML Quill milik user_limited, markdown milik Administrator, `published` 1; Like
	user_limited (`_liked_by` + Comment `Like` "Liked", bentuk desk/like.py:_toggle_like dan add_comment tanpa Notification
	Log); ToDo Open (user_limited), Closed (user_perm), Cancelled (Administrator) lewat todo.py:ToDo.validate/on_update
	(Comment Assigned/Assignment Completed dan `_assign`); DocShare `everyone` (share.py:add_docshare, Comment Shared); dua
	Version (version.py:Version.update_version_info atas salinan dokumen). `kt5-timeline-2` milik user_limited untuk
	Communication (seed_v5_communications)."""
	from frappe.share import add_docshare

	docs = [
		("kt5-timeline-1", "Administrator", {"title": "Timeline satu", "stage": "Draft"}),
		("kt5-timeline-2", LIMITED, {"title": "Timeline dua", "stage": "Draft"}),
	]
	for n, (name, owner, values) in enumerate(docs, start=1):
		if not frappe.db.exists("KT Timeline", name):
			insert({"doctype": "KT Timeline", **values}, ts5(8, n), owner=owner, name=name)
	db_set("KT Timeline", "kt5-timeline-1", {"description": "<p>Deskripsi <em>timeline</em> satu</p>"})

	comments = [
		(
			"kt5-cmt-html",
			LIMITED,
			{
				"comment_type": "Comment",
				"comment_email": LIMITED,
				"comment_by": "User Terbatas",
				"content": '<div class="ql-editor read-mode"><p>Komentar <strong>HTML</strong> dari user_limited</p></div>',
			},
		),
		(
			"kt5-cmt-markdown",
			"Administrator",
			{
				"comment_type": "Comment",
				"comment_email": "Administrator",
				"content": "## Judul komentar\n\nParagraf *miring* dan **tebal**.\n\n- butir satu\n- butir dua",
			},
		),
		(
			"kt5-cmt-published",
			"Administrator",
			{"comment_type": "Comment", "comment_email": "Administrator", "content": "Komentar terbit kt5", "published": 1},
		),
		("kt5-cmt-like", LIMITED, {"comment_type": "Like", "comment_email": LIMITED, "content": "Liked"}),
	]
	for n, (name, owner, values) in enumerate(comments, start=1):
		if frappe.db.exists("Comment", name):
			continue
		insert(
			{"doctype": "Comment", "reference_doctype": "KT Timeline", "reference_name": "kt5-timeline-1", **values},
			ts5(9, n),
			owner=owner,
			name=name,
			reqd=(),
			keep=("content",),
		)
	db_set("KT Timeline", "kt5-timeline-1", {"_liked_by": json.dumps([LIMITED])})

	todos = [
		("kt5-todo-1", LIMITED, "Open", "kt5 tugas terbuka"),
		("kt5-todo-2", PERM, "Closed", "kt5 tugas selesai"),
		("kt5-todo-3", "Administrator", "Cancelled", "kt5 tugas batal"),
	]
	for n, (name, allocated_to, status, description) in enumerate(todos, start=1):
		if frappe.db.exists("ToDo", name):
			continue
		insert(
			{
				"doctype": "ToDo",
				"allocated_to": allocated_to,
				"assigned_by": "Administrator",
				"reference_type": "KT Timeline",
				"reference_name": "kt5-timeline-1",
				"description": description,
				"status": "Open",
				"priority": "Medium",
				"date": "2026-12-31",
			},
			ts5(10, n),
			name=name,
			reqd=(),
		)
		if status != "Open":
			todo = frappe.get_doc("ToDo", name)
			todo.status = status
			# Version ToDo ditulis saat patch tetapi tidak saat install (document.py:save_version); tidak diperlukan.
			# Document._save menimpa flags.ignore_version dari argumennya, jadi lewat argumen.
			todo.save(ignore_permissions=True, ignore_version=True)
			db_set("ToDo", name, {"modified": ts5(10, 10 + n)})
	# assign_to.py:add mengisi field `assigned_to` bila ada (F10); ToDo terbuka satu-satunya milik user_limited.
	db_set("KT Timeline", "kt5-timeline-1", {"assigned_to": LIMITED})

	if not frappe.db.exists("DocShare", {"share_doctype": "KT Timeline", "share_name": "kt5-timeline-1", "everyone": 1}):
		add_docshare("KT Timeline", "kt5-timeline-1", None, read=1, everyone=1, flags={"ignore_share_permission": True})

	versions = [
		("kt5-version-1", "Administrator", {"stage": "Review"}),
		("kt5-version-2", LIMITED, {"title": "Timeline satu (revisi)"}),
	]
	for n, (name, owner, change) in enumerate(versions, start=1):
		when = ts5(11, n)
		if not frappe.db.exists("Version", name):
			new = frappe.get_doc("KT Timeline", "kt5-timeline-1")
			old = frappe.get_doc(new.as_dict())
			new.update(change)
			version = frappe.new_doc("Version")
			version.update_version_info(old, new)
			version.creation = version.modified = when
			version.owner = version.modified_by = owner
			version.flags.keep_user_and_timestamp = True
			version.insert(ignore_permissions=True, set_name=name)
		db_set("KT Timeline", "kt5-timeline-1", {**change, "modified": when, "modified_by": owner})

	if not frappe.db.exists("Document Follow", "kt5-follow-1"):
		insert(
			{"doctype": "Document Follow", "ref_doctype": "KT Timeline", "ref_docname": "kt5-timeline-1", "user": FOLLOW},
			ts5(12, 1),
			owner=FOLLOW,
			name="kt5-follow-1",
			reqd=(),
		)


def seed_v5_communications():
	"""F8 (timeline.md 5.4 butir 2): Communication email masuk `kt5-comm-1` (lampiran File URL remote `kt5-file-comm-1`,
	bukan PDF, tanpa berkas di disk), balasan keluar `kt5-comm-2`, dan Automated Message `kt5-comm-3`, semuanya
	ber-referensi `kt5-timeline-2`; `kt5-comm-1` juga punya Communication Link ke `kt5-timeline-1`
	(communication.py:add_link). Alamat pengirim/penerima bukan Contact, jadi set_timeline_links tidak menambah link.
	Tidak ada email yang dikirim (insert langsung, bukan email.py:make)."""
	comms = [
		(
			"kt5-comm-1",
			{
				"communication_type": "Communication",
				"communication_medium": "Email",
				"sent_or_received": "Received",
				"sender": "kt5.sender@example.com",
				"sender_full_name": "Pengirim KT5",
				"recipients": "kt5.recipient@example.com",
				"subject": "kt5 email masuk",
				"content": "<p>Isi email masuk kt5</p>",
				"communication_date": "2026-12-02 13:00:01",
				"has_attachment": 1,
			},
		),
		(
			"kt5-comm-2",
			{
				"communication_type": "Communication",
				"communication_medium": "Email",
				"sent_or_received": "Sent",
				"sender": "admin@example.com",
				"sender_full_name": "Administrator",
				"recipients": "kt5.sender@example.com",
				"subject": "Re: kt5 email masuk",
				"content": "<p>Balasan kt5</p>",
				"communication_date": "2026-12-02 13:00:02",
				"in_reply_to": "kt5-comm-1",
			},
		),
		(
			"kt5-comm-3",
			{
				"communication_type": "Automated Message",
				"communication_medium": "Email",
				"sent_or_received": "Sent",
				"sender": "admin@example.com",
				"recipients": "kt5.recipient@example.com",
				"subject": "kt5 pesan otomatis",
				"content": "<p>Pesan otomatis kt5</p>",
				"communication_date": "2026-12-02 13:00:03",
			},
		),
	]
	for n, (name, values) in enumerate(comms, start=1):
		if frappe.db.exists("Communication", name):
			continue
		doc = frappe.get_doc(
			{"doctype": "Communication", "reference_doctype": "KT Timeline", "reference_name": "kt5-timeline-2", **values}
		)
		if name == "kt5-comm-1":
			doc.add_link("KT Timeline", "kt5-timeline-1")
		doc.creation = doc.modified = ts5(13, n)
		doc.owner = doc.modified_by = "Administrator"
		doc.flags.keep_user_and_timestamp = True
		doc.insert(ignore_permissions=True, set_name=name)

	if not frappe.db.exists("File", "kt5-file-comm-1"):
		insert(
			{
				"doctype": "File",
				"file_name": "kt5-surat.txt",
				"file_url": "https://example.com/files/kt5-surat.txt",
				"is_private": 0,
				"attached_to_doctype": "Communication",
				"attached_to_name": "kt5-comm-1",
			},
			ts5(13, 10),
			name="kt5-file-comm-1",
			reqd=(),
		)


# Baris efek samping v5: (DocType, filter SQL, prefix nama baru atau None bila nama tetap). Urutan (creation, name).
V5_USERS_SQL = "(" + ", ".join(f"'{u}'" for u in V5_USERS) + ")"
V5_SIDE_ROWS = [
	# Comment Assigned/Assignment Completed/Shared/Attachment atas dokumen kt5- dan Comment Shared user ke dirinya.
	(
		"Comment",
		f"name not like 'kt5-cmt-%%' and (reference_name like 'kt5-%%' "
		f"or (reference_doctype = 'User' and reference_name in {V5_USERS_SQL}))",
		"kt5-comment-",
	),
	(
		"DocShare",
		f"share_name like 'kt5-%%' or (share_doctype = 'User' and share_name in {V5_USERS_SQL})",
		"kt5-share-",
	),
	("Module Def", f"name = '{V5_MODULE}'", None),
	("DefaultValue", f"parent in {V5_USERS_SQL} and defkey = 'time_zone'", "kt5-default-"),
]


def fix_v5_side_rows():
	for k, (doctype, where, prefix) in enumerate(V5_SIDE_ROWS):
		rows = frappe.db.sql(f"select name from `tab{doctype}` where {where} order by creation, name", pluck=True)
		for n, name in enumerate(rows, start=1):
			when = ts5(23, k * 100 + n)
			new = f"{prefix}{n}" if prefix and not name.startswith(prefix) else name
			frappe.db.sql(
				f"update `tab{doctype}` set name=%s, creation=%s, modified=%s where name=%s", (new, when, when, name)
			)


# Induk v5 yang child-nya ditambahkan hook upstream atau ditulis bersama induk: creation/modified child disamakan.
V5_CHILD_PARENTS = [
	("User", f"p.name in {V5_USERS_SQL}"),
	("Notification Settings", f"p.name in {V5_USERS_SQL}"),
	("Role Profile", "p.name = 'KT Profile'"),
	("User Group", "p.name = 'kt5-group'"),
	("Communication", "p.name like 'kt5-%%'"),
]


def fix_v5_children():
	for parent_doctype, where in V5_CHILD_PARENTS:
		for df in frappe.get_meta(parent_doctype).get_table_fields():
			frappe.db.sql(
				f"""update `tab{df.options}` c join `tab{parent_doctype}` p on p.name = c.parent
				set c.creation = p.creation, c.modified = p.modified
				where c.parenttype = %s and c.parentfield = %s and ({where})""",
				(parent_doctype, df.fieldname),
			)
