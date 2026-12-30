import frappe
from frappe.utils import flt


def log_total(doc, method=None):
    frappe.get_doc(
        {
            "doctype": "Comment",
            "comment_type": "Info",
            "reference_doctype": "Demo Task",
            "reference_name": doc.name,
            "content": f"Total {flt(doc.total_hours):.2f} hours",
        }
    ).insert(ignore_permissions=True)
