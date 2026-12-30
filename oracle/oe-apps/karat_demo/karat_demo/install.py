import frappe


def before_install():
    print("KARAT_DEMO before_install")


def after_install():
    print("KARAT_DEMO after_install")
    frappe.get_doc({"doctype": "Demo Project", "project_name": "Seed Project"}).insert(ignore_permissions=True)


def before_uninstall():
    print("KARAT_DEMO before_uninstall")


def after_uninstall():
    print("KARAT_DEMO after_uninstall")
