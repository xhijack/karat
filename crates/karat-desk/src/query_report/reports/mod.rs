//! Frappe's Script Reports ported to Rust. The caller answers the others with D-4 (S-DESK-12).

mod permitted_documents;
mod todo;

use karat_sdk::report::{ReportRegistry, report_path};

/// Frappe's standard reports, registered once per process.
pub fn registry() -> ReportRegistry {
    let mut reg = ReportRegistry::default();
    for (module, name, f) in [
        ("Desk", "ToDo", todo::execute as karat_sdk::report::ReportFn),
        (
            "Core",
            "Permitted Documents For User",
            permitted_documents::execute,
        ),
    ] {
        // An error only for a duplicate path.
        let _ = reg.insert(&report_path("frappe", module, name), f);
    }
    reg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_reports_registered() {
        assert_eq!(
            registry().paths(),
            [
                "frappe.core.report.permitted_documents_for_user.permitted_documents_for_user.execute",
                "frappe.desk.report.todo.todo.execute",
            ]
        );
    }
}
