import frappe


@frappe.whitelist()
def hello(name: str):
    return f"hello {name}"
