"""Fills the fixture doctor-v1 (docs/m6/plan.md section 2.1 item 4, U23). Run by `build.sh` on the OE, on a fresh site.

All scripts hold only the marker CONTENT: doctor_acceptance4.rs proves that script content never shows up in the output
of `karat doctor`. There are no credentials except the password hash of Administrator (`admin`) made by `bench
new-site`.
"""

import frappe

CONTENT = "RAHASIA_KARAT"
# A DocType that exists on every site and that this script does not save again: a Server Script of type DocType Event
# makes the next save fail, because server_script_enabled is not turned on.
DOCTYPE = "Note"


def add(doctype, name=None, **values):
	doc = frappe.get_doc({"doctype": doctype, **values})
	if name:
		doc.set("__newname", name)
	return doc.insert()


def server_script(name, script_type, **values):
	add("Server Script", name, script_type=script_type, script=f"log({CONTENT!r})", **values)


def main():
	server_script("Doctor Event", "DocType Event", reference_doctype=DOCTYPE, doctype_event="Before Save")
	server_script("Doctor API", "API", api_method="doctor_api", allow_guest=1)
	server_script("Doctor Permission Query", "Permission Query", reference_doctype=DOCTYPE)
	server_script("Doctor Scheduler", "Scheduler Event", event_frequency="Hourly")
	server_script("Doctor Workflow Task", "Workflow Task")
	server_script("Doctor Nonaktif", "API", api_method="doctor_nonaktif", disabled=1)
	add("Client Script", "Doctor Client Script", dt=DOCTYPE, view="Form", enabled=1, script=f"// {CONTENT}")
	add(
		"Notification",
		"Doctor Notification",
		enabled=1,
		channel="System Notification",
		document_type=DOCTYPE,
		event="New",
		condition=f"doc.title == {CONTENT!r}",
		subject=CONTENT,
		message=CONTENT,
		recipients=[{"receiver_by_role": "System Manager"}],
	)
	add(
		"Webhook",
		"Doctor Webhook",
		enabled=1,
		webhook_doctype=DOCTYPE,
		webhook_docevent="on_update",
		request_url=f"https://example.com/{CONTENT}",
		request_method="POST",
	)
	add(
		"Workflow Transition Tasks",
		"Doctor Tasks",
		tasks=[{"task": "Server Script", "link": "Doctor Workflow Task", "enabled": 1}],
	)
	add(
		"Workflow",
		workflow_name="Doctor Workflow",
		document_type="ToDo",
		is_active=1,
		workflow_state_field="workflow_state",
		states=[
			{"state": "Pending", "doc_status": "0", "allow_edit": "System Manager"},
			{"state": "Approved", "doc_status": "0", "allow_edit": "System Manager"},
		],
		transitions=[
			{
				"state": "Pending",
				"action": "Approve",
				"next_state": "Approved",
				"allowed": "System Manager",
				"condition": f"doc.description == {CONTENT!r}",
				"transition_tasks": "Doctor Tasks",
			}
		],
	)
	add(
		"Report",
		report_name="Doctor Script Report",
		ref_doctype=DOCTYPE,
		is_standard="No",
		report_type="Script Report",
		report_script=f"data = [], [[{CONTENT!r}]]",
	)
	add(
		"Print Format",
		"Doctor Print Format",
		doc_type=DOCTYPE,
		standard="No",
		custom_format=1,
		print_format_type="Jinja",
		html=f"<p>{CONTENT} {{{{ doc.name }}}}</p>",
	)
	# Last: this script makes logins to the site fail (K-M6-14).
	server_script(
		"Doctor Activity Log", "DocType Event", reference_doctype="Activity Log", doctype_event="Before Insert"
	)
	frappe.db.commit()


frappe.init("oracle.localhost")
frappe.connect()
frappe.set_user("Administrator")
try:
	main()
finally:
	frappe.destroy()
