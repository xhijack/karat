//! M6 S32: the nested set of a custom DocType with `is_tree` (`frappe/utils/nestedset.py`), Event with its
//! Communications, Note, and Reminder.
//!
//! The tree DocType is created with DDL (which commits), so the tree tests use their own names and remove them at the
//! start and the end. The other tests use a transaction that is rolled back.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s32 cargo test -p karat-doc --test m6s32_db
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::{DocState, lifecycle, nestedset, note, reminder};
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

const TREE: &str = "KT S32 Pohon";

/// The Event tests take turns: their `tabSeries` row is always rolled back, and two transactions that create the same
/// series row at the same time lock each other (`model/naming.py: getseries`, the same lock order).
static EVENT_SERIES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const PARENT: &str = "parent_kt_s32_pohon";

/// The tree tests use the same DocType.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("POST", "/api/method/x", &[]);
    let mut ctx = Ctx::new(site, head, Arc::new(SystemClock), ss);
    ctx.set_user("Administrator", Some("System User".into()));
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var");
    ctx.ext.insert(Arc::new(karat_http::ServerPaths {
        apps: karat_core::AppFiles::new(root.join("apps")),
        assets: root.join("assets").into(),
        sites: PathBuf::new(),
    }));
    let mut reg = karat_http::Registry::default();
    karat_doc::delete::register_jobs(&mut reg);
    karat_jobs::testing::install(&mut ctx, &reg);
    Some(ctx)
}

macro_rules! db_ctx {
    () => {
        match ctx().await {
            Some(c) => c,
            None => {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            }
        }
    };
}

fn obj(v: Json) -> Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("not an object"),
    }
}

async fn insert(ctx: &mut Ctx, doc: Json) -> Result<DocState, FrappeError> {
    let mut st = DocState::from_dict(ctx, obj(doc)).await?;
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

async fn load(ctx: &mut Ctx, doctype: &str, name: &str) -> DocState {
    let found = karat_doc::get_doc(ctx, doctype, name, false).await.unwrap();
    let found = found.expect("the document exists");
    DocState::from_loaded(found.doc, found.metas)
}

/// Load, change, save.
async fn update(ctx: &mut Ctx, doctype: &str, name: &str, values: Json) -> Result<(), FrappeError> {
    let mut st = load(ctx, doctype, name).await;
    for (k, v) in obj(values) {
        st.doc.set(k, karat_doc::pyval::from_json(&v));
    }
    lifecycle::save(ctx, &mut st).await
}

async fn remove(ctx: &mut Ctx, doctype: &str, name: &str) -> Result<(), FrappeError> {
    delete_doc(ctx, doctype, &Value::from(name), &DeleteOpts::default())
        .await
        .map(|_| ())
}

async fn rows(ctx: &mut Ctx, sql: &str, params: &[&str]) -> Vec<Json> {
    let params: Vec<Value> = params.iter().map(|p| Value::from(*p)).collect();
    let rows = karat_db::sql(&mut ctx.db, sql, &params).await.unwrap();
    rows.iter()
        .map(|r| r.values().map(Value::to_json).collect())
        .collect()
}

async fn exec(ctx: &mut Ctx, sql: &str) {
    karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
}

fn text(st: &DocState, field: &str) -> String {
    st.doc
        .get(field)
        .map(karat_doc::pyval::cstr)
        .unwrap_or_default()
}

// ---- Tree ----

async fn drop_tree(ctx: &mut Ctx) {
    if !rows(ctx, "SELECT name FROM tabDocType WHERE name=?", &[TREE])
        .await
        .is_empty()
    {
        remove(ctx, "DocType", TREE).await.unwrap();
    }
    exec(ctx, &format!("DROP TABLE IF EXISTS `tab{TREE}`")).await;
    ctx.db.commit_and_chain().await.unwrap();
}

/// A new tree DocType holding `akar` > (`a` > `a1`), `b`, then a second root `lain`.
async fn make_tree(ctx: &mut Ctx) {
    drop_tree(ctx).await;
    let doctype = json!({
        "doctype": "DocType", "name": TREE, "module": "Karat Fixtures V4", "custom": 1,
        "naming_rule": "By fieldname", "autoname": "field:tname", "is_tree": 1,
        "fields": [{"fieldname": "tname", "label": "Tname", "fieldtype": "Data", "reqd": 1}],
        "permissions": [
            {"role": "System Manager", "read": 1, "write": 1, "create": 1, "delete": 1},
            {"role": "KT User", "read": 1, "write": 1, "create": 1},
        ],
    });
    insert(ctx, doctype).await.unwrap();
    for (name, parent, group) in [
        ("akar", "", 1),
        ("a", "akar", 1),
        ("b", "akar", 0),
        ("a1", "a", 0),
        ("lain", "", 1),
    ] {
        node(ctx, name, parent, group).await.unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
}

async fn node(
    ctx: &mut Ctx,
    name: &str,
    parent: &str,
    group: i64,
) -> Result<DocState, FrappeError> {
    let doc = json!({"doctype": TREE, "tname": name, "is_group": group, PARENT: parent});
    insert(ctx, doc).await
}

async fn numbers(ctx: &mut Ctx) -> Json {
    let sql = format!("SELECT name, lft, rgt FROM `tab{TREE}` ORDER BY lft, name");
    Json::Array(rows(ctx, &sql, &[]).await)
}

/// Nested set conditions: the numbers 1..2n without duplicates, each node exactly inside its parent, and `old_parent` =
/// its parent.
async fn check_tree(ctx: &mut Ctx) -> usize {
    let sql = format!("SELECT name, lft, rgt, {PARENT}, old_parent FROM `tab{TREE}`");
    let rows = rows(ctx, &sql, &[]).await;
    let int = |v: &Json| v.as_i64().unwrap();
    let range: HashMap<&str, (i64, i64)> = rows
        .iter()
        .map(|r| (r[0].as_str().unwrap(), (int(&r[1]), int(&r[2]))))
        .collect();
    let mut all: Vec<i64> = range.values().flat_map(|(l, r)| [*l, *r]).collect();
    all.sort_unstable();
    let want: Vec<i64> = (1..=all.len() as i64).collect();
    assert_eq!(all, want, "{rows:?}");
    for r in &rows {
        let (l, rgt) = range[r[0].as_str().unwrap()];
        assert!(l < rgt, "{rows:?}");
        let parent = r[3].as_str().unwrap_or_default();
        assert_eq!(parent, r[4].as_str().unwrap_or_default(), "{rows:?}");
        // The nearest parent = the narrowest enclosing node.
        let above = range.iter().filter(|(_, (a, b))| *a < l && *b > rgt);
        let near = above
            .min_by_key(|(_, (a, b))| b - a)
            .map_or("", |(n, _)| *n);
        assert_eq!(near, parent, "{} in {rows:?}", r[0]);
    }
    rows.len()
}

#[tokio::test]
async fn tree_inserted_moved_and_deleted() {
    let _guard = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    make_tree(&mut ctx).await;
    assert_eq!(
        numbers(&mut ctx).await,
        json!([
            ["akar", 1, 8],
            ["a", 2, 5],
            ["a1", 3, 4],
            ["b", 6, 7],
            ["lain", 9, 10]
        ])
    );
    // The document in memory holds the numbers after the save, and numbers sent by the client are not used.
    let doc =
        json!({"doctype": TREE, "tname": "c", PARENT: "a", "lft": 1, "rgt": 99, "old_parent": "b"});
    let st = insert(&mut ctx, doc).await.unwrap();
    assert_eq!(
        [text(&st, "lft"), text(&st, "rgt"), text(&st, "old_parent")],
        ["5", "6", "a"]
    );
    assert_eq!(check_tree(&mut ctx).await, 6);
    update(&mut ctx, TREE, "c", json!({"lft": 77, "rgt": 78}))
        .await
        .unwrap();
    assert_eq!(check_tree(&mut ctx).await, 6);
    // A subtree moves to another root, becomes a root, then moves back.
    for parent in ["lain", "", "akar"] {
        update(&mut ctx, TREE, "a", json!({PARENT: parent}))
            .await
            .unwrap();
        check_tree(&mut ctx).await;
    }
    remove(&mut ctx, TREE, "a1").await.unwrap();
    assert_eq!(check_tree(&mut ctx).await, 5);
    ctx.db.rollback_and_chain().await.unwrap();
    drop_tree(&mut ctx).await;
}

#[tokio::test]
async fn tree_rejects_cycles_and_non_empty_groups() {
    let _guard = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    make_tree(&mut ctx).await;
    let before = numbers(&mut ctx).await;
    let mut refused = Vec::new();
    refused.push(update(&mut ctx, TREE, "akar", json!({PARENT: "a1"})).await);
    ctx.db.rollback_and_chain().await.unwrap();
    refused.push(update(&mut ctx, TREE, "a", json!({PARENT: "a"})).await);
    ctx.db.rollback_and_chain().await.unwrap();
    refused.push(remove(&mut ctx, TREE, "a").await);
    ctx.db.rollback_and_chain().await.unwrap();
    // An error after the subtree has been moved: the whole transaction is rolled back.
    refused.push(update(&mut ctx, TREE, "a", json!({PARENT: "lain", "is_group": 0})).await);
    ctx.db.rollback_and_chain().await.unwrap();
    let refused: Vec<(ExcType, String)> = refused
        .into_iter()
        .map(|r| r.map_err(|e| (e.exc, e.message)).unwrap_err())
        .collect();
    let recursion = "Item cannot be added to its own descendants";
    assert_eq!(
        refused,
        [
            (ExcType::NestedSetRecursionError, recursion.to_owned()),
            (ExcType::NestedSetRecursionError, recursion.to_owned()),
            (
                ExcType::NestedSetChildExistsError,
                "Cannot delete a as it has child nodes".to_owned()
            ),
            (
                ExcType::ValidationError,
                format!("{TREE} a cannot be a leaf node as it has children")
            ),
        ]
    );
    assert_eq!(numbers(&mut ctx).await, before);
    drop_tree(&mut ctx).await;
}

#[tokio::test]
async fn tree_is_rebuilt() {
    let _guard = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    make_tree(&mut ctx).await;
    let before = numbers(&mut ctx).await;
    exec(&mut ctx, &format!("UPDATE `tab{TREE}` SET lft=0, rgt=0")).await;
    nestedset::rebuild_tree(&mut ctx, TREE).await.unwrap();
    assert_eq!(numbers(&mut ctx).await, before);
    let err = nestedset::rebuild_tree(&mut ctx, "ToDo").await.unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError);
    ctx.db.rollback_and_chain().await.unwrap();
    drop_tree(&mut ctx).await;
}

/// User Permission on node `a`: a new child is allowed under `a` and its descendants, not anywhere else.
#[tokio::test]
async fn tree_with_user_permission() {
    let _guard = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    make_tree(&mut ctx).await;
    exec(&mut ctx, &format!("UPDATE `tab{TREE}` SET is_group=1")).await;
    let user = "user_limited@example.com";
    let perm = |hide: i64| {
        json!({"doctype": "User Permission", "user": user, "allow": TREE, "for_value": "a",
        "apply_to_all_doctypes": 1, "hide_descendants": hide})
    };
    let st = insert(&mut ctx, perm(0)).await.unwrap();
    ctx.set_user(user, Some("System User".into()));
    let mut got = Vec::new();
    for (name, parent) in [("a2", "a"), ("a11", "a1"), ("b1", "b"), ("akar3", "")] {
        let res = node(&mut ctx, name, parent, 0).await;
        got.push(res.map(|_| ()).map_err(|e| e.exc));
    }
    let denied = Err(ExcType::PermissionError);
    assert_eq!(got, [Ok(()), Ok(()), denied, denied]);
    // `hide_descendants`: only the node itself, so there is no place for a new child.
    ctx.set_user("Administrator", Some("System User".into()));
    remove(&mut ctx, "User Permission", &text(&st, "name"))
        .await
        .unwrap();
    insert(&mut ctx, perm(1)).await.unwrap();
    ctx.set_user(user, Some("System User".into()));
    let res = node(&mut ctx, "a3", "a", 0)
        .await
        .map(|_| ())
        .map_err(|e| e.exc);
    assert_eq!(res, denied);
    ctx.db.rollback_and_chain().await.unwrap();
    ctx.set_user("Administrator", Some("System User".into()));
    karat_doc::cache_keys::hdel(&mut ctx, "user_permissions", user)
        .await
        .unwrap();
    drop_tree(&mut ctx).await;
}

/// Concurrent saves from different connections: in order, or failed as a whole. The tree is never corrupted.
#[tokio::test]
async fn tree_intact_on_concurrent_save() {
    let _guard = SERIAL.lock().await;
    let mut main = db_ctx!();
    make_tree(&mut main).await;
    let mut done = 0;
    for round in 0..6 {
        let one = async {
            let mut ctx = ctx().await.unwrap();
            let name = format!("s{round}");
            let res = node(&mut ctx, &name, "a", 0).await.map(|_| ());
            finish(&mut ctx, res).await
        };
        let two = async {
            let mut ctx = ctx().await.unwrap();
            let to = if round % 2 == 0 { "lain" } else { "akar" };
            let res = update(&mut ctx, TREE, "a", json!({PARENT: to})).await;
            finish(&mut ctx, res).await
        };
        let three = async {
            let mut ctx = ctx().await.unwrap();
            let name = format!("t{round}");
            let res = node(&mut ctx, &name, "", 0).await.map(|_| ());
            finish(&mut ctx, res).await
        };
        let (a, b, c) = tokio::join!(one, two, three);
        done += [a, b, c].iter().filter(|ok| **ok).count();
        main.db.rollback_and_chain().await.unwrap();
        check_tree(&mut main).await;
    }
    assert!(done >= 6, "only {done} saves succeeded");
    drop_tree(&mut main).await;
}

/// Commit on success; otherwise only a transaction error may occur, and everything is rolled back.
async fn finish(ctx: &mut Ctx, res: Result<(), FrappeError>) -> bool {
    match res {
        Ok(()) => {
            ctx.db.commit_and_chain().await.unwrap();
            true
        }
        Err(e) => {
            let known = [ExcType::QueryDeadlockError, ExcType::TimestampMismatchError];
            assert!(known.contains(&e.exc), "{e:?}");
            ctx.db.rollback_and_chain().await.unwrap();
            false
        }
    }
}

// ---- Event ----

fn event(values: Json) -> Json {
    let mut doc = obj(json!({
        "doctype": "Event", "subject": "Rapat", "event_type": "Private", "starts_on": "2027-01-04 09:00:00",
    }));
    doc.extend(obj(values));
    Json::Object(doc)
}

#[tokio::test]
async fn event_is_validated() {
    let _turn = EVENT_SERIES.lock().await;
    let mut ctx = db_ctx!();
    let st = insert(
        &mut ctx,
        event(json!({
            "ends_on": "2027-01-04 09:00:00", "google_meet_link": "javascript:x", "add_video_conferencing": 1,
        })),
    )
    .await
    .unwrap();
    assert_eq!(
        [text(&st, "ends_on"), text(&st, "google_meet_link")],
        ["", ""]
    );
    assert_eq!(text(&st, "add_video_conferencing"), "0");
    let st = insert(&mut ctx, event(json!({"starts_on": null})))
        .await
        .unwrap();
    assert!(!text(&st, "starts_on").is_empty());
    for (values, exc, message) in [
        (
            json!({"ends_on": "2027-01-03 09:00:00"}),
            ExcType::InvalidDates,
            "<strong>Ends on</strong> must be after <strong>Starts on</strong>",
        ),
        (
            json!({"ends_on": "2027-01-05 09:00:00", "repeat_this_event": 1, "repeat_on": "Daily"}),
            ExcType::ValidationError,
            "Daily Events should finish on the Same Day.",
        ),
        (
            json!({"sync_with_google_calendar": 1}),
            ExcType::ValidationError,
            "Select Google Calendar to which event should be synced.",
        ),
    ] {
        let err = insert(&mut ctx, event(values))
            .await
            .map(|_| ())
            .unwrap_err();
        assert_eq!((err.exc, err.message.as_str()), (exc, message));
    }
}

/// A Contact participant: the email is filled in, one Communication in the Contact's timeline that follows the event,
/// and it is deleted with the event.
#[tokio::test]
async fn event_with_participants_creates_communication() {
    let _turn = EVENT_SERIES.lock().await;
    let mut ctx = db_ctx!();
    let contact = json!({
        "doctype": "Contact", "first_name": "S32 Peserta",
        "email_ids": [{"email_id": "s32@example.com", "is_primary": 1}],
    });
    let contact = text(&insert(&mut ctx, contact).await.unwrap(), "name");
    let row = json!({"reference_doctype": "Contact", "reference_docname": contact});
    let st = insert(
        &mut ctx,
        event(json!({"event_category": "Call", "event_participants": [row, {"reference_doctype": "User", "reference_docname": "Administrator"}]})),
    )
    .await
    .unwrap();
    let name = text(&st, "name");
    let email = st.doc.children["event_participants"][0]
        .get("email")
        .cloned();
    assert_eq!(email, Some(Value::from("s32@example.com")));
    let sql = "SELECT c.subject, c.content, c.communication_medium, c.status, c.sent_or_received, c.sender_full_name, \
               l.link_doctype, l.link_name, l.link_title FROM tabCommunication c JOIN `tabCommunication Link` l \
               ON l.parent=c.name WHERE c.reference_doctype='Event' AND c.reference_name=?";
    let full_name = "Administrator";
    let want = |subject: &str, content: &str| {
        json!([[
            subject, content, "Phone", "Linked", "Sent", full_name, "Contact", contact, contact
        ]])
    };
    assert_eq!(
        Json::Array(rows(&mut ctx, sql, &[&name]).await),
        want("Rapat", "Rapat")
    );
    update(
        &mut ctx,
        "Event",
        &name,
        json!({"subject": "Rapat 2", "description": "Isi"}),
    )
    .await
    .unwrap();
    assert_eq!(
        Json::Array(rows(&mut ctx, sql, &[&name]).await),
        want("Rapat 2", "Isi")
    );
    let comments = rows(
        &mut ctx,
        "SELECT _comments FROM tabEvent WHERE name=?",
        &[&name],
    )
    .await;
    assert!(
        comments[0][0]
            .as_str()
            .is_some_and(|c| c.matches("name").count() == 1),
        "{comments:?}"
    );
    remove(&mut ctx, "Event", &name).await.unwrap();
    let left = rows(
        &mut ctx,
        "SELECT name FROM tabCommunication WHERE reference_name=?",
        &[&name],
    )
    .await;
    assert!(left.is_empty(), "{left:?}");
}

/// Communication references: a child table and a circular chain are rejected, a reply changes the status of what it
/// refers to, and the Contact that owns the address is linked once in order of appearance (DEV-117).
#[tokio::test]
async fn communication_references_and_links() {
    let mut ctx = db_ctx!();
    let comm = |values: Json| {
        let mut doc = obj(json!({"doctype": "Communication", "subject": "S38", "content": "isi"}));
        doc.extend(obj(values));
        Json::Object(doc)
    };
    let refer =
        |doctype: &str, name: &str| json!({"reference_doctype": doctype, "reference_name": name});
    let mut names = Vec::new();
    for _ in 0..3 {
        let st = insert(&mut ctx, comm(json!({}))).await.unwrap();
        assert_eq!(
            [text(&st, "status"), text(&st, "sent_or_received")],
            ["Open", "Sent"]
        );
        names.push(text(&st, "name"));
    }
    let [a, b, c] = [&names[0], &names[1], &names[2]];
    let child = rows(&mut ctx, "SELECT name FROM tabDocField LIMIT 1", &[]).await;
    let child = child[0][0].as_str().unwrap().to_owned();
    let err = insert(&mut ctx, comm(refer("DocField", &child))).await;
    let err = err.map(|_| ()).unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError, "{err}");

    update(&mut ctx, "Communication", b, refer("Communication", c))
        .await
        .unwrap();
    let err = update(&mut ctx, "Communication", c, refer("Communication", b)).await;
    assert_eq!(err.unwrap_err().exc, ExcType::CircularLinkingError);
    let sql = format!(
        "UPDATE tabCommunication SET reference_doctype='Communication', reference_name='{b}' WHERE name='{c}'"
    );
    exec(&mut ctx, &sql).await;
    let err = update(&mut ctx, "Communication", a, refer("Communication", b)).await;
    assert_eq!(err.unwrap_err().exc, ExcType::CircularLinkingError);

    let status = "SELECT status FROM tabCommunication WHERE name=?";
    for (direction, want) in [("Sent", "Replied"), ("Received", "Open")] {
        let mut reply = refer("Communication", a);
        reply["sent_or_received"] = direction.into();
        reply["communication_medium"] = "Phone".into();
        insert(&mut ctx, comm(reply)).await.unwrap();
        assert_eq!(rows(&mut ctx, status, &[a]).await, [json!([want])]);
    }

    let mut contacts = Vec::new();
    for who in ["satu", "dua"] {
        let email = json!([{"email_id": format!("{who}.s38@example.com"), "is_primary": 1}]);
        let doc = json!({"doctype": "Contact", "first_name": who, "email_ids": email});
        contacts.push(text(&insert(&mut ctx, doc).await.unwrap(), "name"));
    }
    let st = insert(
        &mut ctx,
        comm(json!({
            "communication_medium": "Email",
            "sender": "Administrator",
            "recipients": "Dua <dua.s38@example.com>, satu.s38@example.com, asing.s38@example.com",
            "cc": "satu.s38@example.com",
        })),
    )
    .await
    .unwrap();
    let links =
        "SELECT link_doctype, link_name FROM `tabCommunication Link` WHERE parent=? ORDER BY idx";
    let want = [
        json!(["Contact", contacts[1]]),
        json!(["Contact", contacts[0]]),
    ];
    assert_eq!(rows(&mut ctx, links, &[&text(&st, "name")]).await, want);

    // The address limit (DEV-117) also applies to a Communication that is saved directly.
    let many: Vec<String> = (0..10_001)
        .map(|i| format!("a{i}.s38@example.com"))
        .collect();
    let doc = comm(json!({"communication_medium": "Email", "recipients": many.join(", ")}));
    let err = insert(&mut ctx, doc).await.map(|_| ()).unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError, "{err}");
}

/// Only the branch without sync: an Event synced to an existing Google Calendar is rejected with a clear message.
#[tokio::test]
async fn event_google_calendar_rejected() {
    let _turn = EVENT_SERIES.lock().await;
    let mut ctx = db_ctx!();
    exec(
        &mut ctx,
        "INSERT INTO `tabGoogle Calendar` (name, creation, modified, calendar_name, push_to_google_calendar) \
         VALUES ('KT S32', NOW(6), NOW(6), 'KT S32', 1)",
    )
    .await;
    let plain = event(json!({"google_calendar": "KT S32"}));
    let name = text(&insert(&mut ctx, plain).await.unwrap(), "name");
    let err = remove(&mut ctx, "Event", &name).await.unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError);
    let synced = event(json!({"google_calendar": "KT S32", "sync_with_google_calendar": 1}));
    let err = insert(&mut ctx, synced).await.map(|_| ()).unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError);
}

// ---- Note and Reminder ----

#[tokio::test]
async fn note_validated_and_marked_seen() {
    let mut ctx = db_ctx!();
    let cache = ctx.site.cache.clone();
    let doc = json!({"doctype": "Note", "title": "S32", "public": 1, "notify_on_login": 1, "creation": "2026-01-01 08:00:00",
        "content": "<p onclick=\"x()\">isi</p><script>x</script>"});
    cache
        .set("unseen_notes::s32@example.com", &json!([1]), None)
        .await
        .unwrap();
    let mut st = insert(&mut ctx, doc).await.unwrap();
    assert!(!cache.exists("unseen_notes::s32@example.com").await.unwrap());
    assert_eq!(text(&st, "content"), "<p>isi</p>");
    let (created, expire) = (text(&st, "creation"), text(&st, "expire_notification_on"));
    assert!(
        expire > created && expire[10..19] == created[10..19],
        "{created} {expire}"
    );
    assert!(note::mark_seen_by(&mut st, "a@example.com").unwrap());
    assert!(!note::mark_seen_by(&mut st, "a@example.com").unwrap());
    let doc = json!({"doctype": "Note", "title": "S32 pribadi", "notify_on_login": 1});
    let st = insert(&mut ctx, doc).await.unwrap();
    assert_eq!(
        [text(&st, "notify_on_login"), text(&st, "content")],
        ["0", "<span></span>"]
    );
}

#[tokio::test]
async fn reminder_sent_once() {
    let mut ctx = db_ctx!();
    let doc = |at: String| json!({"doctype": "Reminder", "description": "S32 ingat", "remind_at": at, "user": "Guest"});
    let err = insert(&mut ctx, doc("2020-01-01 00:00:00".into()))
        .await
        .map(|_| ())
        .unwrap_err();
    assert_eq!(err.message, "Reminder cannot be created in past.");
    let soon = ctx.now().unwrap() + time::Duration::minutes(5);
    let soon = karat_doc::pyval::cstr(&Value::Datetime(soon));
    let due = insert(&mut ctx, doc(soon)).await.unwrap();
    assert_eq!(text(&due, "user"), "Administrator");
    let late = ctx.now().unwrap() + time::Duration::minutes(40);
    let late = karat_doc::pyval::cstr(&Value::Datetime(late));
    let later = insert(&mut ctx, doc(late)).await.unwrap();
    for _ in 0..2 {
        reminder::send_reminders(&mut ctx).await.unwrap();
        let sent = "SELECT for_user, type FROM `tabNotification Log` WHERE subject='S32 ingat'";
        assert_eq!(
            rows(&mut ctx, sent, &[]).await,
            [json!(["Administrator", "Alert"])]
        );
    }
    let sql = "SELECT notified FROM tabReminder WHERE name IN (?, ?) ORDER BY notified";
    let names = [text(&due, "name"), text(&later, "name")];
    let notified = rows(&mut ctx, sql, &[&names[0], &names[1]]).await;
    assert_eq!(notified, [json!([0]), json!([1])]);

    // A Notification Log that cannot be saved yet (there is an active Webhook): the job fails, so that the reminder is
    // retried.
    exec(
        &mut ctx,
        "UPDATE `tabReminder` SET `notified`=0 WHERE `description`='S32 ingat'",
    )
    .await;
    exec(
        &mut ctx,
        "INSERT INTO `tabWebhook` (name, creation, modified, webhook_doctype, webhook_docevent, enabled) \
         VALUES ('S32', NOW(6), NOW(6), 'Notification Log', 'after_insert', 1)",
    )
    .await;
    // The Webhook row is written through SQL, so the guard result from the send above is dropped here.
    karat_meta::cache::clear_doctype_cache(&mut ctx, "Notification Log")
        .await
        .unwrap();
    let err = reminder::send_reminders(&mut ctx).await.unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError);
}
