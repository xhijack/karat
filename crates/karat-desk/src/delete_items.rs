//! `frappe/desk/reportview.py:delete_items` (hapus massal Desk, docs/m3/delete.md 2.13): `items` (JSON) diurutkan
//! terbalik; lebih dari 10 item di-enqueue ke `delete_bulk` (D-4 S-DESK-01 sampai M4), selain itu `delete_bulk`
//! langsung lewat [`karat_doc::delete::delete_bulk`] (commit per item, rekursi untuk yang gagal). `doctype` kosong dan
//! item selain teks/bilangan bulat juga D-4 S-DESK-01 (Desk selalu mengirim `doctype` dan daftar nama).

use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_doc::delete;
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

/// Nama item untuk `delete_bulk`: teks apa adanya, bilangan bulat lewat `str()` (DocType autoincrement; nama di kolom
/// `bigint` cocok dengan teks). Tipe lain (None, float, bool, list, dict) `None`: `frappe.delete_doc(doctype, d)`
/// memperlakukannya khusus (None = tanpa hapus, list = beberapa nama, float tidak bisa diiterasi).
fn bulk_name(item: &Json) -> Option<String> {
    match item {
        Json::String(s) => Some(s.clone()),
        Json::Number(n) if n.is_i64() || n.is_u64() => Some(n.to_string()),
        _ => None,
    }
}

/// Item yang gagal dihapus dikembalikan dengan nilai aslinya (`undeleted_items.append(d)`).
fn original_items(undeleted: &[String], items: &[(String, Json)]) -> Vec<Json> {
    undeleted
        .iter()
        .map(|u| {
            items
                .iter()
                .find(|(n, _)| n == u)
                .map_or_else(|| Json::String(u.clone()), |(_, j)| j.clone())
        })
        .collect()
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
        let Some(doctype) = doctype.as_str().filter(|d| !d.is_empty()) else {
            // STUB S-DESK-01: `doctype` kosong: `frappe.delete_doc(None, d)` membaca `dt`/`dn` dari `form_dict`.
            return Err(FrappeError::not_implemented(
                "delete_items tanpa doctype (frappe.delete_doc membaca dt/dn dari form_dict)",
            ));
        };
        let mut named = Vec::with_capacity(items.len());
        for item in items {
            let Some(name) = bulk_name(&item) else {
                // STUB S-DESK-01: item bukan teks/bilangan bulat (`frappe.delete_doc(doctype, d)` dengan None, float,
                // bool, list, atau dict).
                return Err(FrappeError::not_implemented(format!(
                    "delete_items item bertipe {}",
                    karat_db::query::py::type_name(&item)
                )));
            };
            named.push((name, item));
        }
        let names = named.iter().map(|(n, _)| n.clone()).collect();
        // `delete_bulk(doctype, items)`: commit per item, item gagal di-rollback lalu dicoba ulang (`karat_doc::delete`).
        let undeleted = delete::delete_bulk(ctx, doctype, names).await?;
        Ok(Some(Json::Array(original_items(&undeleted, &named))))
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
    fn nama_item_bulk() {
        assert_eq!(bulk_name(&json!("a")), Some("a".into()));
        assert_eq!(bulk_name(&json!(5)), Some("5".into()));
        assert_eq!(bulk_name(&json!(5.0)), None);
        assert_eq!(bulk_name(&json!(true)), None);
        assert_eq!(bulk_name(&Json::Null), None);
        assert_eq!(bulk_name(&json!(["a"])), None);
        let named = vec![("7".to_owned(), json!(7)), ("x".to_owned(), json!("x"))];
        assert_eq!(
            original_items(&["7".to_owned(), "x".to_owned()], &named),
            vec![json!(7), json!("x")]
        );
        assert!(original_items(&[], &named).is_empty());
    }

    #[test]
    fn items_bukan_teks() {
        assert_eq!(
            json_loads_arg(None).err().map(|e| e.exception_line()),
            Some("TypeError: the JSON object must be str, bytes or bytearray, not NoneType".into())
        );
    }
}
