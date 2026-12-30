import frappe
from frappe.utils import cint, flt

COLUMNS = [
    {"fieldname": "project", "label": "Project", "fieldtype": "Link", "width": 200, "options": "Demo Project"},
    {"fieldname": "status", "label": "Status", "fieldtype": "Data", "width": 100},
    {"fieldname": "tasks", "label": "Tasks", "fieldtype": "Int", "width": 100},
    {"fieldname": "approved", "label": "Approved", "fieldtype": "Int", "width": 100},
    {"fieldname": "hours", "label": "Hours", "fieldtype": "Float", "width": 120},
]


def execute(filters=None):
    project = (filters or {}).get("project") or ""
    rows = frappe.db.sql(
        """SELECT p.`name` AS `project`, p.`status`, COUNT(t.`name`) AS `tasks`,
        SUM(t.`docstatus` = 1) AS `approved`, SUM(t.`total_hours`) AS `hours`
        FROM `tabDemo Project` p LEFT JOIN `tabDemo Task` t ON t.`project` = p.`name` AND t.`docstatus` < 2
        WHERE %s = '' OR p.`name` = %s GROUP BY p.`name` ORDER BY p.`name`""",
        (project, project),
        as_dict=True,
    )
    result = [
        {
            "project": row.project,
            "status": row.status,
            "tasks": cint(row.tasks),
            "approved": cint(row.approved),
            "hours": flt(row.hours),
        }
        for row in rows
    ]
    return COLUMNS, result
