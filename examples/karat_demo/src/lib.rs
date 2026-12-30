//! Karat example app: three DocTypes, one controller, one method, one Script Report, one Workflow (`fixtures/`),
//! install and uninstall hooks, `doc_events`, a daily job, and one patch.
//!
//! `karat_demo/` contains the same files as the Python package of a Frappe app; the logic is in `src/`. A Python app
//! with the same behaviour is in `oracle/oe-apps/karat_demo/` and is compared with this app by `scripts/appcycle.sh`
//! and `scripts/demo-parity.sh`, so a change on one side must be followed on the other.

pub mod api;
pub mod demo_task;
pub mod demo_task_summary;
pub mod events;
pub mod hooks;
pub mod install;
pub mod patches;
pub mod tasks;

karat::app!(KaratDemo {
    title: "Karat Demo",
    version: "0.1.0",
    hooks: hooks::hooks(),
    methods: [api::hello],
    controllers: { "Demo Task" => demo_task::DemoTask },
    plain: ["Demo Project", "Demo Task Item"],
    callables: {
        "karat_demo.install.before_install" => Install(install::before_install),
        "karat_demo.install.after_install" => Install(install::after_install),
        "karat_demo.install.before_uninstall" => Install(install::before_uninstall),
        "karat_demo.install.after_uninstall" => Install(install::after_uninstall),
    },
    doc_events: { "karat_demo.events.log_total" => events::log_total },
    jobs: { "karat_demo.tasks.daily" => tasks::daily },
    reports: { ("Karat Demo", "Demo Task Summary") => demo_task_summary::execute },
    patches: {
        pre_model_sync: {},
        post_model_sync: {
            /// Fill the empty status of Demo Projects.
            "karat_demo.patches.v0_1.backfill" => patches::v0_1::backfill,
        },
    },
});
