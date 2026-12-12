//! Port hook permission frappe gelombang 3 M4 (S-PERM-01, rencana M4 S14): Notification Settings dan Event.
//!
//! | DocType | `has_permission` | `permission_query_conditions` |
//! | --- | --- | --- |
//! | Notification Settings | `desk/doctype/notification_settings/notification_settings.py:has_permission` | `get_permission_query_conditions` |
//! | Event | `desk/doctype/event/event.py:has_permission` | `get_permission_query_conditions` |
//!
//! Kedua DocType terbaca user biasa (DocPerm `All`); `user_limited` membuka Notification Settings miliknya dari Desk.

use super::{col, text};
use crate::{ADMINISTRATOR, roles, share, sql};
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use karat_db::query::plan::PermCond;
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Alias, Condition, Expr, ExprTrait, Query};

const NS_HAS_PERMISSION: &str =
    "frappe.desk.doctype.notification_settings.notification_settings.has_permission";
const NS_QUERY: &str = "frappe.desk.doctype.notification_settings.notification_settings.get_permission_query_conditions";
const EVENT_HAS_PERMISSION: &str = "frappe.desk.doctype.event.event.has_permission";
const EVENT_QUERY: &str = "frappe.desk.doctype.event.event.get_permission_query_conditions";

/// Path manifest `has_permission` yang di-port submodul ini.
pub const PORTED_HAS_PERMISSION: [&str; 2] = [NS_HAS_PERMISSION, EVENT_HAS_PERMISSION];

/// Path manifest `permission_query_conditions` yang di-port submodul ini.
pub const PORTED_QUERY: [&str; 2] = [NS_QUERY, EVENT_QUERY];

/// Implementasi `has_permission` submodul ini untuk `path` manifest (None = bukan milik submodul ini).
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    Some(match path {
        NS_HAS_PERMISSION => notification_settings_has_permission,
        EVENT_HAS_PERMISSION => event_has_permission,
        _ => return None,
    })
}

/// Implementasi `permission_query_conditions` submodul ini untuk `path` manifest (None = bukan milik submodul ini).
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    Some(match path {
        NS_QUERY => notification_settings_query,
        EVENT_QUERY => event_query,
        _ => return None,
    })
}

/// `user or frappe.session.user`.
fn user_or_session(ctx: &Ctx, user: &str) -> String {
    if user.is_empty() {
        ctx.user.clone()
    } else {
        user.to_owned()
    }
}

/// Hak Notification Settings menurut peran user (`notification_settings.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NsAccess {
    /// Administrator: semua dokumen.
    All,
    /// System Manager: semua kecuali dokumen `Administrator`.
    AllButAdministrator,
    /// User lain: hanya dokumen bernama dirinya.
    Own,
}

async fn ns_access(ctx: &mut Ctx, user: &str) -> FrappeResult<NsAccess> {
    if user == ADMINISTRATOR {
        return Ok(NsAccess::All);
    }
    let system_manager = roles::get_roles(ctx, user)
        .await?
        .iter()
        .any(|r| r == "System Manager");
    Ok(if system_manager {
        NsAccess::AllButAdministrator
    } else {
        NsAccess::Own
    })
}

/// `notification_settings.py:has_permission(doc, ptype, user)`: Administrator semua; System Manager
/// `doc.name != "Administrator"`; lain `doc.name == user`.
fn notification_settings_allows(access: NsAccess, doc: &Document, user: &str) -> bool {
    let name = doc.name();
    match access {
        NsAccess::All => true,
        NsAccess::AllButAdministrator => name != Some(ADMINISTRATOR),
        NsAccess::Own => name == Some(user),
    }
}

fn notification_settings_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let access = ns_access(ctx, &user).await?;
        Ok(notification_settings_allows(access, doc, &user))
    })
}

/// `notification_settings.py:get_permission_query_conditions(user)`: Administrator tanpa kondisi; System Manager
/// `` (`tabNotification Settings`.name != 'Administrator') ``; lain `` (`tabNotification Settings`.name = <user>) ``.
fn notification_settings_condition(access: NsAccess, user: &str) -> Option<PermCond> {
    let name = col("Notification Settings", "name");
    match access {
        NsAccess::All => None,
        NsAccess::AllButAdministrator => {
            Some(PermCond::Expr(Condition::all().add(name.ne(ADMINISTRATOR))))
        }
        NsAccess::Own => Some(PermCond::Expr(Condition::all().add(name.eq(user)))),
    }
}

fn notification_settings_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let access = ns_access(ctx, &user).await?;
        Ok(notification_settings_condition(access, &user))
    })
}

/// Email peserta Event (`doc.event_participants`): baris child dokumen bila sudah ada di `doc` (dokumen baru atau
/// dimuat penuh), selain itu dimuat dari DB seperti akses atribut `LazyDocument` (`_load_child_table_from_db`).
async fn participant_emails(ctx: &mut Ctx, doc: &Document) -> FrappeResult<Vec<Option<String>>> {
    if let Some(rows) = doc.children.get("event_participants") {
        return Ok(rows.iter().map(|r| text(r, "email")).collect());
    }
    let Some(name) = doc.name().filter(|_| !doc.flags.is_new) else {
        return Ok(Vec::new());
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `email` FROM `tabEvent Participants` WHERE `parent` = ? AND `parenttype` = 'Event' \
         AND `parentfield` = 'event_participants' ORDER BY `idx` ASC",
        &[Value::from(name)],
    )
    .await?;
    Ok(rows
        .iter()
        .map(|r| match r.get("email") {
            None | Some(Value::Null) => None,
            Some(v) => Some(sql::py_str(v)),
        })
        .collect())
}

/// `event.py:has_permission(doc, ptype, user)`: Public atau milik user; peserta (`email == user`) boleh selain
/// `write`/`create`/`delete`; selain itu False.
fn event_allows(doc: &Document, ptype: &str, user: &str, participants: &[Option<String>]) -> bool {
    if text(doc, "event_type").as_deref() == Some("Public")
        || text(doc, "owner").as_deref() == Some(user)
    {
        return true;
    }
    if participants.iter().any(|e| e.as_deref() == Some(user)) {
        return !matches!(ptype, "write" | "create" | "delete");
    }
    false
}

fn event_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        // `doc.event_participants` hanya dibaca bila dua syarat pertama gagal.
        if event_allows(doc, ptype, &user, &[]) {
            return Ok(true);
        }
        let participants = participant_emails(ctx, doc).await?;
        Ok(event_allows(doc, ptype, &user, &participants))
    })
}

/// `event.py:get_permission_query_conditions(user)`: `` (`tabEvent`.`event_type`='Public' or
/// `tabEvent`.`owner`=<user>) ``, `` or `tabEvent`.`name` in (<shared>) `` bila ada Event yang di-share ke user
/// (`frappe.share.get_shared("Event", user)`, hak `read`), dan `` or exists (select 'x' from `tabEvent Participants`
/// ep where ep.parent=`tabEvent`.name and ep.email=<user>) ``. String upstream dibungkus kurung oleh
/// `database/query.py:get_permission_query_conditions`, jadi satu `Condition::any`.
fn event_condition(user: &str, shared: &[String]) -> PermCond {
    let mut any = Condition::any()
        .add(col("Event", "event_type").eq("Public"))
        .add(col("Event", "owner").eq(user));
    if !shared.is_empty() {
        any = any.add(col("Event", "name").is_in(shared.iter().map(String::as_str)));
    }
    let participant = Query::select()
        .expr(Expr::val("x"))
        .from_as(Alias::new("tabEvent Participants"), Alias::new("ep"))
        .and_where(Expr::col((Alias::new("ep"), Alias::new("parent"))).equals((
            Alias::new(karat_db::table_name("Event")),
            Alias::new("name"),
        )))
        .and_where(Expr::col((Alias::new("ep"), Alias::new("email"))).eq(user))
        .to_owned();
    PermCond::Expr(any.add(Expr::exists(participant)))
}

fn event_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let shared = share::get_shared(ctx, "Event", &user, &[], None, None).await?;
        Ok(Some(event_condition(&user, &shared)))
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use sea_query::MysqlQueryBuilder;

    fn render(cond: Option<PermCond>) -> String {
        let Some(PermCond::Expr(c)) = cond else {
            return "-".into();
        };
        Query::select()
            .column("name")
            .from(Alias::new("tabX"))
            .cond_where(c)
            .to_owned()
            .to_string(MysqlQueryBuilder)
    }

    fn doc(fields: &[(&str, &str)]) -> Document {
        let mut d = Document::new("Event");
        for (k, v) in fields {
            d.set(*k, *v);
        }
        d
    }

    #[test]
    fn notification_settings_per_peran() {
        let me = "u@example.com";
        let own = doc(&[("name", me)]);
        let admin = doc(&[("name", ADMINISTRATOR)]);
        let other = doc(&[("name", "x@example.com")]);
        for (access, d, want) in [
            (NsAccess::All, &admin, true),
            (NsAccess::All, &other, true),
            (NsAccess::AllButAdministrator, &admin, false),
            (NsAccess::AllButAdministrator, &other, true),
            (NsAccess::Own, &own, true),
            (NsAccess::Own, &other, false),
            (NsAccess::Own, &admin, false),
        ] {
            assert_eq!(
                notification_settings_allows(access, d, me),
                want,
                "{access:?}"
            );
        }
        assert_eq!(
            render(notification_settings_condition(NsAccess::All, me)),
            "-"
        );
        assert_eq!(
            render(notification_settings_condition(
                NsAccess::AllButAdministrator,
                me
            )),
            "SELECT `name` FROM `tabX` WHERE `tabNotification Settings`.`name` <> 'Administrator'"
        );
        assert_eq!(
            render(notification_settings_condition(NsAccess::Own, me)),
            "SELECT `name` FROM `tabX` WHERE `tabNotification Settings`.`name` = 'u@example.com'"
        );
    }

    #[test]
    fn event_has_permission_cabang() {
        let me = "u@example.com";
        let public = doc(&[("event_type", "Public"), ("owner", "a@example.com")]);
        let mine = doc(&[("event_type", "Private"), ("owner", me)]);
        let other = doc(&[("event_type", "Private"), ("owner", "a@example.com")]);
        let ikut = [Some("b@example.com".to_owned()), Some(me.to_owned())];
        for ptype in ["read", "write", "delete"] {
            assert!(event_allows(&public, ptype, me, &[]));
            assert!(event_allows(&mine, ptype, me, &[]));
            assert!(!event_allows(&other, ptype, me, &[]));
        }
        assert!(event_allows(&other, "read", me, &ikut));
        assert!(event_allows(&other, "share", me, &ikut));
        assert!(event_allows(&other, "print", me, &ikut));
        assert!(!event_allows(&other, "write", me, &ikut));
        assert!(!event_allows(&other, "create", me, &ikut));
        assert!(!event_allows(&other, "delete", me, &ikut));
        assert!(!event_allows(&other, "read", me, &[None]));
        // `event_type` peka huruf seperti `==` Python.
        let public_kecil = doc(&[("event_type", "public"), ("owner", "a@example.com")]);
        assert!(!event_allows(&public_kecil, "read", me, &[]));
    }

    #[test]
    fn event_kondisi_sql() {
        assert_eq!(
            render(Some(event_condition("u@example.com", &[]))),
            "SELECT `name` FROM `tabX` WHERE `tabEvent`.`event_type` = 'Public' OR `tabEvent`.`owner` = \
             'u@example.com' OR EXISTS(SELECT 'x' FROM `tabEvent Participants` AS `ep` WHERE `ep`.`parent` = \
             `tabEvent`.`name` AND `ep`.`email` = 'u@example.com')"
        );
        let shared = ["EV00001".to_owned(), "EV00002".to_owned()];
        assert!(
            render(Some(event_condition("u@example.com", &shared)))
                .contains("OR `tabEvent`.`name` IN ('EV00001', 'EV00002') OR EXISTS(")
        );
    }

    /// DB Karat pribadi (Karat-only; snapshot tanpa Event dan seri `EV.#####` tidak boleh ditulis di oracle hidup):
    /// kondisi Event untuk user_limited memilih Event Public, miliknya, yang di-share (`tabDocShare` read), dan yang
    /// ia ikuti (`tabEvent Participants`), bukan Event privat lain; `has_permission` peserta memuat child dari DB
    /// (dokumen lazy) dan menolak `write`. Notification Settings: user_limited hanya miliknya. Transaksi di-rollback.
    ///
    /// ```text
    /// KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-perm --lib hooks::misc
    /// ```
    #[tokio::test]
    async fn event_dan_notification_settings_db() {
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("GET", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        let me = "user_limited@example.com";
        ctx.set_user(me, Some("System User".into()));
        let event = "INSERT INTO `tabEvent` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, \
                     `idx`, `subject`, `starts_on`, `event_type`) VALUES (?, NOW(6), NOW(6), 'Administrator', ?, 0, \
                     0, ?, NOW(), ?)";
        for (name, owner, kind) in [
            ("s14-ev-pub", ADMINISTRATOR, "Public"),
            ("s14-ev-own", me, "Private"),
            ("s14-ev-part", ADMINISTRATOR, "Private"),
            ("s14-ev-share", ADMINISTRATOR, "Private"),
            ("s14-ev-none", ADMINISTRATOR, "Private"),
        ] {
            karat_db::execute(
                &mut ctx.db,
                event,
                &[name.into(), owner.into(), name.into(), kind.into()],
            )
            .await
            .unwrap();
        }
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabEvent Participants` (`name`, `creation`, `modified`, `modified_by`, `owner`, \
             `docstatus`, `idx`, `email`, `reference_doctype`, `parent`, `parentfield`, `parenttype`) VALUES \
             ('s14-ep-1', NOW(6), NOW(6), 'Administrator', 'Administrator', 0, 1, ?, 'Contact', 's14-ev-part', \
             'event_participants', 'Event')",
            &[me.into()],
        )
        .await
        .unwrap();
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabDocShare` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, \
             `idx`, `user`, `share_doctype`, `share_name`, `read`, `write`, `share`, `submit`, `everyone`) VALUES \
             ('s14-ds-1', NOW(6), NOW(6), 'Administrator', 'Administrator', 0, 0, ?, 'Event', 's14-ev-share', 1, \
             0, 0, 0, 0)",
            &[me.into()],
        )
        .await
        .unwrap();

        let Some(PermCond::Expr(cond)) = event_query(&mut ctx, me, "Event").await.unwrap() else {
            panic!("kondisi Event");
        };
        let stmt = Query::select()
            .column("name")
            .from(Alias::new("tabEvent"))
            .and_where(Expr::col("name").like("s14-ev-%"))
            .cond_where(cond)
            .order_by("name", sea_query::Order::Asc)
            .to_owned();
        let names: Vec<String> = karat_db::qb::select(&mut ctx.db, &stmt)
            .await
            .unwrap()
            .iter()
            .filter_map(|r| r.get("name").and_then(Value::as_str).map(str::to_owned))
            .collect();
        assert_eq!(
            names,
            ["s14-ev-own", "s14-ev-part", "s14-ev-pub", "s14-ev-share"]
        );

        let mut part = Document::new("Event");
        part.set("name", "s14-ev-part");
        part.set("owner", ADMINISTRATOR);
        part.set("event_type", "Private");
        assert!(
            event_has_permission(&mut ctx, &part, "read", me)
                .await
                .unwrap()
        );
        assert!(
            !event_has_permission(&mut ctx, &part, "write", me)
                .await
                .unwrap()
        );
        let mut none = part.clone();
        none.set("name", "s14-ev-none");
        assert!(
            !event_has_permission(&mut ctx, &none, "read", me)
                .await
                .unwrap()
        );

        let Some(PermCond::Expr(ns)) =
            notification_settings_query(&mut ctx, me, "Notification Settings")
                .await
                .unwrap()
        else {
            panic!("kondisi Notification Settings");
        };
        let stmt = Query::select()
            .column("name")
            .from(Alias::new("tabNotification Settings"))
            .cond_where(ns)
            .to_owned();
        let rows = karat_db::qb::select(&mut ctx.db, &stmt).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("name").and_then(Value::as_str), Some(me));
        assert!(
            notification_settings_query(&mut ctx, ADMINISTRATOR, "Notification Settings")
                .await
                .unwrap()
                .is_none()
        );
        ctx.db.rollback_and_chain().await.unwrap();
    }

    #[test]
    fn path_manifest_terdaftar() {
        for p in PORTED_HAS_PERMISSION {
            assert!(has_permission_hook(p).is_some(), "{p}");
        }
        for p in PORTED_QUERY {
            assert!(query_conditions_hook(p).is_some(), "{p}");
        }
        assert!(has_permission_hook(NS_QUERY).is_none());
        assert!(query_conditions_hook(EVENT_HAS_PERMISSION).is_none());
    }
}
