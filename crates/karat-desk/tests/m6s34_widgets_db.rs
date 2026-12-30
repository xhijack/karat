//! M6 S34 (K-M6-115): the permission guards of the dashboard, widget dialog, onboarding, and tour methods
//! (`frappe/desk/doctype/`, `frappe/desk/desktop.py`) as a normal user. The full answers are checked by the
//! difftests `write/desk/dashboard_widgets*` and `write/desk/onboarding_tours`; here every guard has one test, so
//! that its mutant shows up on its own.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s34 cargo test -p karat-desk --test m6s34_widgets_db
//! ```
//!
//! All writes stay in the test transaction and are never committed. Without `KARAT_TEST_SITES` the tests are
//! skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock};
use karat_doc::DocState;
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const LIMITED: &str = "user_limited@example.com";
const DASHBOARD: &str = "frappe.desk.doctype.dashboard.dashboard";
const CARD: &str = "frappe.desk.doctype.number_card.number_card";
const CHART: &str = "frappe.desk.doctype.dashboard_chart.dashboard_chart";
const TICK: &str = "frappe.desk.desktop.update_onboarding_step";
const STEPS: &str = "frappe.desk.doctype.onboarding_step.onboarding_step.get_onboarding_steps";

struct Fixture {
    ctx: Ctx,
    reg: Registry,
}

impl Fixture {
    /// A session of `user_limited` (role KT User).
    async fn new() -> Option<Self> {
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return None;
        };
        Some(Self::in_dir(PathBuf::from(sites)).await)
    }

    /// Administrator on the same site with `developer_mode` on.
    async fn developer_mode() -> Option<Self> {
        let sites = PathBuf::from(std::env::var("KARAT_TEST_SITES").ok()?);
        let dir = std::env::temp_dir().join(format!("karat-m6s34-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("karat.localhost")).unwrap();
        for file in [
            "common_site_config.json",
            "karat.localhost/site_config.json",
        ] {
            let text = std::fs::read(sites.join(file)).unwrap();
            let mut config: Json = serde_json::from_slice(&text).unwrap();
            config["developer_mode"] = json!(1);
            std::fs::write(dir.join(file), config.to_string()).unwrap();
        }
        let mut fixture = Self::in_dir(dir.clone()).await;
        std::fs::remove_dir_all(dir).unwrap();
        fixture
            .ctx
            .set_user("Administrator", Some("System User".into()));
        Some(fixture)
    }

    async fn in_dir(sites: PathBuf) -> Self {
        let site = karat_db::Sites::new(sites)
            .get("karat.localhost")
            .await
            .unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            RequestHead::for_test("POST", "/api/method/x", &[]),
            Arc::new(SystemClock),
            ss,
        );
        ctx.set_user(LIMITED, Some("System User".into()));
        let mut reg = Registry::new();
        karat_desk::register(&mut reg);
        karat_jobs::testing::install(&mut ctx, &reg);
        Self { ctx, reg }
    }

    async fn call(&mut self, method: &str, form: Json) -> Result<Json, FrappeError> {
        let spec = self.reg.get(method).unwrap().clone();
        let args = spec.bind(form.as_object().unwrap()).unwrap();
        Ok((spec.handler)(&mut self.ctx, args)
            .await?
            .unwrap_or_default())
    }

    async fn denied(&mut self, method: &str, form: Json) {
        let err = self.call(method, form).await.unwrap_err();
        assert_eq!(err.exc, ExcType::PermissionError, "{method}: {err}");
    }

    async fn sql(&mut self, query: &str) {
        karat_db::execute(&mut self.ctx.db, query, &[])
            .await
            .unwrap_or_else(|e| panic!("{query}: {e:?}"));
    }

    async fn texts(&mut self, query: &str) -> Vec<String> {
        let rows = karat_db::sql(&mut self.ctx.db, query, &[]).await.unwrap();
        rows.iter()
            .map(|r| karat_doc::pyval::cstr(r.values().next().unwrap()))
            .collect()
    }

    /// Onboarding for one role, with one step of the same name. Its name is always new: other tests run concurrently in
    /// their own transactions, and equal names lock each other.
    async fn onboarding(&mut self, role: &str) -> String {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("S34 {role} {}", COUNT.fetch_add(1, Ordering::Relaxed));
        for q in [
            format!(
                "INSERT INTO `tabOnboarding Step` (`name`, `title`, `action`, `validate_action`) \
                 VALUES ('{name}', '{name}', 'Go to Page', 1)"
            ),
            format!(
                "INSERT INTO `tabModule Onboarding` (`name`, `title`, `module`) \
                 VALUES ('{name}', '{name}', 'Desk')"
            ),
            format!(
                "INSERT INTO `tabOnboarding Step Map` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `step`) \
                 VALUES ('{name}', '{name}', 'Module Onboarding', 'steps', 1, '{name}')"
            ),
            format!(
                "INSERT INTO `tabOnboarding Permission` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `role`) \
                 VALUES ('{name}', '{name}', 'Module Onboarding', 'allow_roles', 1, '{role}')"
            ),
        ] {
            self.sql(&q).await;
        }
        name
    }
}

fn names(rows: &Json) -> Vec<String> {
    let rows = rows.as_array().unwrap();
    let first = |r: &Json| {
        r.get(0)
            .or(r.get("name"))
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()
    };
    rows.iter().map(first).collect()
}

macro_rules! fixture {
    () => {
        match Fixture::new().await {
            Some(u) => u,
            None => return,
        }
    };
}

/// `get_permitted_charts` and `get_permitted_cards`: widgets on a DocType that cannot be read are not mentioned.
#[tokio::test]
async fn dashboard_drops_unreadable_widgets() {
    let mut u = fixture!();
    for (table, field) in [
        ("Dashboard Chart Link", "chart"),
        ("Number Card Link", "card"),
    ] {
        u.sql(&format!(
            "UPDATE `tab{table}` SET `{field}` = 'kt4-{field}-errorlog' WHERE `parent` = 'kt4-dashboard'"
        ))
        .await;
    }
    let args = json!({"dashboard_name": "kt4-dashboard"});
    for method in ["get_permitted_charts", "get_permitted_cards"] {
        let path = format!("{DASHBOARD}.{method}");
        assert_eq!(u.call(&path, args.clone()).await.unwrap(), json!([]));
        u.ctx.set_user("Administrator", Some("System User".into()));
        let rows = u.call(&path, args.clone()).await.unwrap();
        assert_eq!(rows.as_array().unwrap().len(), 1, "{method}");
        u.ctx.set_user(LIMITED, Some("System User".into()));
    }
}

/// `get_cards_for_user`, `get_charts_for_user`, and `get_custom_blocks_for_user`: private items of other users do
/// not show in the dialog.
#[tokio::test]
async fn dialog_does_not_mention_other_users_private_items() {
    let mut u = fixture!();
    u.sql("UPDATE `tabNumber Card` SET `is_public` = 0 WHERE `name` = 'kt4-card-simple'")
        .await;
    u.sql("UPDATE `tabDashboard Chart` SET `is_public` = 0 WHERE `name` = 'kt4-chart-simple'")
        .await;
    u.sql("UPDATE `tabCustom HTML Block` SET `private` = 1 WHERE `name` = 'kt4-html-admin'")
        .await;
    let args = |doctype: &str| json!({"doctype": doctype, "txt": "", "searchfield": "name", "start": 0, "page_len": 50, "filters": {}});
    for (method, doctype, private) in [
        (
            format!("{CARD}.get_cards_for_user"),
            "Number Card",
            "kt4-card-simple",
        ),
        (
            format!("{CHART}.get_charts_for_user"),
            "Dashboard Chart",
            "kt4-chart-simple",
        ),
        (
            "frappe.desk.doctype.custom_html_block.custom_html_block.get_custom_blocks_for_user"
                .to_owned(),
            "Custom HTML Block",
            "kt4-html-admin",
        ),
    ] {
        let listed = |rows: Json| names(&rows).iter().any(|n| n == private);
        assert!(
            !listed(u.call(&method, args(doctype)).await.unwrap()),
            "{method}"
        );
        u.sql(&format!(
            "UPDATE `tab{doctype}` SET `owner` = '{LIMITED}' WHERE `name` = '{private}'"
        ))
        .await;
        assert!(
            listed(u.call(&method, args(doctype)).await.unwrap()),
            "{method}"
        );
    }
}

/// Cards in a module that is blocked for the user do not show in the dialog, not even public ones.
#[tokio::test]
async fn card_dialog_respects_blocked_modules() {
    let mut u = fixture!();
    let args = json!({"doctype": "Number Card", "txt": "kt4", "searchfield": "name", "start": 0, "page_len": 50, "filters": {}});
    let path = format!("{CARD}.get_cards_for_user");
    let before = names(&u.call(&path, args.clone()).await.unwrap());
    assert!(before.contains(&"kt4-card-simple".to_owned()), "{before:?}");
    u.sql("UPDATE `tabNumber Card` SET `module` = 'Modul Asing' WHERE `name` = 'kt4-card-simple'")
        .await;
    let after = names(&u.call(&path, args).await.unwrap());
    assert!(!after.contains(&"kt4-card-simple".to_owned()), "{after:?}");
}

/// `add_card_to_dashboard` and `add_chart_to_dashboard` save the Dashboard with the permissions of the session
/// user.
#[tokio::test]
async fn linking_needs_dashboard_write_permission() {
    let mut u = fixture!();
    for (path, table, name) in [
        (
            format!("{CARD}.add_card_to_dashboard"),
            "Number Card Link",
            "kt4-card-errorlog",
        ),
        (
            format!("{CHART}.add_chart_to_dashboard"),
            "Dashboard Chart Link",
            "kt4-chart-errorlog",
        ),
    ] {
        let args = json!({"args": {"dashboard": "kt4-dashboard", "name": name}});
        u.denied(&path, args).await;
        let links = format!("SELECT COUNT(*) FROM `tab{table}` WHERE `parent` = 'kt4-dashboard'");
        assert_eq!(u.texts(&links).await, ["1"], "{table}");
    }
}

/// `can_update_step`: only the roles of an onboarding that contains the step; nobody can mark a loose step.
#[tokio::test]
async fn step_only_for_its_onboarding_roles() {
    let mut u = fixture!();
    let own = u.onboarding("KT User").await;
    let other = u.onboarding("System Manager").await;
    let tick = |name: &str| json!({"name": name, "field": "is_complete", "value": 1});
    let show = |name: &str| json!({"ob_steps": [{"step": name}]});

    u.denied(TICK, tick(&other)).await;
    u.denied(STEPS, show(&other)).await;
    assert_eq!(
        u.call(STEPS, show(&own)).await.unwrap()[0]["name"],
        own.as_str()
    );
    u.call(TICK, tick(&own)).await.unwrap();
    let done =
        "SELECT `name` FROM `tabOnboarding Step` WHERE `is_complete` = 1 AND `name` LIKE 'S34%'";
    assert_eq!(u.texts(done).await, [own.as_str()]);
    let finished =
        "SELECT `name` FROM `tabModule Onboarding` WHERE `is_complete` = 1 AND `name` LIKE 'S34%'";
    assert_eq!(u.texts(finished).await, [own.as_str()]);

    u.sql(&format!(
        "DELETE FROM `tabOnboarding Step Map` WHERE `parent` = '{other}'"
    ))
    .await;
    u.ctx.set_user("Administrator", Some("System User".into()));
    u.denied(TICK, tick(&other)).await;
}

/// A step whose work is seen as unfinished cannot be ticked, but it can be skipped.
#[tokio::test]
async fn unfinished_step_cannot_be_ticked() {
    let mut u = fixture!();
    let step = u.onboarding("KT User").await;
    u.sql(&format!(
        "UPDATE `tabOnboarding Step` SET `action` = 'Create Entry', `reference_document` = 'KT Simple', \
         `route_options` = '{{\"title\": \"S34 tidak ada\"}}' WHERE `name` = '{step}'"
    ))
    .await;
    let err = u
        .call(
            TICK,
            json!({"name": step, "field": "is_complete", "value": 1}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError, "{err}");
    u.call(
        TICK,
        json!({"name": step, "field": "is_skipped", "value": 1}),
    )
    .await
    .unwrap();
    let state = format!(
        "SELECT CONCAT(`is_complete`, `is_skipped`) FROM `tabOnboarding Step` WHERE `name` = '{step}'"
    );
    assert_eq!(u.texts(&state).await, ["01"]);
}

/// `reset_tour` changes the status of all users, so System Manager only.
#[tokio::test]
async fn reset_tour_only_system_manager() {
    let mut u = fixture!();
    let args = json!({"tour_name": "S34"});
    u.denied("frappe.desk.doctype.form_tour.form_tour.reset_tour", args)
        .await;
}

/// DEV-106: the two filter setting fields of cards and charts use the same `create` permission as the normal form.
/// An empty value from the Desk dialog is still accepted.
#[tokio::test]
async fn filter_settings_need_create_permission() {
    let mut u = fixture!();
    let card = json!({"label": "S34 Izin", "type": "Document Type", "function": "Count", "document_type": "KT Simple"});
    let chart = json!({"chart_name": "S34 Izin", "chart_type": "Count", "document_type": "KT Simple", "based_on": "creation", "filters_json": "[]"});
    let with = |base: &Json, field: &str, value: Json| {
        let mut args = base.clone();
        args[field] = value;
        json!({"args": args})
    };
    let cards = "SELECT COUNT(*) FROM `tabNumber Card` WHERE `label` = 'S34 Izin'";
    let charts = "SELECT COUNT(*) FROM `tabDashboard Chart` WHERE `chart_name` LIKE 'S34 Izin%'";
    for (path, base) in [
        (format!("{CARD}.create_number_card"), &card),
        (format!("{CARD}.create_report_number_card"), &card),
        (format!("{CHART}.create_dashboard_chart"), &chart),
        (format!("{CHART}.create_report_chart"), &chart),
    ] {
        for field in ["filters_config", "dynamic_filters_json"] {
            for value in [json!("[[1]]"), json!([[1]]), json!({"a": 1})] {
                u.denied(&path, with(base, field, value)).await;
            }
        }
    }
    assert_eq!(u.texts(cards).await, ["0"]);
    assert_eq!(u.texts(charts).await, ["0"]);

    for (path, base, count) in [
        (format!("{CARD}.create_number_card"), &card, cards),
        (format!("{CHART}.create_dashboard_chart"), &chart, charts),
    ] {
        let blank = with(base, "dynamic_filters_json", json!("[]"));
        u.call(&path, blank).await.unwrap();
        assert_eq!(u.texts(count).await, ["1"], "{path}");
        u.ctx.set_user("Administrator", Some("System User".into()));
        let filled = with(base, "dynamic_filters_json", json!("[[1]]"));
        u.call(&path, filled).await.unwrap();
        assert_eq!(u.texts(count).await, ["2"], "{path}");
        u.ctx.set_user(LIMITED, Some("System User".into()));
    }
}

/// DEV-107: heatmap charts use the same DocType, row, and field permissions as the other chart branches.
#[tokio::test]
async fn heatmap_uses_permissions_of_other_branches() {
    let mut u = fixture!();
    for (name, doctype) in [("errorlog", "Error Log"), ("simple", "KT Simple")] {
        u.sql(&format!(
            "UPDATE `tabDashboard Chart` SET `type` = 'Heatmap', `chart_type` = 'Count', `based_on` = 'creation', \
             `document_type` = '{doctype}' WHERE `name` = 'kt4-chart-{name}'"
        ))
        .await;
    }
    let path = format!("{CHART}.get");
    let args = |name: &str, filters: Json| json!({"chart_name": format!("kt4-chart-{name}"), "refresh": 1, "heatmap_year": "2026", "filters": filters.to_string()});
    let total = |chart: Json| -> f64 {
        let points = chart["dataPoints"].as_object().unwrap().clone();
        points.values().filter_map(Json::as_f64).sum()
    };

    u.denied(&path, args("errorlog", json!([]))).await;

    let count = "SELECT COUNT(*) FROM `tabKT Simple` WHERE YEAR(`creation`) = 2026";
    let all: f64 = u.texts(count).await[0].parse().unwrap();
    assert_eq!(
        total(u.call(&path, args("simple", json!([]))).await.unwrap()),
        all
    );
    u.ctx
        .set_user("user_perm@example.com", Some("System User".into()));
    // The User Permission names two KT Simple documents.
    assert_eq!(
        total(u.call(&path, args("simple", json!([]))).await.unwrap()),
        2.0
    );

    u.ctx.set_user(LIMITED, Some("System User".into()));
    u.sql("UPDATE `tabDashboard Chart` SET `document_type` = 'KT Types' WHERE `name` = 'kt4-chart-simple'")
        .await;
    u.call(&path, args("simple", json!([]))).await.unwrap();
    for field in ["hidden_amount", "masked_note"] {
        let filters = json!([["KT Types", field, "!=", "x"]]);
        u.denied(&path, args("simple", filters)).await;
    }

    u.sql(
        "UPDATE `tabDashboard Chart` SET `document_type` = 'KT Attach', `chart_type` = 'Sum', \
         `value_based_on` = 'masked_amount' WHERE `name` = 'kt4-chart-simple'",
    )
    .await;
    u.denied(&path, args("simple", json!([]))).await;
    u.ctx.set_user("Administrator", Some("System User".into()));
    let chart = u.call(&path, args("simple", json!([]))).await.unwrap();
    assert_eq!(total(chart), 1334.0);
}

/// `Dashboard.validate` during a fixture import in `developer_mode`: charts and cards that are not standard yet are
/// named in its message.
#[tokio::test]
async fn standard_dashboard_contains_only_standard_items() {
    let Some(mut u) = Fixture::developer_mode().await else {
        return;
    };
    let save = async |u: &mut Fixture, name: &str| {
        let mut st = DocState::new_doc(&mut u.ctx, "Dashboard").await.unwrap();
        let values = json!({
            "dashboard_name": name, "is_standard": 1, "module": "Desk",
            "charts": [{"chart": "kt4-chart-simple"}, {"chart": "kt4-chart-errorlog"}],
            "cards": [{"card": "kt4-card-simple"}],
        });
        st.update(&mut u.ctx, values.as_object().unwrap())
            .await
            .unwrap();
        karat_doc::lifecycle::insert(&mut u.ctx, &mut st).await
    };
    u.sql("UPDATE `tabDashboard Chart` SET `is_standard` = 1 WHERE `name` = 'kt4-chart-errorlog'")
        .await;
    for in_import in [true, false] {
        u.ctx.flags.in_import = in_import;
        u.ctx.message_log.clear();
        let err = save(&mut u, "S34 Standar").await.unwrap_err();
        assert_eq!(err.exc, ExcType::ValidationError, "{err}");
        let log = u.ctx.message_log.last().unwrap();
        assert_eq!(log.title, "Standard Not Set");
        assert!(log.is_minimizable);
        assert_eq!(
            err.message,
            "Please set the following documents in this Dashboard as standard first.<br>\
             <p><strong>Dashboard Chart</strong></p>\
             <div><a href=\"/desk/Form/Dashboard Chart/kt4-chart-simple\">kt4-chart-simple</a></div><br>\
             <p><strong>Number Card</strong></p>\
             <div><a href=\"/desk/Form/Number Card/kt4-card-simple\">kt4-card-simple</a></div><br>"
        );
    }
    u.sql("UPDATE `tabDashboard Chart` SET `is_standard` = 1 WHERE `name` = 'kt4-chart-simple'")
        .await;
    u.sql("UPDATE `tabNumber Card` SET `is_standard` = 1 WHERE `name` = 'kt4-card-simple'")
        .await;
    let err = save(&mut u, "S34 Standar").await.unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err}");
    u.ctx.flags.in_import = true;
    save(&mut u, "S34 Standar").await.unwrap();
}

/// `update_completion` processes the newest onboarding first, so an onboarding that waits for another one still
/// reads its old status.
#[tokio::test]
async fn onboarding_status_computed_from_latest() {
    let mut u = fixture!();
    for (steps, onboardings) in [
        (
            ["S34 A Langkah", "S34 A Tunggu"],
            ["S34 A Lama", "S34 B Baru"],
        ),
        (
            ["S34 Z Langkah", "S34 Z Tunggu"],
            ["S34 Z Lama", "S34 Y Baru"],
        ),
    ] {
        let ([step, wait], [older, newer]) = (steps, onboardings);
        for q in [
            format!(
                "INSERT INTO `tabOnboarding Step` (`name`, `title`, `action`, `is_complete`, `module_onboarding`) \
                 VALUES ('{step}', '{step}', 'Go to Page', 1, NULL), \
                        ('{wait}', '{wait}', 'Complete Onboarding', 0, '{older}')"
            ),
            format!(
                "INSERT INTO `tabModule Onboarding` (`name`, `title`, `module`, `is_complete`) \
                 VALUES ('{older}', '{older}', 'Desk', 1), ('{newer}', '{newer}', 'Desk', 1)"
            ),
            format!(
                "INSERT INTO `tabOnboarding Step Map` \
                 (`name`, `creation`, `parent`, `parenttype`, `parentfield`, `idx`, `step`, `is_optional`) VALUES \
                 ('{older} 1', '2026-01-01', '{older}', 'Module Onboarding', 'steps', 1, '{step}', 0), \
                 ('{newer} 1', '2026-01-02', '{newer}', 'Module Onboarding', 'steps', 1, '{step}', 1), \
                 ('{newer} 2', '2026-01-02', '{newer}', 'Module Onboarding', 'steps', 2, '{wait}', 0)"
            ),
        ] {
            u.sql(&q).await;
        }
        u.ctx.set_user("Administrator", Some("System User".into()));
        let form = json!({"name": step, "field": "is_complete", "value": 0});
        u.call(TICK, form).await.unwrap();
        let state = format!(
            "SELECT `is_complete` FROM `tabModule Onboarding` WHERE `name` IN ('{older}', '{newer}') \
             ORDER BY `name` = '{newer}'"
        );
        assert_eq!(u.texts(&state).await, ["0", "1"], "{older}");
    }
}

/// `get_record_filters` reads `route_options` with `frappe.parse_json` (orjson), which rejects NaN.
#[tokio::test]
async fn route_options_read_like_parse_json() {
    let mut u = fixture!();
    let step = u.onboarding("KT User").await;
    u.sql(&format!(
        "UPDATE `tabOnboarding Step` SET `action` = 'Create Entry', `reference_document` = 'KT Simple', \
         `route_options` = '{{\"title\": NaN}}' WHERE `name` = '{step}'"
    ))
    .await;
    let form = json!({"name": step, "field": "is_complete", "value": 1});
    let err = u.call(TICK, form).await.unwrap_err();
    assert_eq!(err.exc, ExcType::OrjsonJSONDecodeError, "{err}");
}
