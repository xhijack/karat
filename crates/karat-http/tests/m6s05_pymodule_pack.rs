//! Method resolution (FR-API-4) from the embedded frappe package: a module that the package does not carry because of
//! its license marker (K-M6-11) is still a module that exists, and its attributes "cannot be determined" (S-HTTP-02),
//! not "No module named".

use karat_http::pymodule::{Lookup, lookup};
use std::path::PathBuf;

#[test]
fn excluded_module_is_not_a_missing_module() {
    let apps = karat_http::layered_apps(PathBuf::from("/tidak/ada"), Vec::new());
    for module in [
        "frappe.core.doctype.sms_log.sms_log",
        "frappe.gettext.extractors.javascript",
        "frappe.utils.inplacevar",
    ] {
        assert_eq!(lookup(&apps, module, "x"), Lookup::Other, "{module}");
        let (package, name) = module.rsplit_once('.').unwrap_or_default();
        assert_eq!(lookup(&apps, package, name), Lookup::Other, "{module}");
        assert_eq!(
            lookup(&apps, &format!("{module}.y"), "x"),
            Lookup::NoModule {
                name: format!("{module}.y"),
                not_package: Some(module.to_owned()),
            }
        );
    }
    assert_eq!(
        lookup(&apps, "frappe.utils.tidak_ada", "x"),
        Lookup::NoModule {
            name: "frappe.utils.tidak_ada".to_owned(),
            not_package: None,
        }
    );
    assert!(matches!(
        lookup(&apps, "frappe.client", "get_list"),
        Lookup::Function { whitelist: Some(_) }
    ));
}
