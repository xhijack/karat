import frappe


def daily():
    frappe.db.sql(
        """UPDATE `tabDemo Project` p SET p.`task_count` =
        (SELECT COUNT(*) FROM `tabDemo Task` t WHERE t.`project` = p.`name` AND t.`docstatus` < 2)"""
    )
