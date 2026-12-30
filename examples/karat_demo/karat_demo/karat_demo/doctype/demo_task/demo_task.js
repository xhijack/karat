frappe.ui.form.on("Demo Task", {
	setup(frm) {
		frm.set_query("project", () => ({ filters: { status: "Open" } }));
	},
});
