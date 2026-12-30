//! Test app on top of the `karat` facade (M6 S6): one DocType with a controller, one method, and one function per kind
//! of hook that the server runs. The DB seed and the end-to-end checks are in `tests/m6s06_app_min.rs`.

pub mod api;
/// DocType module functions. Their path equals the Python path (`<app>.<module>.doctype.<name>.<name>.<function>`), so
/// `/api/v2/method/Min Note/<function>` (`frappe/modules/utils.py:load_doctype_module`) finds them.
pub mod app_min {
    pub mod doctype {
        pub mod min_note {
            #[allow(clippy::module_inception)]
            pub mod min_note;
        }
    }
}
pub mod hooks;
pub mod min_note;

karat::app!(AppMin {
    title: "App Min",
    version: "0.1.0",
    hooks: hooks::hooks(),
    methods: [api::summarize, api::search, api::create, api::check, app_min::doctype::min_note::min_note::tally],
    controllers: { "Min Note" => min_note::MinNote },
    callables: {
        "app_min.hooks.prepare" => Install(hooks::prepare),
        "app_min.hooks.boot" => Boot(hooks::boot),
        "app_min.hooks.login" => Login(hooks::login),
        "app_min.hooks.screen" => AppPermission(hooks::screen),
        "app_min.hooks.archive" => AppPermission(hooks::archive),
        "app_min.hooks.allowed" => HasPermission(hooks::allowed),
        "app_min.hooks.condition" => QueryCondition(hooks::condition),
    },
    doc_events: { "app_min.hooks.mark" => hooks::mark },
    jobs: { "app_min.hooks.daily" => hooks::daily },
    dashboards: { "Min Note" => min_note::dashboard },
    cli_functions: {
        "app_min.api.greeting" => api::greeting,
        "app_min.api.record" => api::record,
        "app_min.api.ddl" => api::ddl,
    },
});

/// [`AppMin`] after a version bump; everything else is the same.
pub struct NextVersion;

impl karat::App for NextVersion {
    fn name(&self) -> &'static str {
        AppMin.name()
    }
    fn title(&self) -> &'static str {
        AppMin.title()
    }
    fn version(&self) -> &'static str {
        "0.2.0"
    }
    fn files(&self) -> &'static karat::Pack {
        AppMin.files()
    }
    fn hooks(&self) -> karat::Json {
        AppMin.hooks()
    }
    fn dashboards(&self) -> Vec<(&'static str, karat::DashboardFn)> {
        AppMin.dashboards()
    }
    fn register(&self, r: &mut karat::AppRegistrar<'_>) {
        AppMin.register(r);
    }
}
