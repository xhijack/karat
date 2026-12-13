"""Data uji oracle. Dipanggil oleh hook install; idempoten."""

import frappe

# Region tetap supaya format tanggal/angka di System Settings deterministik untuk difftest.
REGION = {
	"language": "English",
	"country": "Indonesia",
	"timezone": "Asia/Jakarta",
	"currency": "IDR",
	"enable_telemetry": 0,
}
ROLE = "KT User"
PASSWORD = "Karat#Test1"
USERS = {
	"user_limited@example.com": "User Terbatas",
	"user_perm@example.com": "User Permission",
}


def before_install():
	# DocPerm di DocType JSON merujuk role ini, jadi harus ada sebelum sync.
	if not frappe.db.exists("Role", ROLE):
		frappe.get_doc({"doctype": "Role", "role_name": ROLE, "desk_access": 1}).insert()


def after_install():
	for email, first_name in USERS.items():
		if frappe.db.exists("User", email):
			continue
		user = frappe.get_doc(
			{
				"doctype": "User",
				"email": email,
				"first_name": first_name,
				"send_welcome_email": 0,
				"new_password": PASSWORD,
				"roles": [{"role": ROLE}],
			}
		)
		user.insert(ignore_permissions=True)

	for i, title in enumerate(["Alpha", "Beta", "Gamma"], start=1):
		name = f"kt-simple-seed-{i}"
		if not frappe.db.exists("KT Simple", name):
			frappe.get_doc(
				{"doctype": "KT Simple", "title": title, "qty": i, "rate": 1000 * i + 0.5}
			).insert(set_name=name, ignore_permissions=True)

	if not frappe.db.exists(
		"User Permission", {"user": "user_perm@example.com", "allow": "KT Simple"}
	):
		frappe.get_doc(
			{
				"doctype": "User Permission",
				"user": "user_perm@example.com",
				"allow": "KT Simple",
				"for_value": "kt-simple-seed-1",
				"apply_to_all_doctypes": 1,
			}
		).insert(ignore_permissions=True)

	complete_setup()

	# Fixture v2 (docs/m2/plan.md M2-D13), v3 (docs/m3/plan.md M3-D16), v4 (docs/m4/plan.md S2), dan v5
	# (docs/m5/plan.md S4). Site lama mendapatkannya lewat patch karat_fixtures.patches.seed_v2..seed_v5; install_app
	# menandai patch itu selesai, jadi site baru mengisinya di sini.
	from karat_fixtures.seed import seed_v2, seed_v3, seed_v4, seed_v5

	seed_v2()
	seed_v3()
	seed_v4()
	seed_v5()
	frappe.db.commit()


def complete_setup():
	"""Tandai setup selesai tanpa membuat user tambahan (tanpa key `email`).

	install_app() memanggil Installed Applications.update_versions() sebelum after_install,
	saat belum ada user selain Administrator, jadi frappe.is_setup_complete() tetap False dan
	Desk membelokkan semua rute ke setup-wizard. Acuan: installer.py::install_app,
	installed_applications.py::update_versions, utils/install.py::complete_setup_wizard.
	"""
	from frappe.desk.page.setup_wizard.setup_wizard import setup_complete

	if not frappe.is_setup_complete():
		setup_complete(dict(REGION))
