//! `frappe/desk/reportview.py:delete_items` (Desk bulk delete, docs/m3/delete.md 2.13): `items` (JSON) are sorted in
//! reverse; more than 10 items are enqueued to `delete_bulk` (job queue, M5-D9 a: pushed directly like upstream, run by
//! the worker; body `{}`), otherwise `delete_bulk` directly through [`karat_doc::delete::delete_bulk_items`] (a commit
//! per item with an after-commit flush, a `progress` event if >= 5 items, msgprint `realtime=True`, recursion for the
//! failed ones; W10, M4-D10). A falsy `doctype` reads `dt`/`dn` from `form_dict` (`frappe.delete_doc(None, d)`), a
//! DocType and items that are not text follow `model/delete_doc.py:delete_doc`. The order of
//! `sorted(..., reverse=True)` replicates CPython 3.14 (`Objects/listobject.c`) including its `TypeError`; failed items
//! that are not text become the `TypeError` of `", ".join(undeleted_items)`, as upstream (review findings
//! L2-02/L3-03/L3-04/L6-02, K22). A list of >= 64 items of mixed types (timsort merge) is answered with D-4 S-DESK-06.

use karat_core::jobs::EnqueueRequest;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_doc::delete::{self, BulkTarget};
use karat_http::registry::JobSpec;
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::{Map, Value as Json};
use std::cmp::Ordering;

/// The limit `len(items) > 10` before `frappe.enqueue`.
const DIRECT_LIMIT: usize = 10;

/// `json.loads(x)` for a `form_dict` value (not text -> `TypeError`).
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

/// Python number from a JSON value (`bool` is an `int`): an exact `int` (`i128` is enough for serde_json's
/// `i64`/`u64`), a `float` as it is.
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

    /// Exact `int`/`float` comparison like `Objects/floatobject.c:float_richcompare` (without rounding a big `int`
    /// to `float`); `None` if either one is NaN.
    fn cmp(self, other: PyNum) -> Option<Ordering> {
        match (self, other) {
            (PyNum::Int(a), PyNum::Int(b)) => Some(a.cmp(&b)),
            (PyNum::Float(a), PyNum::Float(b)) => a.partial_cmp(&b),
            (PyNum::Int(a), PyNum::Float(b)) => int_float_cmp(a, b),
            (PyNum::Float(a), PyNum::Int(b)) => int_float_cmp(b, a).map(Ordering::reverse),
        }
    }
}

/// Exact `i <=> f` (`i` from JSON is always within `u64`/`i64`, so `|i| < 2^64`).
fn int_float_cmp(i: i128, f: f64) -> Option<Ordering> {
    const LIMIT: f64 = 1.0e20; // > 2^64: outside the JSON int range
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
    // |whole| < 1e20 and has a whole value: the conversion to i128 is exact.
    let w = whole as i128;
    Some(match i.cmp(&w) {
        Ordering::Equal if f > whole => Ordering::Less,
        Ordering::Equal if f < whole => Ordering::Greater,
        o => o,
    })
}

/// `PyObject_RichCompareBool(a, b, Py_EQ)` for `json.loads` values: numbers (including `bool`) numerically, list
/// and dict per element, different types are not equal (never raises). `serde_json` cannot parse NaN, so
/// CPython's identity shortcut has no effect.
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

/// `PyObject_RichCompare(a, b, Py_LT)` (`Objects/object.c:do_richcompare`) for `json.loads` values: number
/// with number, `str` with `str` (code point order = UTF-8 byte order), `list` with `list`
/// (`Objects/listobject.c:list_richcompare_impl`: the first element that is not equal is compared with `<`, otherwise
/// the lengths). Anything else is a `TypeError` with the type names in operand order.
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

/// CPython's `MAX_MINRUN`: a shorter list is sorted as a single run (`merge_compute_minrun(n) = n`), without
/// a merge.
const MAX_MINRUN: usize = 64;

/// A `sorted(..., reverse=True)` result that cannot be computed exactly.
#[derive(Debug)]
enum SortError {
    /// Python exception (comparison `TypeError`).
    Py(FrappeError),
    /// A list of >= 64 elements that is not uniform: the order of comparisons depends on the timsort merge (`merge_at`,
    /// galloping), which is not ported.
    Merge(usize),
}

impl From<FrappeError> for SortError {
    fn from(e: FrappeError) -> Self {
        SortError::Py(e)
    }
}

/// `Objects/listobject.c:count_run` (CPython 3.14): the length of the run at the start of `lo`; a descending run
/// (including sub-runs of equal elements) is reversed in place, so it is always ascending.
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
    // REVERSE_LAST_NEQ: reverse the last neq+1 equal elements, ending at lo[n-1].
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

/// `Objects/listobject.c:binarysort` (CPython 3.14, binary insertion variant): `a[..ok]` is already sorted; insert
/// `a[ok..]` one by one with `IFLT(pivot, a[M])`.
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

/// `sorted(items, reverse=True)` for a `json.loads` value (dict -> keys, str -> characters), replicating
/// `Objects/listobject.c:list_sort_impl` of CPython 3.14: `reverse_slice`, then for n < 64 a single run (`count_run`,
/// `binarysort` up to n), then `reverse_slice` again. The `TypeError` comes from the first comparison that fails, with
/// the operands in CPython's order. A list of >= 64 elements is only sorted if all of them are `str` or all are numbers
/// (cannot fail); otherwise [`SortError::Merge`].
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
        // Cannot fail; stable like `sorted(..., reverse=True)` (the original order for equal elements).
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

/// Target of `frappe.delete_doc(doctype, d)` per item (`model/delete_doc.py:delete_doc`): a falsy `doctype` reads `dt`
/// and `dn` from `frappe.form_dict` (the item name is replaced by `dn`). A text DocType is passed on to
/// [`delete::delete_bulk_items`] (`is_virtual_doctype` there: unknown DocType `DoesNotExistError`); a DocType that is
/// not text fails in `is_virtual_doctype` (`@site_cache`: list/dict unhashable; float `ValueError`; int/bool without a
/// tabDocType row `DoesNotExistError`; an int/bool that matches continues as a DocType that is not text and fails
/// without a message).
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
    // `None`: a text DocType (`None` -> "None", like `frappe.get_meta(None)`); `Some`: the error of every item.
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
                // `frappe.db.exists(<number>, name)` -> `frappe.qb.DocType(<number>)`: TypeError, caught without a
                // message.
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

/// Errors of `is_virtual_doctype(dt)` that do not need the DB: list/dict (`@site_cache` unhashable) and float
/// (`frappe.db.get_value("DocType", <float>)`: `ValueError`). Both are caught by `except Exception` without a message.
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

/// `@frappe.whitelist(methods=["POST", "DELETE"]) def delete_items()` (arguments from `frappe.form_dict`).
fn delete_items<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let items = json_loads_arg(ctx.form_dict.get("items"))?;
        let items = match sorted_reverse(&items) {
            Ok(items) => items,
            Err(SortError::Py(e)) => return Err(e),
            Err(SortError::Merge(n)) => {
                // STUB S-DESK-06: >= 64 items of mixed types: CPython's `sorted` goes through the timsort merge
                // (`Objects/listobject.c:merge_at`), which is not ported, so the comparison that fails (or does not)
                // cannot be replicated; without a `TypeError` upstream continues to `frappe.enqueue(delete_bulk)`.
                return Err(FrappeError::not_implemented(format!(
                    "delete_items {n} items of mixed types (sorted merge order)"
                )));
            }
        };
        let doctype = ctx.form_dict.get("doctype").cloned().unwrap_or(Json::Null);
        // `str(doctype)` for the `progress` title and the msgprint messages of `delete_bulk`.
        let label = karat_db::query::py::str_of(&doctype);
        if items.len() > DIRECT_LIMIT {
            // `frappe.enqueue("frappe.desk.reportview.delete_bulk", doctype=doctype, items=items)`, then `return
            // None` (body `{}`): enqueued directly (already in the queue before the request commits), run by the worker
            // as the session user with an empty job `form_dict` (M5-D9 a).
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

/// Handler of the job `frappe.desk.reportview.delete_bulk(doctype, items)` (run by the worker; job `Ctx` without a
/// request, empty `form_dict`).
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
    fn reverse_sorted() {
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
        // dict -> keys, str -> characters (`sorted("bca", reverse=True)` through binarysort).
        assert_eq!(
            sorted_reverse(&json!({"b": 1, "a": 2})).ok(),
            Some(vec![json!("b"), json!("a")])
        );
        assert_eq!(
            sorted_reverse(&json!("bca")).ok(),
            Some(vec![json!("c"), json!("b"), json!("a")])
        );
    }

    /// Expectations from Python 3.14.8 of the oracle container: `sorted(json.loads(x), reverse=True)` (scratch
    /// `sortprobe.py` of the S21 report; some also in `scenarios/write/delete/review_items_sort_type.yaml`).
    #[test]
    fn typeerror_operand_order_like_cpython() {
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

    /// Successful sort results, including the stability of equal elements (`1` and `1.0`, `True` and `1`) and
    /// lexicographic lists.
    #[test]
    fn sort_result_like_cpython() {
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

    /// >= 64 elements: uniform ones are sorted, mixed ones D-4 (timsort merge not ported).
    #[test]
    fn long_lists() {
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
        // 63 elements: a single run, exact TypeError.
        assert_eq!(
            sort_err(Json::Array(mixed)),
            Some("TypeError: '<' not supported between instances of 'int' and 'str'".into())
        );
    }

    #[test]
    fn exact_int_float_numbers() {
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
    fn non_text_doctype_error_without_db() {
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
    fn non_text_items() {
        assert_eq!(
            json_loads_arg(None).err().map(|e| e.exception_line()),
            Some("TypeError: the JSON object must be str, bytes or bytearray, not NoneType".into())
        );
    }
}
