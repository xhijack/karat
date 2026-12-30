//! Used by code that `#[karat::whitelist]` and `karat::app!` generate; not an app API.

pub use karat_http::registry::Atom;

use crate::{ExcType, FrappeError, FrappeResult, Json, JsonMap, MethodResult};

/// App name = crate name = first segment of `module_path!()`.
pub fn app_name(module: &'static str) -> &'static str {
    module.split("::").next().unwrap_or(module)
}

/// Dotted path of a method: `module_path!()` + function name.
pub fn dotted(module: &str, name: &str) -> String {
    let mut path = module.replace("::", ".");
    path.push('.');
    path.push_str(name);
    // `r#type` in a module path.
    path.replace("r#", "")
}

/// Take one argument from the result of `MethodSpec::bind` (already validated against its `ParamType`).
pub fn take<T: FromArg>(args: &mut JsonMap, name: &str) -> FrappeResult<T> {
    let value = args.shift_remove(name).unwrap_or(Json::Null);
    T::from_arg(value).ok_or_else(|| {
        FrappeError::new(
            ExcType::FrappeTypeError,
            format!("Argument '{name}' is out of range"),
        )
    })
}

/// A coerced value turned into a Rust argument type. `None` only for a value outside the range of the Rust type (an int
/// above `i64::MAX`), because `MethodSpec::bind` has already checked its kind.
pub trait FromArg: Sized {
    fn from_arg(value: Json) -> Option<Self>;
}

impl FromArg for Json {
    fn from_arg(value: Json) -> Option<Self> {
        Some(value)
    }
}

impl FromArg for String {
    fn from_arg(value: Json) -> Option<Self> {
        match value {
            Json::String(s) => Some(s),
            _ => None,
        }
    }
}

impl FromArg for i64 {
    fn from_arg(value: Json) -> Option<Self> {
        value.as_i64()
    }
}

impl FromArg for f64 {
    fn from_arg(value: Json) -> Option<Self> {
        value.as_f64()
    }
}

/// Frappe's `bool` accepts `int | bool | float` (`typing_validations.py:SLACK_DICT`) without changing the value; the
/// Python function uses its truthiness.
impl FromArg for bool {
    fn from_arg(value: Json) -> Option<Self> {
        Some(karat_core::pystr::truthy(&value))
    }
}

impl FromArg for JsonMap {
    fn from_arg(value: Json) -> Option<Self> {
        match value {
            Json::Object(map) => Some(map),
            _ => None,
        }
    }
}

impl<T: FromArg> FromArg for Vec<T> {
    fn from_arg(value: Json) -> Option<Self> {
        match value {
            Json::Array(items) => items.into_iter().map(T::from_arg).collect(),
            _ => None,
        }
    }
}

impl<T: FromArg> FromArg for Option<T> {
    fn from_arg(value: Json) -> Option<Self> {
        match value {
            Json::Null => Some(None),
            value => T::from_arg(value).map(Some),
        }
    }
}

/// Return value of a whitelisted method. Python `None` (`()`, `Option::None`) does not write the key `message`.
///
/// ```compile_fail
/// pub struct Summary;
///
/// #[karat::whitelist]
/// pub async fn summary(ctx: &mut karat::Ctx) -> karat::FrappeResult<Summary> {
///     Ok(Summary)
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a return value of a whitelisted method",
    label = "must be `karat::FrappeResult<T>` with T = Json, Option<Json>, JsonMap, Vec<Json>, String, bool, i64, f64, or ()",
    note = "turn the struct into JSON with `karat::json!`"
)]
pub trait MethodReturn {
    fn into_method(self) -> MethodResult;
}

impl MethodReturn for () {
    fn into_method(self) -> MethodResult {
        Ok(None)
    }
}

impl MethodReturn for Option<Json> {
    fn into_method(self) -> MethodResult {
        Ok(self)
    }
}

macro_rules! method_return {
    ($($ty:ty),*) => {$(
        impl MethodReturn for $ty {
            fn into_method(self) -> MethodResult {
                Ok(Some(Json::from(self)))
            }
        }
    )*};
}

method_return!(Json, JsonMap, Vec<Json>, String, bool, i64, f64);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn dotted_path() {
        assert_eq!(app_name("karat_demo::api::v1"), "karat_demo");
        assert_eq!(app_name("karat_demo"), "karat_demo");
        assert_eq!(dotted("karat_demo::api", "hello"), "karat_demo.api.hello");
        assert_eq!(dotted("karat_demo", "x"), "karat_demo.x");
        assert_eq!(dotted("karat_demo::r#type", "x"), "karat_demo.type.x");
    }

    #[test]
    fn arguments_become_rust_types() {
        let Json::Object(mut args) = json!({
            "s": "a", "i": 3, "f": 2, "b": 1.0, "nol": 0, "d": {"k": 1}, "l": ["x", "y"], "n": null,
            "besar": u64::MAX, "sisa": 1
        }) else {
            unreachable!()
        };
        let a = &mut args;
        assert_eq!(take::<String>(a, "s").unwrap(), "a");
        assert_eq!(take::<i64>(a, "i").unwrap(), 3);
        assert_eq!(take::<f64>(a, "f").unwrap(), 2.0);
        assert!(take::<bool>(a, "b").unwrap());
        assert!(!take::<bool>(a, "nol").unwrap());
        assert_eq!(take::<JsonMap>(a, "d").unwrap().len(), 1);
        assert_eq!(take::<Vec<String>>(a, "l").unwrap(), ["x", "y"]);
        assert_eq!(take::<Option<String>>(a, "n").unwrap(), None);
        assert_eq!(take::<Option<String>>(a, "tidak_dikirim").unwrap(), None);
        let e = take::<i64>(a, "besar").unwrap_err();
        assert_eq!(e.exc, ExcType::FrappeTypeError);
        // What is left = `**kwargs`.
        assert_eq!(args.keys().collect::<Vec<_>>(), ["sisa"]);
    }

    #[test]
    fn return_values() {
        assert_eq!(().into_method().unwrap(), None);
        assert_eq!(None::<Json>.into_method().unwrap(), None);
        assert_eq!("a".to_owned().into_method().unwrap(), Some(Json::from("a")));
        assert_eq!(Json::Null.into_method().unwrap(), Some(Json::Null));
        assert_eq!(2.5.into_method().unwrap(), Some(json!(2.5)));
    }
}
