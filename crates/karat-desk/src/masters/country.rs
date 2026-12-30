//! Country (`geo/doctype/country/country.py`).

use crate::misc::country_info;
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use karat_doc::DocState;
use karat_doc::controller::{ControllerRegistry, DocController, Event};
use karat_doc::masters::dbapi::{self, field};
use serde_json::Value as Json;
use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};

const DOCTYPE: &str = "Country";
/// Kosovo is in `country_info.json`, but `XK` is a user-assigned code, not ISO 3166-1; `pycountry` rejects it too.
const NOT_ISO: &str = "XK";

/// ISO 3166-1 alpha-2 codes, from `frappe/geo/country_info.json`.
static ALPHA_2: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    country_info::all()
        .values()
        .filter_map(|c| c.get("code")?.as_str())
        .map(str::to_uppercase)
        .filter(|c| c != NOT_ISO)
        .collect()
});

struct Country;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(Country));
}

impl DocController for Country {
    fn events(&self) -> &'static [Event] {
        &[Event::Validate]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            if ev != Event::Validate {
                return Err(dbapi::unclaimed(DOCTYPE, ev));
            }
            let code = field(st, "code");
            // `lookup` also accepts alpha-3 codes and country names, but the result must then equal `code`.
            if !ALPHA_2.contains(&code.to_uppercase()) {
                let missing = st.doc.get("code").is_none_or(Value::is_null);
                let shown = if missing { "None" } else { code.as_str() };
                let message = format!("{shown} is not a valid ISO 3166 ALPHA-2 code.");
                return Err(dbapi::throw(ctx, message));
            }
            Ok(None)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The count equals `len(pycountry.countries)` on the v16.63.1 oracle.
    #[test]
    fn country_codes() {
        assert_eq!(ALPHA_2.len(), 249);
        assert!(ALPHA_2.iter().all(|c| c.len() == 2));
        assert!(ALPHA_2.contains("ID") && !ALPHA_2.contains(NOT_ISO));
    }
}
