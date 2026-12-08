//! `frappe/desk/reportview.py:delete_items` (hapus massal Desk, docs/m3/delete.md 2.13): `items` (JSON) diurutkan
//! terbalik; lebih dari 10 item di-enqueue ke `delete_bulk` (D-4 S-DESK-01 sampai M4), selain itu `delete_bulk`
//! langsung (commit per item, rekursi untuk yang gagal).

use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::Value as Json;
use std::cmp::Ordering;

/// Batas `len(items) > 10` sebelum `frappe.enqueue`.
const DIRECT_LIMIT: usize = 10;

/// `json.loads(x)` untuk nilai `form_dict` (bukan teks -> `TypeError`).
fn json_loads_arg(v: Option<&Json>) -> FrappeResult<Json> {
    match v {
        Some(Json::String(s)) => {
            karat_meta::user_settings::json_loads(s).map_err(FrappeError::from)
        }
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "the JSON object must be str, bytes or bytearray, not {}",
                karat_db::query::py::type_name(other.unwrap_or(&Json::Null))
            ),
        )),
    }
}

/// Kunci urut Python untuk elemen hasil `json.loads`: teks dengan teks, angka (bool = int) dengan angka.
#[derive(Debug, Clone, PartialEq)]
enum SortKey {
    Num(f64),
    Str(String),
    Other(&'static str),
}

impl SortKey {
    fn of(v: &Json) -> SortKey {
        match v {
            Json::String(s) => SortKey::Str(s.clone()),
            Json::Number(n) => SortKey::Num(n.as_f64().unwrap_or_default()),
            Json::Bool(b) => SortKey::Num(f64::from(u8::from(*b))),
            other => SortKey::Other(karat_db::query::py::type_name(other)),
        }
    }

    /// `a < b` Python; `None` bila tipenya tidak bisa dibandingkan.
    fn cmp(&self, other: &SortKey) -> Option<Ordering> {
        match (self, other) {
            (SortKey::Str(a), SortKey::Str(b)) => Some(a.cmp(b)),
            (SortKey::Num(a), SortKey::Num(b)) => a.partial_cmp(b),
            _ => None,
        }
    }
}

/// `sorted(items, reverse=True)` untuk list hasil `json.loads` (dict -> kunci, str -> karakter). Tipe campuran:
/// `TypeError` dari perbandingan pertama yang gagal saat pencarian run (`items[i] < items[i-1]`).
fn sorted_reverse(items: &Json) -> FrappeResult<Vec<Json>> {
    let mut list: Vec<Json> = match items {
        Json::Array(a) => a.clone(),
        Json::Object(m) => m.keys().cloned().map(Json::String).collect(),
        Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
        other => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "'{}' object is not iterable",
                    karat_db::query::py::type_name(other)
                ),
            ));
        }
    };
    let keys: Vec<SortKey> = list.iter().map(SortKey::of).collect();
    for pair in keys.windows(2) {
        if let [prev, cur] = pair
            && cur.cmp(prev).is_none()
        {
            let name = |k: &SortKey| match k {
                SortKey::Str(_) => "str",
                SortKey::Num(_) => "int",
                SortKey::Other(t) => t,
            };
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "'<' not supported between instances of '{}' and '{}'",
                    name(cur),
                    name(prev)
                ),
            ));
        }
    }
    // Stabil seperti `sorted(..., reverse=True)` (urutan asli dipertahankan untuk elemen yang sama).
    let mut idx: Vec<usize> = (0..list.len()).collect();
    idx.sort_by(|a, b| keys[*b].cmp(&keys[*a]).unwrap_or(Ordering::Equal));
    let mut out = Vec::with_capacity(list.len());
    for i in idx {
        out.push(std::mem::take(&mut list[i]));
    }
    Ok(out)
}

/// `@frappe.whitelist(methods=["POST", "DELETE"]) def delete_items()` (argumen dari `frappe.form_dict`).
fn delete_items<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let items = json_loads_arg(ctx.form_dict.get("items"))?;
        let items = sorted_reverse(&items)?;
        let doctype = ctx.form_dict.get("doctype").cloned().unwrap_or(Json::Null);
        if items.len() > DIRECT_LIMIT {
            // STUB S-DESK-01: `frappe.enqueue("frappe.desk.reportview.delete_bulk", ...)` lalu `return None`.
            return Err(FrappeError::not_implemented(format!(
                "delete_items {} item (enqueue delete_bulk)",
                items.len()
            )));
        }
        // M3 G3: sambung delete S12 (`karat_doc::delete::delete_bulk(ctx, doctype, items)`, hasil = item gagal).
        // STUB S-HTTP-02: sampai disambung, `delete_bulk` dijawab D-4.
        let _ = doctype;
        Err(FrappeError::not_implemented(
            "frappe.desk.reportview.delete_bulk (frappe.delete_doc)",
        ))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.reportview.delete_items", delete_items)
            .methods(&["POST", "DELETE"]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn urut_terbalik() {
        assert_eq!(
            sorted_reverse(&json!(["b", "a", "c"])).ok(),
            Some(vec![json!("c"), json!("b"), json!("a")])
        );
        assert_eq!(
            sorted_reverse(&json!([1, 3, 2])).ok(),
            Some(vec![json!(3), json!(2), json!(1)])
        );
        assert_eq!(
            sorted_reverse(&json!(["a", 1]))
                .err()
                .map(|e| e.exception_line()),
            Some("TypeError: '<' not supported between instances of 'int' and 'str'".into())
        );
        assert_eq!(
            sorted_reverse(&json!(5)).err().map(|e| e.exception_line()),
            Some("TypeError: 'int' object is not iterable".into())
        );
    }

    #[test]
    fn items_bukan_teks() {
        assert_eq!(
            json_loads_arg(None).err().map(|e| e.exception_line()),
            Some("TypeError: the JSON object must be str, bytes or bytearray, not NoneType".into())
        );
    }
}
