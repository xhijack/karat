//! `frappe/desk/reportview.py:delete_items` (hapus massal Desk, docs/m3/delete.md 2.13): `items` (JSON) diurutkan
//! terbalik; lebih dari 10 item di-enqueue ke `delete_bulk` (antrean job, M5-D9 a: didorong langsung seperti upstream,
//! dijalankan worker; body `{}`),
//! selain itu `delete_bulk` langsung lewat [`karat_doc::delete::delete_bulk_items`] (commit per item dengan flush
//! after-commit, event `progress` bila >= 5 item, msgprint `realtime=True`, rekursi untuk yang gagal; W10, M4-D10).
//! `doctype` falsy membaca `dt`/`dn` dari `form_dict` (`frappe.delete_doc(None, d)`), DocType dan item bukan teks
//! mengikuti `model/delete_doc.py:delete_doc`. Urutan `sorted(..., reverse=True)` meniru CPython 3.14
//! (`Objects/listobject.c`) sampai `TypeError`-nya; item gagal yang bukan teks menjadi `TypeError` dari
//! `", ".join(undeleted_items)` seperti upstream (temuan review L2-02/L3-03/L3-04/L6-02, K22). Daftar >= 64 item
//! bertipe campuran (merge timsort) dijawab D-4 S-DESK-06.

use karat_core::jobs::EnqueueRequest;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_doc::delete::{self, BulkTarget};
use karat_http::registry::JobSpec;
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::{Map, Value as Json};
use std::cmp::Ordering;

/// Batas `len(items) > 10` sebelum `frappe.enqueue`.
const DIRECT_LIMIT: usize = 10;

/// `json.loads(x)` untuk nilai `form_dict` (bukan teks -> `TypeError`).
fn json_loads_arg(v: Option<&Json>) -> FrappeResult<Json> {
    match v {
        Some(Json::String(s)) => karat_meta::user_settings::json_loads_stdlib(s),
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

/// Target `frappe.delete_doc(doctype, d)` per item (`model/delete_doc.py:delete_doc`): `doctype` falsy membaca `dt` dan
/// `dn` dari `frappe.form_dict` (nama item diganti `dn`). DocType teks diteruskan ke [`delete::delete_bulk_items`]
/// (`is_virtual_doctype` di sana: DocType tak dikenal `DoesNotExistError`); DocType bukan teks gagal di
/// `is_virtual_doctype` (`@site_cache`: list/dict unhashable; float `ValueError`; int/bool tanpa baris tabDocType
/// `DoesNotExistError`; int/bool yang cocok lanjut sebagai DocType bukan teks dan gagal tanpa pesan).
async fn bulk_targets(
    ctx: &mut Ctx,
    doctype: &Json,
    items: Vec<Json>,
) -> FrappeResult<Vec<(Json, BulkTarget)>> {
    let (dt, dn) = if karat_db::query::py::truthy(doctype) {
        (doctype.clone(), None)
    } else {
        (
            ctx.form_dict.get("dt").cloned().unwrap_or(Json::Null),
            Some(ctx.form_dict.get("dn").cloned().unwrap_or(Json::Null)),
        )
    };
    let fail = |exc, message: String, thrown| BulkTarget::Fail {
        exc,
        message,
        thrown,
    };
    // `None`: DocType teks (`None` -> "None", seperti `frappe.get_meta(None)`); `Some`: galat setiap item.
    let failure = match &dt {
        Json::String(_) | Json::Null => None,
        _ if static_failure(&dt).is_some() => static_failure(&dt),
        _ => {
            let key = match &dt {
                Json::Bool(b) => karat_core::Value::Int(i64::from(*b)),
                other => karat_doc::pyval::from_json(other),
            };
            let rows = karat_db::sql(
                &mut ctx.db,
                "SELECT `name` FROM `tabDocType` WHERE `name` = ? LIMIT 1",
                &[key],
            )
            .await?;
            Some(if rows.is_empty() {
                fail(
                    ExcType::DoesNotExistError,
                    format!("DocType {} not found", karat_db::query::py::str_of(&dt)),
                    true,
                )
            } else {
                // `frappe.db.exists(<angka>, name)` -> `frappe.qb.DocType(<angka>)`: TypeError, ditangkap tanpa pesan.
                fail(
                    ExcType::TypeError,
                    format!(
                        "expected string or bytes-like object, got '{}'",
                        karat_db::query::py::type_name(&dt)
                    ),
                    false,
                )
            })
        }
    };
    let doctype = match &dt {
        Json::String(s) => s.clone(),
        _ => "None".to_owned(),
    };
    Ok(items
        .into_iter()
        .map(|d| {
            let target = failure.clone().unwrap_or_else(|| BulkTarget::Doc {
                doctype: doctype.clone(),
                name: dn.clone().unwrap_or_else(|| d.clone()),
            });
            (d, target)
        })
        .collect())
}

/// Galat `is_virtual_doctype(dt)` yang tidak butuh DB: list/dict (`@site_cache` unhashable) dan float
/// (`frappe.db.get_value("DocType", <float>)`: `ValueError`). Keduanya ditangkap `except Exception` tanpa pesan.
fn static_failure(dt: &Json) -> Option<BulkTarget> {
    let (exc, message) = match dt {
        Json::Array(_) | Json::Object(_) => {
            let t = karat_db::query::py::type_name(dt);
            (
                ExcType::TypeError,
                format!("cannot use 'tuple' as a dict key (unhashable type: '{t}')"),
            )
        }
        Json::Number(n) if n.as_i64().is_none() && n.as_u64().is_none() => (
            ExcType::ValueError,
            "Unsupported filters type: float".to_owned(),
        ),
        _ => return None,
    };
    Some(BulkTarget::Fail {
        exc,
        message,
        thrown: false,
    })
}

/// Path job `frappe.enqueue("frappe.desk.reportview.delete_bulk", doctype=doctype, items=items)`.
const DELETE_BULK: &str = "frappe.desk.reportview.delete_bulk";

/// `@frappe.whitelist(methods=["POST", "DELETE"]) def delete_items()` (argumen dari `frappe.form_dict`).
fn delete_items<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let items = json_loads_arg(ctx.form_dict.get("items"))?;
        let items = match sorted_reverse(&items) {
            Ok(items) => items,
            Err(SortError::Py(e)) => return Err(e),
            Err(SortError::Merge(n)) => {
                // STUB S-DESK-06: >= 64 item bertipe campuran: `sorted` CPython menempuh merge timsort
                // (`Objects/listobject.c:merge_at`) yang tidak di-port, jadi perbandingan yang gagal (atau tidak)
                // tidak bisa ditiru; tanpa `TypeError` upstream lanjut ke `frappe.enqueue(delete_bulk)`.
                return Err(FrappeError::not_implemented(format!(
                    "delete_items {n} item bertipe campuran (urutan merge sorted)"
                )));
            }
        };
        let doctype = ctx.form_dict.get("doctype").cloned().unwrap_or(Json::Null);
        // `str(doctype)` untuk judul `progress` dan pesan msgprint `delete_bulk`.
        let label = karat_db::query::py::str_of(&doctype);
        if items.len() > DIRECT_LIMIT {
            // `frappe.enqueue("frappe.desk.reportview.delete_bulk", doctype=doctype, items=items)` lalu `return
            // None` (body `{}`): enqueue langsung (sudah di antrean sebelum request commit), dijalankan worker
            // sebagai user sesi dengan `form_dict` job kosong (M5-D9 a).
            let mut job = EnqueueRequest::new(DELETE_BULK);
            job.kwargs.insert("doctype".into(), doctype);
            job.kwargs.insert("items".into(), Json::Array(items));
            ctx.enqueue(job).await?;
            return Ok(None);
        }
        let targets = bulk_targets(ctx, &doctype, items).await?;
        let undeleted = delete::delete_bulk_items(ctx, &label, targets).await?;
        Ok(Some(Json::Array(undeleted)))
    })
}

/// Handler job `frappe.desk.reportview.delete_bulk(doctype, items)` (dijalankan worker; `Ctx` job tanpa request,
/// `form_dict` kosong).
fn delete_bulk_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let doctype = kwargs.get("doctype").cloned().unwrap_or(Json::Null);
        let items = match kwargs.get("items") {
            Some(Json::Array(items)) => items.clone(),
            other => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!(
                        "'{}' object is not iterable",
                        karat_db::query::py::type_name(other.unwrap_or(&Json::Null))
                    ),
                ));
            }
        };
        let label = karat_db::query::py::str_of(&doctype);
        let targets = bulk_targets(ctx, &doctype, items).await?;
        let undeleted = delete::delete_bulk_items(ctx, &label, targets).await?;
        Ok(Some(Json::Array(undeleted)))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.reportview.delete_items", delete_items)
            .methods(&["POST", "DELETE"]),
    );
    reg.job(JobSpec::new(DELETE_BULK, delete_bulk_job));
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

    #[test]
    fn galat_doctype_bukan_teks_tanpa_db() {
        let msg = |v: Json| match static_failure(&v) {
            Some(BulkTarget::Fail {
                exc,
                message,
                thrown,
            }) => Some(format!("{}: {message} {thrown}", exc.name())),
            _ => None,
        };
        assert_eq!(
            msg(json!(["KT Simple"])),
            Some(
                "TypeError: cannot use 'tuple' as a dict key (unhashable type: 'list') false"
                    .into()
            )
        );
        assert_eq!(
            msg(json!({"a": 1})),
            Some(
                "TypeError: cannot use 'tuple' as a dict key (unhashable type: 'dict') false"
                    .into()
            )
        );
        assert_eq!(
            msg(json!(1.5)),
            Some("ValueError: Unsupported filters type: float false".into())
        );
        assert_eq!(msg(json!(5)), None);
        assert_eq!(msg(json!("KT Simple")), None);
    }

    #[test]
    fn items_bukan_teks() {
        assert_eq!(
            json_loads_arg(None).err().map(|e| e.exception_line()),
            Some("TypeError: the JSON object must be str, bytes or bytearray, not NoneType".into())
        );
    }
}
