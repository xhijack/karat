//! `frappe/desk/reportview.py:delete_items` (hapus massal Desk, docs/m3/delete.md 2.13): `items` (JSON) diurutkan
//! terbalik; lebih dari 10 item di-enqueue ke `delete_bulk` (D-4 S-DESK-01 sampai M4), selain itu `delete_bulk`
//! langsung lewat [`karat_doc::delete::delete_bulk`] (commit per item, rekursi untuk yang gagal). `doctype` kosong dan
//! item selain teks/bilangan bulat juga D-4 S-DESK-01 (Desk selalu mengirim `doctype` dan daftar nama). Urutan
//! `sorted(..., reverse=True)` meniru CPython 3.14 (`Objects/listobject.c`) sampai `TypeError`-nya; item bilangan bulat
//! yang akhirnya gagal dihapus menjadi `TypeError` dari `", ".join(undeleted_items)` seperti upstream (temuan review
//! L2-02/L3-03/L3-04/L6-02, K22).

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

/// Bilangan Python dari nilai JSON (`bool` adalah `int`): `int` tepat (`i128` cukup untuk `i64`/`u64` serde_json),
/// `float` apa adanya.
#[derive(Debug, Clone, Copy)]
enum PyNum {
    Int(i128),
    Float(f64),
}

impl PyNum {
    fn of(v: &Json) -> Option<PyNum> {
        match v {
            Json::Bool(b) => Some(PyNum::Int(i128::from(*b))),
            Json::Number(n) => match (n.as_i64(), n.as_u64()) {
                (Some(i), _) => Some(PyNum::Int(i128::from(i))),
                (None, Some(u)) => Some(PyNum::Int(i128::from(u))),
                (None, None) => n.as_f64().map(PyNum::Float),
            },
            _ => None,
        }
    }

    /// Perbandingan `int`/`float` tepat seperti `Objects/floatobject.c:float_richcompare` (tanpa pembulatan `int`
    /// besar ke `float`); `None` bila salah satunya NaN.
    fn cmp(self, other: PyNum) -> Option<Ordering> {
        match (self, other) {
            (PyNum::Int(a), PyNum::Int(b)) => Some(a.cmp(&b)),
            (PyNum::Float(a), PyNum::Float(b)) => a.partial_cmp(&b),
            (PyNum::Int(a), PyNum::Float(b)) => int_float_cmp(a, b),
            (PyNum::Float(a), PyNum::Int(b)) => int_float_cmp(b, a).map(Ordering::reverse),
        }
    }
}

/// `i <=> f` tepat (`i` dari JSON selalu dalam `u64`/`i64`, jadi `|i| < 2^64`).
fn int_float_cmp(i: i128, f: f64) -> Option<Ordering> {
    const LIMIT: f64 = 1.0e20; // > 2^64: di luar rentang int JSON
    if f.is_nan() {
        return None;
    }
    if f >= LIMIT {
        return Some(Ordering::Less);
    }
    if f <= -LIMIT {
        return Some(Ordering::Greater);
    }
    let whole = f.trunc();
    // |whole| < 1e20 dan bernilai bulat: konversi ke i128 tepat.
    let w = whole as i128;
    Some(match i.cmp(&w) {
        Ordering::Equal if f > whole => Ordering::Less,
        Ordering::Equal if f < whole => Ordering::Greater,
        o => o,
    })
}

/// `PyObject_RichCompareBool(a, b, Py_EQ)` untuk nilai hasil `json.loads`: bilangan (termasuk `bool`) numerik, list
/// dan dict per elemen, tipe berbeda tidak sama (tidak pernah melempar). NaN tidak bisa diurai `serde_json`, jadi
/// jalan pintas identitas CPython tidak berpengaruh.
fn py_eq(a: &Json, b: &Json) -> bool {
    if let (Some(x), Some(y)) = (PyNum::of(a), PyNum::of(b)) {
        return x.cmp(y) == Some(Ordering::Equal);
    }
    match (a, b) {
        (Json::Null, Json::Null) => true,
        (Json::String(x), Json::String(y)) => x == y,
        (Json::Array(x), Json::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| py_eq(p, q))
        }
        (Json::Object(x), Json::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| py_eq(v, w)))
        }
        _ => false,
    }
}

/// `PyObject_RichCompare(a, b, Py_LT)` (`Objects/object.c:do_richcompare`) untuk nilai hasil `json.loads`: bilangan
/// dengan bilangan, `str` dengan `str` (urutan code point = urutan byte UTF-8), `list` dengan `list`
/// (`Objects/listobject.c:list_richcompare_impl`: elemen pertama yang tidak sama dibandingkan dengan `<`, selain itu
/// panjangnya). Selain itu `TypeError` dengan nama tipe dalam urutan operan.
fn py_lt(a: &Json, b: &Json) -> FrappeResult<bool> {
    if let (Some(x), Some(y)) = (PyNum::of(a), PyNum::of(b)) {
        return Ok(x.cmp(y) == Some(Ordering::Less));
    }
    match (a, b) {
        (Json::String(x), Json::String(y)) => Ok(x < y),
        (Json::Array(x), Json::Array(y)) => match x.iter().zip(y).position(|(p, q)| !py_eq(p, q)) {
            Some(i) => py_lt(&x[i], &y[i]),
            None => Ok(x.len() < y.len()),
        },
        _ => Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "'<' not supported between instances of '{}' and '{}'",
                karat_db::query::py::type_name(a),
                karat_db::query::py::type_name(b)
            ),
        )),
    }
}

/// `MAX_MINRUN` CPython: list yang lebih pendek diurutkan sebagai satu run (`merge_compute_minrun(n) = n`), tanpa
/// merge.
const MAX_MINRUN: usize = 64;

/// Hasil `sorted(..., reverse=True)` yang tidak bisa dihitung tepat.
#[derive(Debug)]
enum SortError {
    /// Exception Python (`TypeError` perbandingan).
    Py(FrappeError),
    /// List >= 64 elemen yang tidak seragam: urutan perbandingan bergantung pada merge timsort (`merge_at`,
    /// galloping) yang tidak di-port.
    Merge(usize),
}

impl From<FrappeError> for SortError {
    fn from(e: FrappeError) -> Self {
        SortError::Py(e)
    }
}

/// `Objects/listobject.c:count_run` (CPython 3.14): panjang run di awal `lo`; run menurun (termasuk sub-run yang
/// sama) dibalik di tempat sehingga selalu menaik.
fn count_run(lo: &mut [Json]) -> FrappeResult<usize> {
    let nremaining = lo.len();
    // IF_NEXT_SMALLER = IFLT(lo[n], lo[n-1]); IF_NEXT_LARGER = IFLT(lo[n-1], lo[n]).
    let mut n = 1;
    while n < nremaining {
        if py_lt(&lo[n], &lo[n - 1])? {
            break;
        }
        n += 1;
    }
    if n == nremaining {
        return Ok(n);
    }
    if n > 1 {
        if py_lt(&lo[0], &lo[n - 1])? {
            return Ok(n);
        }
        lo[..n].reverse();
    }
    n += 1;
    let mut neq = 0usize;
    // REVERSE_LAST_NEQ: balik neq+1 elemen terakhir yang sama, berakhir di lo[n-1].
    let reverse_last_neq = |lo: &mut [Json], n: usize, neq: &mut usize| {
        if *neq > 0 {
            let k = *neq + 1;
            lo[n - k..n].reverse();
            *neq = 0;
        }
    };
    while n < nremaining {
        if py_lt(&lo[n], &lo[n - 1])? {
            reverse_last_neq(lo, n, &mut neq);
        } else if py_lt(&lo[n - 1], &lo[n])? {
            break;
        } else {
            neq += 1;
        }
        n += 1;
    }
    reverse_last_neq(lo, n, &mut neq);
    lo[..n].reverse();
    while n < nremaining {
        if py_lt(&lo[n], &lo[n - 1])? {
            break;
        }
        n += 1;
    }
    Ok(n)
}

/// `Objects/listobject.c:binarysort` (CPython 3.14, varian binary insertion): `a[..ok]` sudah urut; sisipkan
/// `a[ok..]` satu per satu dengan `IFLT(pivot, a[M])`.
fn binarysort(a: &mut [Json], ok: usize) -> FrappeResult<()> {
    let n = a.len();
    let mut ok = ok.max(1);
    while ok < n {
        let (mut l, mut r) = (0usize, ok);
        while l < r {
            let m = (l + r) >> 1;
            if py_lt(&a[ok], &a[m])? {
                r = m;
            } else {
                l = m + 1;
            }
        }
        a[l..=ok].rotate_right(1);
        ok += 1;
    }
    Ok(())
}

/// `sorted(items, reverse=True)` untuk hasil `json.loads` (dict -> kunci, str -> karakter), meniru
/// `Objects/listobject.c:list_sort_impl` CPython 3.14: `reverse_slice`, lalu untuk n < 64 satu run (`count_run`,
/// `binarysort` sampai n), lalu `reverse_slice` lagi. `TypeError` berasal dari perbandingan pertama yang gagal dengan
/// operan dalam urutan CPython. List >= 64 elemen hanya diurutkan bila semuanya `str` atau semuanya bilangan (tidak
/// bisa gagal); selain itu [`SortError::Merge`].
fn sorted_reverse(items: &Json) -> Result<Vec<Json>, SortError> {
    let mut list: Vec<Json> = match items {
        Json::Array(a) => a.clone(),
        Json::Object(m) => m.keys().cloned().map(Json::String).collect(),
        Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
        other => {
            return Err(SortError::Py(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "'{}' object is not iterable",
                    karat_db::query::py::type_name(other)
                ),
            )));
        }
    };
    let n = list.len();
    if n < 2 {
        return Ok(list);
    }
    if n >= MAX_MINRUN {
        let all_str = list.iter().all(Json::is_string);
        let all_num = list.iter().all(|v| PyNum::of(v).is_some());
        if !(all_str || all_num) {
            return Err(SortError::Merge(n));
        }
        // Tidak bisa gagal; stabil seperti `sorted(..., reverse=True)` (urutan asli untuk elemen yang sama).
        list.sort_by(|a, b| match (PyNum::of(a), PyNum::of(b)) {
            (Some(x), Some(y)) => y.cmp(x).unwrap_or(Ordering::Equal),
            _ => b.as_str().cmp(&a.as_str()),
        });
        return Ok(list);
    }
    list.reverse();
    let run = count_run(&mut list)?;
    if run < n {
        binarysort(&mut list, run)?;
    }
    list.reverse();
    Ok(list)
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

/// `", ".join(items)` Python: elemen pertama yang bukan `str` -> `TypeError: sequence item {i}: expected str instance,
/// {tipe} found` (`Objects/unicodeobject.c:PyUnicode_Join`).
fn join_str(items: &[Json]) -> FrappeResult<()> {
    match items.iter().position(|v| !v.is_string()) {
        Some(i) => Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "sequence item {i}: expected str instance, {} found",
                karat_db::query::py::type_name(&items[i])
            ),
        )),
        None => Ok(()),
    }
}

/// `@frappe.whitelist(methods=["POST", "DELETE"]) def delete_items()` (argumen dari `frappe.form_dict`).
fn delete_items<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let items = json_loads_arg(ctx.form_dict.get("items"))?;
        let items = match sorted_reverse(&items) {
            Ok(items) => items,
            Err(SortError::Py(e)) => return Err(e),
            Err(SortError::Merge(n)) => {
                // STUB S-DESK-01: lebih dari 10 item (di sini >= 64 bertipe campuran): `sorted` CPython menempuh merge
                // timsort yang tidak di-port, jadi perbandingan yang gagal (atau tidak) tidak bisa ditiru; tanpa
                // `TypeError` upstream lanjut ke `frappe.enqueue(delete_bulk)`.
                return Err(FrappeError::not_implemented(format!(
                    "delete_items {n} item bertipe campuran (urutan merge sorted)"
                )));
            }
        };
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
        let undeleted = original_items(&undeleted, &named);
        // Cabang `elif undeleted_items:` menyusun pesan `msgprint` "Failed to delete ..." lebih dulu; item bilangan
        // bulat membuat `", ".join(undeleted_items)` melempar (item yang sudah sukses tetap ter-commit).
        join_str(&undeleted)?;
        Ok(Some(Json::Array(undeleted)))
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

    fn sort_err(v: Json) -> Option<String> {
        match sorted_reverse(&v) {
            Err(SortError::Py(e)) => Some(e.exception_line()),
            Err(SortError::Merge(n)) => Some(format!("merge {n}")),
            Ok(_) => None,
        }
    }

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
            sort_err(json!(5)),
            Some("TypeError: 'int' object is not iterable".into())
        );
        // dict -> kunci, str -> karakter (`sorted("bca", reverse=True)` lewat binarysort).
        assert_eq!(
            sorted_reverse(&json!({"b": 1, "a": 2})).ok(),
            Some(vec![json!("b"), json!("a")])
        );
        assert_eq!(
            sorted_reverse(&json!("bca")).ok(),
            Some(vec![json!("c"), json!("b"), json!("a")])
        );
    }

    /// Ekspektasi dari Python 3.14.8 container oracle: `sorted(json.loads(x), reverse=True)` (scratch `sortprobe.py`
    /// laporan S21; sebagian juga di `scenarios/write/delete/review_items_sort_type.yaml`).
    #[test]
    fn urutan_operan_typeerror_seperti_cpython() {
        let te = |a: &str, b: &str| {
            Some(format!(
                "TypeError: '<' not supported between instances of '{a}' and '{b}'"
            ))
        };
        let cases: Vec<(Json, Option<String>)> = vec![
            (json!(["a", 1]), te("str", "int")),
            (json!([1, "a"]), te("int", "str")),
            (json!(["a", "b", 1]), te("str", "int")),
            (json!([1, 2, "a"]), te("int", "str")),
            (json!(["a", true]), te("str", "bool")),
            (json!([1.5, "a"]), te("float", "str")),
            (json!([null, "a"]), te("NoneType", "str")),
            (json!([1, "a", 2]), te("str", "int")),
            (json!([3, "a", 1]), te("str", "int")),
            (json!(["b", "a", 1]), te("str", "int")),
            (json!([1, 1, "a"]), te("int", "str")),
            (json!(["a", "a", 1]), te("str", "int")),
            (json!([2, 1, "a"]), te("int", "str")),
            (json!([1, 2, 3, "a", 0]), te("str", "int")),
            (json!([5, 4, "x", 3, 2]), te("str", "int")),
            (json!([["a"], [1]]), te("str", "int")),
            (json!([[1], ["a"]]), te("int", "str")),
            (json!([["a", 1], ["a", "b"]]), te("int", "str")),
            (json!([{"a": 1}, {"b": 2}]), te("dict", "dict")),
            (json!([null, null]), te("NoneType", "NoneType")),
            (json!([[], "a"]), te("list", "str")),
            (json!(["a", []]), te("str", "list")),
            (json!([[1, null], [1, "a"]]), te("NoneType", "str")),
            (json!([2, 3, 1, "a"]), te("int", "str")),
            (json!(["c", "a", "b", 1]), te("str", "int")),
            (json!([1, 3, 2, "z", "y"]), te("int", "str")),
        ];
        for (input, want) in cases {
            assert_eq!(sort_err(input.clone()), want, "{input}");
        }
    }

    /// Hasil urut yang berhasil, termasuk stabilitas elemen sama (`1` dan `1.0`, `True` dan `1`) dan list leksikografis.
    #[test]
    fn hasil_urut_seperti_cpython() {
        let ok = |v: Json| sorted_reverse(&v).ok().map(Json::Array);
        assert_eq!(ok(json!([["a"], ["b"]])), Some(json!([["b"], ["a"]])));
        assert_eq!(ok(json!([[1], [1, 2]])), Some(json!([[1, 2], [1]])));
        assert_eq!(ok(json!([true, 1, 0.5])), Some(json!([true, 1, 0.5])));
        assert_eq!(ok(json!([1, 1.0])), Some(json!([1, 1.0])));
        assert_eq!(ok(json!([0, false])), Some(json!([0, false])));
        assert_eq!(ok(json!([false, 0])), Some(json!([false, 0])));
        assert_eq!(ok(json!([[null], [null]])), Some(json!([[null], [null]])));
        assert_eq!(
            ok(json!([3, 1, 2, 5, 4, 1, 9, 0])),
            Some(json!([9, 5, 4, 3, 2, 1, 1, 0]))
        );
        assert_eq!(
            ok(json!(["d", "a", "c", "a", "b"])),
            Some(json!(["d", "c", "b", "a", "a"]))
        );
    }

    /// >= 64 elemen: seragam diurutkan, campuran D-4 (merge timsort tidak di-port).
    #[test]
    fn list_panjang() {
        let strs: Vec<Json> = (0..70).map(|i| json!(format!("n{i:02}"))).collect();
        let out = sorted_reverse(&Json::Array(strs)).ok().unwrap_or_default();
        assert_eq!(out.first(), Some(&json!("n69")));
        assert_eq!(out.last(), Some(&json!("n00")));
        let nums: Vec<Json> = (0..64).map(|i| json!(i)).collect();
        let out = sorted_reverse(&Json::Array(nums)).ok().unwrap_or_default();
        assert_eq!(out.first(), Some(&json!(63)));
        let mut mixed: Vec<Json> = (0..63).map(|i| json!(i)).collect();
        mixed.push(json!("a"));
        assert_eq!(
            sort_err(Json::Array(mixed.clone())),
            Some("merge 64".into())
        );
        mixed.pop();
        mixed.push(json!("a"));
        mixed.remove(0);
        // 63 elemen: satu run, TypeError tepat.
        assert_eq!(
            sort_err(Json::Array(mixed)),
            Some("TypeError: '<' not supported between instances of 'int' and 'str'".into())
        );
    }

    #[test]
    fn bilangan_int_float_tepat() {
        assert_eq!(
            PyNum::Int(9_007_199_254_740_993).cmp(PyNum::Float(9_007_199_254_740_992.0)),
            Some(Ordering::Greater)
        );
        assert_eq!(
            PyNum::Float(1.5).cmp(PyNum::Int(1)),
            Some(Ordering::Greater)
        );
        assert_eq!(PyNum::Int(-2).cmp(PyNum::Float(-1.5)), Some(Ordering::Less));
        assert_eq!(
            PyNum::Int(i128::from(u64::MAX)).cmp(PyNum::Float(1e300)),
            Some(Ordering::Less)
        );
        assert_eq!(PyNum::Int(1).cmp(PyNum::Float(1.0)), Some(Ordering::Equal));
        assert!(py_eq(&json!({"a": [1, "x"]}), &json!({"a": [1.0, "x"]})));
        assert!(!py_eq(&json!({"a": 1}), &json!({"b": 1})));
        assert!(!py_eq(&json!("1"), &json!(1)));
    }

    /// `", ".join(undeleted_items)` (`reportview.py:delete_bulk` cabang `elif undeleted_items:`).
    #[test]
    fn join_item_bukan_str() {
        assert!(join_str(&[json!("a"), json!("b")]).is_ok());
        assert!(join_str(&[]).is_ok());
        assert_eq!(
            join_str(&[json!(7), json!(3)])
                .err()
                .map(|e| e.exception_line()),
            Some("TypeError: sequence item 0: expected str instance, int found".into())
        );
        assert_eq!(
            join_str(&[json!("a"), json!(3)])
                .err()
                .map(|e| e.exception_line()),
            Some("TypeError: sequence item 1: expected str instance, int found".into())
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
