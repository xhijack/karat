//! `frappe/desk/form/utils.py` method whitelisted timeline II (M5 S19, FR-DESK-7, `docs/m5/timeline.md` 2.2, 2.3,
//! 2.12): `add_comment`, `update_comment`, `update_comment_publicity`, `get_next` (`_sort_field_fallback`).
//! Controller Comment ([`karat_doc::comment`]) menjalankan `validate`, `after_insert`, dan `on_update`.
//!
//! Bug upstream yang ditiru: `add_comment` mewajibkan `comment_email`/`comment_by` (500 `TypeError` bila kurang)
//! tetapi mengabaikan nilainya (T-10); `update_comment` bukan pemilik 403, `update_comment_publicity` bukan pemilik
//! 417 `ValidationError` (T-11); `get_next` tanpa hasil hanya `_server_messages` "No further records" (T-17).

use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_db::query::{Access, GetQuery, QueryMode};
use karat_doc::{DocState, pyval};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::PermEnv;
use serde_json::{Value as Json, json};

const ADD_COMMENT: &str = "frappe.desk.form.utils.add_comment";
const UPDATE_COMMENT: &str = "frappe.desk.form.utils.update_comment";
const UPDATE_COMMENT_PUBLICITY: &str = "frappe.desk.form.utils.update_comment_publicity";
const GET_NEXT: &str = "frappe.desk.form.utils.get_next";

fn arg_str(args: &Args, name: &str) -> String {
    args.str(name).unwrap_or_default().to_owned()
}

/// `frappe.get_cached_value("User", user, field)` truthy.
async fn user_flag(ctx: &mut Ctx, user: &str, field: &str) -> FrappeResult<bool> {
    let sql = format!(
        "SELECT {} AS v FROM `tabUser` WHERE `name` = ?",
        karat_db::quote_ident(field)
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(user)]).await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("v"))
        .is_some_and(pyval::truthy))
}

/// `frappe.get_lazy_doc(dt, dn, check_permission=True)` lalu `extract_images_from_html(reference_doc, content,
/// is_private=True)`.
async fn content_with_images(
    ctx: &mut Ctx,
    reference_doctype: &str,
    reference_name: &Json,
    content: &str,
) -> FrappeResult<String> {
    let doc = crate::rest::get_lazy_doc(ctx, reference_doctype, reference_name).await?;
    karat_perm::check_permission(ctx, &doc, "read").await?;
    let dt = Value::from(doc.doctype.as_str());
    let dn = doc.get("name").cloned().unwrap_or(Value::Null);
    Ok(
        karat_doc::file::attach::extract_images_from_html(ctx, content, (&dt, &dn), true)
            .await?
            .unwrap_or_else(|| content.to_owned()),
    )
}

/// `add_comment(reference_doctype, reference_name, content, comment_email, comment_by)` (29-52), `methods=["POST",
/// "PUT"]`: Comment `comment_type="Comment"` dengan `comment_email` = user sesi dan `comment_by` = `get_fullname()`
/// (argumen klien diabaikan), `insert(ignore_permissions=True)`, follow bila `follow_commented_documents`; respons
/// `Comment.as_dict()` tanpa nilai None.
fn add_comment<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let reference_doctype = arg_str(&args, "reference_doctype");
        let reference_name = arg_str(&args, "reference_name");
        let content = arg_str(&args, "content");
        let content = content_with_images(
            ctx,
            &reference_doctype,
            &Json::String(reference_name.clone()),
            &content,
        )
        .await?;
        let user = ctx.user.clone();
        let fullname = karat_doc::share::fullname(ctx, None).await?;
        let mut values = indexmap::IndexMap::new();
        values.insert("comment_type".to_owned(), Value::from("Comment"));
        values.insert(
            "reference_doctype".to_owned(),
            Value::from(reference_doctype.as_str()),
        );
        values.insert(
            "reference_name".to_owned(),
            Value::from(reference_name.as_str()),
        );
        values.insert("comment_email".to_owned(), Value::from(user.as_str()));
        values.insert("comment_by".to_owned(), Value::from(fullname.as_str()));
        values.insert("content".to_owned(), Value::from(content.as_str()));
        let mut st = DocState::from_values(ctx, "Comment", values).await?;
        st.flags.ignore_permissions = true;
        karat_doc::lifecycle::insert(ctx, &mut st).await?;
        if user_flag(ctx, &user, "follow_commented_documents").await? {
            let dt = st
                .doc
                .get("reference_doctype")
                .map(pyval::cstr)
                .unwrap_or_default();
            let dn = st
                .doc
                .get("reference_name")
                .map(pyval::cstr)
                .unwrap_or_default();
            karat_doc::collab::follow::follow_document(ctx, &dt, &dn, &user).await?;
        }
        let out = karat_doc::as_dict(&st.doc, &st.metas, karat_doc::AsDict { no_nulls: true })?;
        Ok(Some(Json::Object(out)))
    })
}

/// `frappe.get_doc("Comment", name)` (tidak ada: 404 `DoesNotExistError`), tanpa cek izin Comment.
async fn load_comment(ctx: &mut Ctx, name: &Json) -> FrappeResult<DocState> {
    let key = pyval::from_json(name);
    match karat_doc::load::get_doc_by(ctx, "Comment", &key, false).await? {
        Some(loaded) => Ok(DocState::from_loaded(loaded.doc, loaded.metas)),
        None => Err(karat_doc::load::not_found(
            ctx,
            "Comment",
            &pyval::cstr(&key),
        )),
    }
}

fn owner_of(st: &DocState) -> String {
    st.doc.get("owner").map(pyval::cstr).unwrap_or_default()
}

/// `update_comment(name: str | int, content: str)` (55-70): hanya `Administrator` atau pemilik (selain itu 403
/// `PermissionError`); isi lewat `extract_images_from_html` bila ada dokumen rujukan (dengan cek read), lalu
/// `save(ignore_permissions=True)`; respons `{}`.
fn update_comment<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let content = arg_str(&args, "content");
        let mut st = load_comment(ctx, &name).await?;
        let owner = owner_of(&st);
        if ctx.user != "Administrator" && ctx.user != owner {
            return Err(ctx.throw(
                ExcType::PermissionError,
                "Comment can only be edited by the owner",
            ));
        }
        let ref_dt = st.doc.get("reference_doctype").cloned();
        let ref_dn = st.doc.get("reference_name").cloned();
        let new_content = match (ref_dt, ref_dn) {
            (Some(dt), Some(dn)) if pyval::truthy(&dt) && pyval::truthy(&dn) => {
                content_with_images(ctx, &pyval::cstr(&dt), &dn.to_json(), &content).await?
            }
            _ => content,
        };
        st.doc.set("content", Value::from(new_content.as_str()));
        st.flags.ignore_permissions = true;
        karat_doc::lifecycle::save(ctx, &mut st).await?;
        Ok(None)
    })
}

/// `int(publish)` untuk nilai hasil validasi `bool` (pydantic `int | bool | float`).
fn py_int_of_bool_arg(v: &Json) -> FrappeResult<i64> {
    match v {
        Json::Bool(b) => Ok(i64::from(*b)),
        Json::Number(n) => match (n.as_i64(), n.as_f64()) {
            (Some(i), _) => Ok(i),
            // `int(float)` memotong ke arah nol.
            (None, Some(f)) if f.is_finite() && f.abs() < 9.2e18 => Ok(f.trunc() as i64),
            _ => Err(FrappeError::new(
                ExcType::OverflowError,
                "cannot convert float infinity to integer",
            )),
        },
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "int() argument must be a string, a bytes-like object or a real number, not '{other}'"
            ),
        )),
    }
}

/// `update_comment_publicity(name: str, publish: bool)` (73-80): bukan pemilik dan tanpa role System Manager -> 417
/// `ValidationError`; `published = int(publish)`, `save(ignore_permissions=True)`; respons `{}`.
fn update_comment_publicity<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let publish = args.get("publish").cloned().unwrap_or(Json::Null);
        let mut st = load_comment(ctx, &name).await?;
        let owner = owner_of(&st);
        if ctx.user != owner {
            let user = ctx.user.clone();
            let roles = karat_perm::get_roles(ctx, &user).await?;
            if !roles.iter().any(|r| r == "System Manager") {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    "Comment publicity can only be updated by the original author or a System Manager.",
                ));
            }
        }
        let published = py_int_of_bool_arg(&publish)?;
        st.doc.set("published", Value::Int(published));
        st.flags.ignore_permissions = true;
        karat_doc::lifecycle::save(ctx, &mut st).await?;
        Ok(None)
    })
}

/// Kolom standar tanpa fallback `IFNULL` (`_sort_field_fallback`).
const NO_FALLBACK_FIELDS: &[&str] = &[
    "name",
    "modified",
    "creation",
    "modified_by",
    "owner",
    "idx",
    "docstatus",
];

/// `_sort_field_fallback(doctype, fieldname)` (149-163): None = tanpa `IFNULL`.
fn sort_field_fallback(meta: &karat_core::DocMeta, fieldname: &str) -> Option<&'static str> {
    if NO_FALLBACK_FIELDS.contains(&fieldname) {
        return None;
    }
    let Some(df) = meta.get_field(fieldname) else {
        return Some("");
    };
    let fieldtype = df.fieldtype();
    if matches!(
        fieldtype,
        "Check" | "Float" | "Int" | "Currency" | "Percent"
    ) {
        return None;
    }
    if df.get("not_nullable").is_some_and(pyval::truthy) {
        return None;
    }
    match fieldtype {
        "Date" | "Datetime" => Some("0001-01-01"),
        "Time" => Some("00:00:00"),
        _ => Some(""),
    }
}

/// Arah `get_next`: `prev == is_ascending` (int Python dibandingkan dengan bool: hanya 0/1 yang bisa sama) memilih
/// `<` dengan urutan turun; selain itu `>` dengan urutan naik.
fn get_next_direction(prev: i64, sort_order: &str) -> (&'static str, &'static str) {
    let is_ascending = sort_order.to_lowercase() == "asc";
    if prev == i64::from(is_ascending) {
        ("<", "DESC")
    } else {
        (">", "ASC")
    }
}

/// `filters`: falsy -> `[]`; teks -> `json.loads`.
fn get_next_filters(v: Option<&Json>) -> FrappeResult<Json> {
    match v {
        None | Some(Json::Null) => Ok(json!([])),
        Some(f) if !karat_core::pystr::truthy(f) => Ok(json!([])),
        Some(Json::String(s)) => karat_meta::user_settings::json_loads_stdlib(s),
        Some(other) => Ok(other.clone()),
    }
}

/// Kolom standar tabel DocType (`model/base_document.py`/`DEFAULT_FIELDS`, `_comments`/`_assign`/`_liked_by`/
/// `_user_tags`, kolom child): bukan field meta, tidak pernah ber-mask/permlevel.
const STANDARD_COLUMNS: [&str; 14] = [
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
    "idx",
    "_user_tags",
    "_comments",
    "_assign",
    "_liked_by",
    "parent",
    "parentfield",
    "parenttype",
];

/// G3C-1 (K-M5-49, DEV-45 diperluas; review G3 C8): `sort_field` yang tidak boleh dibaca utuh oleh session user,
/// yaitu field ber-mask tanpa izin unmask (`meta.get_masked_fields`) atau field yang tidak ada di
/// `Engine._get_filterable_fields` (permlevel tak terbaca), diganti diam-diam dengan `creation` (arah `sort_order`
/// tetap), selaras dengan ORDER BY ber-mask list view (K-M5-33). Upstream (`desk/form/utils.py:get_next` 95-146)
/// memakai `table[sort_field]` tanpa cek izin field, sehingga urutan nilai asli bocor lewat navigasi prev/next. Kolom
/// standar tetap jalur upstream (tidak pernah ber-mask/permlevel).
///
/// G4B-3 (K-M5-69, review G4): `table[sort_field]` dikirim ke MariaDB sebagai identifier, dan MariaDB mencocokkan
/// identifier kolom tanpa peka huruf menurut lipatan Unicode-nya sendiri (11.8: `utf8mb3_general1400_as_ci`;
/// `MASKED_NOTE`, `maſked_note` U+017F, dan `hıdden_amount` U+0131 jatuh ke `masked_note`/`hidden_amount`, sedangkan
/// `másked_note`, Kelvin U+212A, dan spasi di akhir tidak). Jadi `sort_field` dikanonikalisasi ke field meta lewat
/// pencocokan identifier MariaDB itu sendiri ([`hidden_identifier_match`]) sebelum aturan di atas, bukan lewat
/// perbandingan persis atau lipatan ASCII.
async fn readable_sort_field(
    ctx: &mut Ctx,
    meta: &karat_core::DocMeta,
    doctype: &str,
    sort_field: String,
) -> FrappeResult<String> {
    if STANDARD_COLUMNS.contains(&sort_field.as_str()) {
        return Ok(sort_field);
    }
    let exact = meta.get_field(&sort_field).is_some();
    let user = ctx.user.clone();
    let plan = karat_perm::query::doc_plan(
        ctx,
        &user,
        karat_db::query::DocPlanRequest {
            doctype,
            parenttype: None,
            ptype: None,
        },
    )
    .await?;
    let is_hidden = |f: &str| plan.is_masked(f) || (plan.has_permissions && !plan.is_filterable(f));
    let hidden = if exact {
        is_hidden(&sort_field)
    } else {
        // Nama yang tidak sama persis: field meta tersembunyi yang identifier-nya sama menurut MariaDB.
        let mut names: Vec<&str> = Vec::new();
        for f in meta.fields.iter().filter_map(|f| f.fieldname()) {
            if is_hidden(f) && !names.contains(&f) {
                names.push(f);
            }
        }
        hidden_identifier_match(ctx, &sort_field, &names).await?
    };
    Ok(if hidden {
        "creation".to_owned()
    } else {
        sort_field
    })
}

/// Apakah identifier `ident` menunjuk salah satu nama di `names` menurut pencocokan identifier kolom MariaDB (G4B-3):
/// MariaDB sendiri yang menyelesaikan `ident` terhadap tabel turunan yang kolomnya bernama `names`
/// (`SELECT <ident> FROM (SELECT 1 AS <n1>, ...) t LIMIT 0`), tanpa membaca tabel. Kolom tak dikenal (1054; 1146 tidak
/// mungkin karena tanpa tabel) berarti tidak cocok; galat lain diteruskan (identifier yang sama juga gagal di query
/// upstream).
async fn hidden_identifier_match(ctx: &mut Ctx, ident: &str, names: &[&str]) -> FrappeResult<bool> {
    if names.is_empty() {
        return Ok(false);
    }
    let cols: Vec<String> = names
        .iter()
        .map(|n| format!("1 AS {}", karat_db::quote_ident(n)))
        .collect();
    let sql = format!(
        "SELECT {} FROM (SELECT {}) AS `t` LIMIT 0",
        karat_db::quote_ident(ident),
        cols.join(", ")
    );
    match karat_db::sql(&mut ctx.db, &sql, &[]).await {
        Ok(_) => Ok(true),
        Err(e) if e.is_missing_table_or_column() => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// `get_next(doctype, value, prev, filters=None, sort_order="desc", sort_field="creation")` (83-146): nilai sort
/// dokumen `value` dibaca tanpa cek izin; query `frappe.qb.get_query(doctype, filters, fields=["name"],
/// ignore_permissions=False)` ditambah kondisi komposit (sort, lalu `name`), `ORDER BY` sort dan `name`, `LIMIT 1`.
/// Query izin dibungkus sebagai subquery `name IN (...)` atas tabel yang sama (baris dan urutan sama dengan
/// `.where()`/`.orderby()` pypika di atas query tanpa `ORDER BY`).
fn get_next<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = arg_str(&args, "doctype");
        let value = arg_str(&args, "value");
        let prev = karat_doc::share::py_int(args.get("prev").unwrap_or(&Json::Null))?;
        let filters = get_next_filters(args.get("filters"))?;
        let sort_order = args.str("sort_order").unwrap_or("desc").to_owned();
        let sort_field = args.str("sort_field").unwrap_or("creation").to_owned();

        let meta = karat_meta::get_meta(ctx, &doctype)
            .await
            .map_err(FrappeError::from)?;
        let sort_field = readable_sort_field(ctx, &meta, &doctype, sort_field).await?;
        let table = karat_db::quote_ident(&karat_db::table_name(&doctype));
        let col = format!("{table}.{}", karat_db::quote_ident(&sort_field));
        let cur_sql = format!("SELECT {col} AS v FROM {table} WHERE `name` = ? LIMIT 1");
        let rows = karat_db::sql(&mut ctx.db, &cur_sql, &[Value::from(value.as_str())]).await?;
        let mut current = rows
            .into_iter()
            .next()
            .and_then(|mut r| r.shift_remove("v"))
            .unwrap_or(Value::Null);
        let fallback = sort_field_fallback(&meta, &sort_field);
        let sort_expr = match fallback {
            Some(_) => format!("IFNULL({col},?)"),
            None => col.clone(),
        };
        if let Some(fb) = fallback
            && current.is_null()
        {
            current = Value::from(fb);
        }
        let (cmp, order) = get_next_direction(prev, &sort_order);

        let fields = json!(["name"]);
        let mut q = GetQuery::new(&doctype, &fields);
        q.filters = Some(&filters);
        q.order_by = Some(&Json::Null);
        q.access = Access::Perm;
        q.mode = QueryMode::Qb;
        let sub = {
            let mut env = PermEnv::new(ctx, None);
            karat_db::query::get_query(&q, &mut env).await?
        };
        sub.check_columns()?;
        let (sub_sql, sub_params) = sub.sql()?;
        // D-6: hanya SQL buatan mesin query dan identifier ber-quote; nilai klien terikat sebagai parameter.
        let sql = format!(
            "SELECT {table}.`name` FROM {table} WHERE {table}.`name` IN (SELECT `name` FROM ({sub_sql}) `p`) \
             AND ({sort_expr}{cmp}? OR ({sort_expr}=? AND {table}.`name`{cmp}?)) \
             ORDER BY {sort_expr} {order},{table}.`name` {order} LIMIT 1"
        );
        let mut params = sub_params;
        let fb = fallback.map(Value::from);
        let push_sort = |p: &mut Vec<Value>| {
            if let Some(fb) = &fb {
                p.push(fb.clone());
            }
        };
        push_sort(&mut params);
        params.push(current.clone());
        push_sort(&mut params);
        params.push(current);
        params.push(Value::from(value.as_str()));
        push_sort(&mut params);
        let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
        if let Some(name) = rows
            .into_iter()
            .next()
            .and_then(|mut r| r.shift_remove("name"))
        {
            return Ok(Some(name.to_json()));
        }
        ctx.msgprint(MsgPrint::new("No further records"))?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(ADD_COMMENT, add_comment)
            .methods(&["POST", "PUT"])
            .params(&[
                Param::required("reference_doctype", ParamType::Str),
                Param::required("reference_name", ParamType::Str),
                Param::required("content", ParamType::Str),
                Param::required("comment_email", ParamType::Str),
                Param::required("comment_by", ParamType::Str),
            ]),
    );
    reg.method(MethodSpec::new(UPDATE_COMMENT, update_comment).params(&[
        Param::required("name", ParamType::StrOrInt),
        Param::required("content", ParamType::Str),
    ]));
    reg.method(
        MethodSpec::new(UPDATE_COMMENT_PUBLICITY, update_comment_publicity).params(&[
            Param::required("name", ParamType::Str),
            Param::required("publish", ParamType::Bool),
        ]),
    );
    reg.method(MethodSpec::new(GET_NEXT, get_next).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("value", ParamType::Str),
        Param::required("prev", ParamType::StrOrInt),
        Param::optional("filters", ParamType::Any),
        Param::with_default("sort_order", ParamType::Str),
        Param::with_default("sort_field", ParamType::Str),
    ]));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn arah_get_next_seperti_python() {
        // prev == is_ascending: 1 == True, 0 == False; nilai lain tidak pernah sama.
        assert_eq!(get_next_direction(1, "asc"), ("<", "DESC"));
        assert_eq!(get_next_direction(0, "desc"), ("<", "DESC"));
        assert_eq!(get_next_direction(0, "ASC"), (">", "ASC"));
        assert_eq!(get_next_direction(1, "desc"), (">", "ASC"));
        assert_eq!(get_next_direction(2, "asc"), (">", "ASC"));
        assert_eq!(get_next_direction(-1, "desc"), (">", "ASC"));
    }

    #[test]
    fn int_publish() {
        assert_eq!(py_int_of_bool_arg(&json!(true)).unwrap(), 1);
        assert_eq!(py_int_of_bool_arg(&json!(0)).unwrap(), 0);
        assert_eq!(py_int_of_bool_arg(&json!(2.9)).unwrap(), 2);
        assert_eq!(py_int_of_bool_arg(&json!(-0.5)).unwrap(), 0);
        assert!(py_int_of_bool_arg(&json!("x")).is_err());
    }

    #[test]
    fn filter_get_next() {
        assert_eq!(get_next_filters(None).unwrap(), json!([]));
        assert_eq!(get_next_filters(Some(&json!(""))).unwrap(), json!([]));
        assert_eq!(get_next_filters(Some(&json!({}))).unwrap(), json!([]));
        assert_eq!(
            get_next_filters(Some(&json!("{\"a\": 1}"))).unwrap(),
            json!({"a": 1})
        );
        assert!(get_next_filters(Some(&json!("{"))).is_err());
    }
}
