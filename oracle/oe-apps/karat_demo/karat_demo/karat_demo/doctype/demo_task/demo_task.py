from frappe.model.document import Document
from frappe.utils import flt


class DemoTask(Document):
    def validate(self):
        self.total_hours = sum(flt(row.hours) for row in self.get("items"))
