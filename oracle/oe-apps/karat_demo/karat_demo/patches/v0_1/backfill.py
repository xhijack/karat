import frappe


def execute():
    frappe.db.sql("UPDATE `tabDemo Project` SET `status` = 'Open' WHERE IFNULL(`status`, '') = ''")
