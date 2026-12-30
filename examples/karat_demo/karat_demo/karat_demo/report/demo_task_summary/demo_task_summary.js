frappe.query_reports["Demo Task Summary"] = {
	filters: [
		{
			fieldname: "project",
			label: __("Project"),
			fieldtype: "Link",
			options: "Demo Project",
		},
	],
};
