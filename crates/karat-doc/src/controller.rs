//! Controller Python (`get_controller(doctype)`) tidak dijalankan Karat (D7). Strategi port: ADR 0004 opsi D
//! (M3-D2): registri controller Rust ([`ControllerRegistry`]), status per DocType ([`Status`]), fail-closed per
//! event untuk DocType `Unported`, promosi hanya eksplisit lewat skenario.
//!
//! Status bawaan ([`ControllerRegistry::builtin`]), sama dengan aturan M1/M2:
//!
//! - `Plain`: DocType app `karat_fixtures` (modul `Karat Fixtures`, `Karat Fixtures V4`, dan `Karat Fixtures V5`: semua
//!   controller-nya `pass`, dicek di `oracle/apps/karat_fixtures`) dan DocType kustom (`custom=1`, bukan tree) yang
//!   memakai kelas `Document` dasar.
//! - `Internal(&[Use::InternalInsert])`: `Version` (insert internal dari `save_version`; controller-nya hanya punya
//!   `onload` dan helper diff) dan `Activity Log` (insert internal dari [`crate::activity_log`], `before_insert`/
//!   `validate` di-port di sana).
//! - `Unported`: selebihnya, dijawab D-4 (STUB S-DOC-12) sampai controller-nya di-port (M4–M6, SDK).
//!
//! - `Internal(&[Use::InternalInsert])` juga untuk `Deleted Document` (`add_to_deleted_document`: hanya
//!   `db_insert`) dan `Comment` (feed `Deleted` dari `delete_doc.insert_feed`). Comment didaftarkan lewat
//!   [`ControllerRegistry::internal_with`] dengan controller sempit [`crate::comment::CommentController`] (ADR 0004
//!   varian D+ butir 1, K6): event yang diklaim controller itu (`validate`, `after_insert`, `on_update`) dijalankan,
//!   event inti lain yang hook-nya tidak kosong di manifest tetap D-4.
//!
//! Manifest controller inti ([`core_manifest`], `data/core_controllers.v16.63.1.json`, dibangkitkan
//! `oracle/scripts/gen_core_controllers.py` dengan `ast` di Python container oracle) mencatat hook lifecycle yang
//! badannya tidak kosong per DocType inti frappe. Dispatcher ([`crate::dispatch::run_method`]) memakainya untuk
//! fail-closed per event (ADR 0004 butir 5, STUB S-DOC-12). Handler `doc_events["*"]` frappe didaftarkan
//! [`crate::doc_events::register`] sebagai tabel no-op bersyarat (M3-D3).
//!
//! Varian D+ (ADR 0004 bagian "Varian D+" butir 2, docs/m3/handoff-keputusan.md K5): manifest juga mencatat `init`
//! (`__init__`/`__setup__` yang tidak trivial; [`CoreController::has_hook`] lalu benar untuk semua event),
//! `class_attrs` (atribut kelas, mis. `no_feed_on_delete` untuk [`no_feed_on_delete`]), `properties`, dan
//! `fingerprints` (sidik jari `ast.dump` per fungsi, di-pin uji `tests/core_controllers.rs` untuk logika yang
//! di-port).

use crate::DocState;
use karat_core::{BoxFuture, Ctx, DocMeta, FrappeResult};
use serde_json::{Map, Value as Json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

/// Event lifecycle yang diteruskan ke `Document.run_method` (`model/document.py` 1562–1583) dan `Document.hook`
/// (1937–1985), ditambah event di luar simpan (`db_set`, discard, rename, `onload`) dari docs/m3/lifecycle.md 2.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    BeforeInsert,
    BeforeNaming,
    Autoname,
    BeforeValidate,
    Validate,
    BeforeSave,
    BeforeSubmit,
    BeforeCancel,
    BeforeUpdateAfterSubmit,
    AfterInsert,
    OnUpdate,
    OnSubmit,
    OnCancel,
    OnUpdateAfterSubmit,
    OnChange,
    OnTrash,
    AfterDelete,
    BeforeDiscard,
    OnDiscard,
    BeforeChange,
    BeforeRename,
    AfterRename,
    Onload,
}

impl Event {
    pub const ALL: [Event; 23] = [
        Event::BeforeInsert,
        Event::BeforeNaming,
        Event::Autoname,
        Event::BeforeValidate,
        Event::Validate,
        Event::BeforeSave,
        Event::BeforeSubmit,
        Event::BeforeCancel,
        Event::BeforeUpdateAfterSubmit,
        Event::AfterInsert,
        Event::OnUpdate,
        Event::OnSubmit,
        Event::OnCancel,
        Event::OnUpdateAfterSubmit,
        Event::OnChange,
        Event::OnTrash,
        Event::AfterDelete,
        Event::BeforeDiscard,
        Event::OnDiscard,
        Event::BeforeChange,
        Event::BeforeRename,
        Event::AfterRename,
        Event::Onload,
    ];

    /// Nama method upstream (argumen `run_method`, key `doc_events`).
    pub fn as_str(self) -> &'static str {
        match self {
            Event::BeforeInsert => "before_insert",
            Event::BeforeNaming => "before_naming",
            Event::Autoname => "autoname",
            Event::BeforeValidate => "before_validate",
            Event::Validate => "validate",
            Event::BeforeSave => "before_save",
            Event::BeforeSubmit => "before_submit",
            Event::BeforeCancel => "before_cancel",
            Event::BeforeUpdateAfterSubmit => "before_update_after_submit",
            Event::AfterInsert => "after_insert",
            Event::OnUpdate => "on_update",
            Event::OnSubmit => "on_submit",
            Event::OnCancel => "on_cancel",
            Event::OnUpdateAfterSubmit => "on_update_after_submit",
            Event::OnChange => "on_change",
            Event::OnTrash => "on_trash",
            Event::AfterDelete => "after_delete",
            Event::BeforeDiscard => "before_discard",
            Event::OnDiscard => "on_discard",
            Event::BeforeChange => "before_change",
            Event::BeforeRename => "before_rename",
            Event::AfterRename => "after_rename",
            Event::Onload => "onload",
        }
    }

    /// Kebalikan [`Event::as_str`].
    pub fn from_name(name: &str) -> Option<Event> {
        Event::ALL.into_iter().find(|e| e.as_str() == name)
    }
}

/// Untuk apa dokumen dipakai (gerbang status [`Status::allows`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// `getdoc`: `run_onload`, tanpa event lain.
    Load,
    /// `savedocs`/REST/`frappe.client`: insert/update dari klien.
    Save,
    /// Insert internal Karat (mis. Version dari `save_version`).
    InternalInsert,
    /// Submit (`docstatus` 0 -> 1).
    Submit,
    /// Cancel (`docstatus` 1 -> 2).
    Cancel,
    /// Hapus (`delete_doc`).
    Delete,
}

/// Method whitelisted di kelas controller (`run_doc_method`); titik perluasan M5/M6.
pub type DocMethod = for<'a> fn(
    &'a mut Ctx,
    &'a mut DocState,
    Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>>;

/// Handler `doc_events` (path bertitik dari manifest hooks D-12) yang di-port ke Rust: `f(doc, method)`.
pub type DocEventHandler =
    for<'a> fn(&'a mut Ctx, &'a mut DocState, Event) -> BoxFuture<'a, FrappeResult<Option<Json>>>;

/// Override penyimpanan (`db_insert`, `db_update`, `load_from_db`); titik perluasan M6, tanpa method di M3.
pub trait DocStorage: Send + Sync {}

/// Controller Rust untuk satu DocType (padanan kelas controller Python).
pub trait DocController: Send + Sync + 'static {
    /// Event yang diimplementasikan (harus ada di manifest controller inti untuk DocType inti).
    fn events(&self) -> &'static [Event];
    /// Jalankan satu event. Nilai kembali dikomposisi dispatcher seperti `add_to_return_value`.
    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>>;
    fn storage(&self) -> Option<&dyn DocStorage> {
        None
    }
    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        &[]
    }
    /// `__setup__` (`model/document.py:Document.init_from_dict` 478 dan `load_from_db` 546): dipanggil setiap
    /// `DocState` dibangun (dokumen baru, dari dict, dimuat), mis. `User.__setup__` memasang
    /// `flags.ignore_save_passwords = ["new_password"]` (`core/doctype/user/user.py` 197-199). Bawaan kosong;
    /// dipanggil [`run_init`] dari `DocState::from_loaded` (jadi juga `from_values`, `from_dict`, `new_doc`, dan
    /// setiap dokumen hasil `get_doc` yang dijadikan `DocState`) sejak S7.
    fn init(&self, _st: &mut DocState) {}
    /// `get_permission_log_options(event)` (`core/doctype/permission_log/permission_log.py:make_perm_log` 34-40):
    /// `None` = tidak ada log (kelas tanpa method itu, atau `self._no_perm_log = True`); `Some(opsi)` = panggil
    /// `insert_perm_log(doc, doc_before_save, **opsi)` (`Some(PermLogOptions::default())` untuk method yang
    /// mengembalikan `None`, mis. User Permission). Kerangka M5-D1 c (S1): bawaan `None`; dibaca
    /// `doc_events.rs:make_perm_log` sejak S7.
    fn perm_log_options(&self, _st: &DocState, _ev: Event) -> Option<PermLogOptions> {
        None
    }
    /// `Document.db_insert(ignore_if_duplicate)` (`model/document.py` 2830-2918) yang boleh di-override controller
    /// (mis. `User.db_insert` dengan savepoint `user_username` dan 5 percobaan, `user.py`). Bawaan = jalur Karat
    /// [`crate::db::db_insert_opts`] dengan meta induk. Dipanggil `lifecycle.rs:insert` untuk induk bukan Single
    /// sejak S7 (child tetap `db_insert` dasar, seperti `d.db_insert()` upstream untuk kelas child tanpa override).
    fn db_insert<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ignore_if_duplicate: bool,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move {
            let meta = st.metas.parent.clone();
            crate::db::db_insert_opts(ctx, &mut st.doc, &meta, ignore_if_duplicate).await
        })
    }
}

/// Argumen `insert_perm_log(doc, doc_before_save, for_doctype=None, for_document=None, fields=None)`
/// (`permission_log.py` 43-68) yang dikembalikan `get_permission_log_options` (M5-D1 c; dipakai `perm_log.rs` S7,
/// yang boleh me-re-export tipe ini sebagai `karat_doc::perm_log::PermLogOptions`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermLogOptions {
    /// `for_doctype` (mis. `"DocType"` untuk Custom DocPerm, Custom Field, Property Setter).
    pub for_doctype: Option<&'static str>,
    /// `for_document`: nilai dari dokumen (mis. `self.parent`, `self.dt`, `self.doc_type`).
    pub for_document: Option<String>,
    /// `fields`: `None` = semua field (`get_changes` tanpa batas).
    pub fields: Option<&'static [&'static str]>,
}

/// Status controller satu DocType (ADR 0004 butir 2).
#[derive(Clone)]
pub enum Status {
    /// Setara kelas `Document` dasar untuk semua pemakaian.
    Plain,
    /// Punya implementasi Rust.
    Ported(Arc<dyn DocController>),
    /// Hanya pemakaian internal tertentu.
    Internal(&'static [Use]),
    /// Belum di-port: D-4 (S-DOC-12).
    Unported,
}

impl std::fmt::Debug for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Status::Plain => f.write_str("Plain"),
            Status::Ported(c) => write!(f, "Ported({:?})", c.events()),
            Status::Internal(uses) => write!(f, "Internal({uses:?})"),
            Status::Unported => f.write_str("Unported"),
        }
    }
}

impl Status {
    /// DocType boleh dipakai untuk `use_` tanpa D-4 (pagar status; event per event diperiksa dispatcher).
    pub fn allows(&self, use_: Use) -> bool {
        match self {
            Status::Plain | Status::Ported(_) => true,
            Status::Internal(uses) => uses.contains(&use_),
            Status::Unported => false,
        }
    }
}

/// Registri controller per proses (dibangun `karat-cli`, ADR 0004 butir 1). Status berasal dari kode, bukan
/// heuristik runtime, kecuali aturan `Plain` bawaan (modul `Karat Fixtures`, DocType kustom non-tree).
#[derive(Default, Clone)]
pub struct ControllerRegistry {
    ported: HashMap<String, Arc<dyn DocController>>,
    internal: HashMap<String, &'static [Use]>,
    /// Controller sempit DocType `Internal` ([`ControllerRegistry::internal_with`]); status tetap `Internal`.
    internal_controllers: HashMap<String, Arc<dyn DocController>>,
    plain: HashSet<String>,
    doc_events: HashMap<String, DocEventHandler>,
}

impl std::fmt::Debug for ControllerRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControllerRegistry")
            .field("ported", &self.ported.keys().collect::<Vec<_>>())
            .field("internal", &self.internal)
            .field(
                "internal_controllers",
                &self
                    .internal_controllers
                    .iter()
                    .map(|(dt, c)| (dt.as_str(), c.events()))
                    .collect::<Vec<_>>(),
            )
            .field("plain", &self.plain)
            .field("doc_events", &self.doc_events.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Pemakaian internal `Version` dan `Activity Log` (M1/M2).
const INTERNAL_INSERT: &[Use] = &[Use::InternalInsert];

impl ControllerRegistry {
    /// Tabel status bawaan M3 (ADR 0004 butir 8): `Version`, `Activity Log`, `Deleted Document`, dan `Comment`
    /// berstatus `Internal` untuk insert internal, plus handler `doc_events["*"]` frappe
    /// ([`crate::doc_events::register`]). `Comment` membawa controller sempit untuk feed `Deleted` (K6).
    pub fn builtin() -> Self {
        let mut reg = Self::default();
        // Version: `Internal(InternalInsert, Load)` dengan `onload` sempit (M5 S19, `version.rs:VersionOnload`).
        reg.internal_with(
            "Version",
            crate::version::VERSION_USES,
            Arc::new(crate::version::VersionOnload),
        )
        .internal("Activity Log", INTERNAL_INSERT)
        .internal("Deleted Document", INTERNAL_INSERT);
        // Timeline II (M5 S19): Comment `Ported` penuh (sebelumnya controller sempit `Internal`, K6), Tag dan Tag Link
        // `Plain`.
        crate::comment::register(&mut reg);
        crate::tags::register(&mut reg);
        // Controller File `Ported` (M4-D18, S10).
        reg.port("File", Arc::new(crate::file::FileController));
        crate::doc_events::register(&mut reg);
        crate::notification_settings::register(&mut reg);
        crate::desk_widgets::register(&mut reg);
        // Error Log `Ported` (M4-D18 K-2; M5 S9, M5-D16 a: `validate`, `onload`).
        crate::error_log::register(&mut reg);
        // System Settings `Ported` dan DefaultValue `Plain` (M5 S9, gaps G4).
        crate::system_settings::register(&mut reg);
        // Website Settings `Ported` (M5 S9, gaps G4).
        crate::website_settings::register(&mut reg);
        // List View Settings `Plain`: kelas `ListViewSettings(Document): pass`, manifest tanpa hook/init (W6
        // `listview.py:set_list_settings`) (M4-D18, S9).
        reg.plain("List View Settings");
        // View Log `Plain`: kelas `ViewLog(Document)` tanpa hook/init (manifest), disisipkan `add_viewed` dari
        // `getdoc` (`model/document.py:add_viewed`, `view_log.insert(ignore_permissions=True)`) (M5 S7).
        reg.plain("View Log");
        // Report `Ported` sempit: Report Builder non-standar (K-1, W8 `reportview.py:save_report`/`delete_report`)
        // (M4-D18, S9).
        crate::report::register(&mut reg);
        // Timeline I (M5 S14): Document Follow `Plain`, lalu DocShare, ToDo, Notification Log `Ported`.
        crate::collab::register(&mut reg);
        // Users I (M5 S15): Custom DocPerm `Ported` (`on_update` clear_cache, Permission Log `for_doctype`).
        crate::custom_docperm::register(&mut reg);
        // Customize III (M5 S16): Custom Field, Property Setter, Customize Form `Ported`; DocType Link/Action/State `Plain`.
        crate::custom::register(&mut reg);
        // Jobs III (M5 S11): Scheduled Job Type `Ported`, Scheduled Job Log `Plain`.
        crate::scheduled_job_type::register(&mut reg);
        crate::scheduled_job_log::register(&mut reg);
        // Jobs IV (M5 S20): Route History, Access Log, API Request Log `Plain` (kelas tanpa hook/init, hanya
        // `clear_old_logs` statis), disisipkan `deferred_insert.py:save_to_db`/`insert_record` (S-MISC-04 dihapus).
        reg.plain("Route History")
            .plain("Access Log")
            .plain("API Request Log");
        // Jobs IV (M5 S20): Submission Queue `Ported` (`after_insert`, override `insert`, `unlock_doc`).
        crate::submission_queue::register(&mut reg);
        // Jobs II (M5 S10, S-DESK-05 c): Module Onboarding `Ported` (`on_update`) untuk job `mark_as_completed`.
        crate::module_onboarding::register(&mut reg);
        // Users II (M5 S17): User `Ported` (users.md 2.2), Contact `Ported` sempit, Role, Has Role.
        crate::user::register(&mut reg);
        crate::contact::register(&mut reg);
        crate::role::register(&mut reg);
        crate::has_role::register(&mut reg);
        // Users III (M5 S18): User Permission `Ported` (users.md 2.6).
        crate::user_permission::register(&mut reg);
        // G3-fix-u (G3C-3, K-M5-50): User Group `Ported` (`after_insert`/`on_trash` membuang cache `user_groups`).
        crate::user_group::register(&mut reg);
        reg
    }

    pub fn port(&mut self, doctype: &str, controller: Arc<dyn DocController>) -> &mut Self {
        self.ported.insert(doctype.to_owned(), controller);
        self
    }

    /// Status `Internal(uses)`. Controller sempit yang sudah didaftarkan [`ControllerRegistry::internal_with`] untuk
    /// DocType ini tetap terpasang.
    pub fn internal(&mut self, doctype: &str, uses: &'static [Use]) -> &mut Self {
        self.internal.insert(doctype.to_owned(), uses);
        self
    }

    /// Status `Internal(uses)` dengan controller sempit (ADR 0004 varian D+ butir 1, K6): dispatcher menjalankan
    /// `controller` untuk event yang diklaim `controller.events()`; event inti lain tetap mengikuti manifest (D-4
    /// S-DOC-12 bila hook-nya tidak kosong). Enum [`Status`] tidak berubah: controller disimpan di peta terpisah dan
    /// dibaca lewat [`ControllerRegistry::internal_controller`].
    pub fn internal_with(
        &mut self,
        doctype: &str,
        uses: &'static [Use],
        controller: Arc<dyn DocController>,
    ) -> &mut Self {
        self.internal.insert(doctype.to_owned(), uses);
        self.internal_controllers
            .insert(doctype.to_owned(), controller);
        self
    }

    /// Controller sempit DocType `Internal` (bila didaftarkan lewat [`ControllerRegistry::internal_with`]).
    pub fn internal_controller(&self, doctype: &str) -> Option<Arc<dyn DocController>> {
        self.internal_controllers.get(doctype).cloned()
    }

    /// Promosi eksplisit ke `Plain` (ADR 0004 butir 7).
    pub fn plain(&mut self, doctype: &str) -> &mut Self {
        self.plain.insert(doctype.to_owned());
        self
    }

    /// Handler `doc_events` untuk path bertitik (mis. `frappe.desk.notifications.clear_doctype_notifications`).
    pub fn doc_event(&mut self, path: &str, handler: DocEventHandler) -> &mut Self {
        self.doc_events.insert(path.to_owned(), handler);
        self
    }

    /// Status `meta.name`: `ported`, `internal`, `plain` eksplisit, aturan `Plain` bawaan, lalu `Unported`.
    pub fn status(&self, meta: &DocMeta) -> Status {
        if let Some(c) = self.ported.get(&meta.name) {
            return Status::Ported(c.clone());
        }
        if self.plain.contains(&meta.name)
            || meta.module() == Some("Karat Fixtures")
            // Fixture v4 (M4 U1): controller kosong seperti fixture v1-v3 (S10).
            || meta.module() == Some("Karat Fixtures V4")
            // Fixture v5 (M5 U1, G1E-1 review G1, K-M5-20): ketujuh kelas di
            // `oracle/apps/karat_fixtures/karat_fixtures/karat_fixtures_v5/doctype/*/*.py` hanya `pass`, jadi
            // `frappe/desk/form/load.py:getdoc` -> `doc.run_method("onload")` dan `frappe/model/document.py:insert`
            // tanpa hook controller seperti fixture v1-v4.
            || meta.module() == Some("Karat Fixtures V5")
            || (meta.custom() && !meta.truthy("is_tree"))
        {
            return Status::Plain;
        }
        if let Some(uses) = self.internal.get(&meta.name) {
            return Status::Internal(uses);
        }
        Status::Unported
    }

    pub fn doc_event_handler(&self, path: &str) -> Option<DocEventHandler> {
        self.doc_events.get(path).copied()
    }

    /// DocType `Ported` beserta event yang diklaim controller-nya (uji manifest).
    pub fn ported_events(&self) -> Vec<(&str, &'static [Event])> {
        let mut out: Vec<_> = self
            .ported
            .iter()
            .map(|(dt, c)| (dt.as_str(), c.events()))
            .collect();
        out.sort_by_key(|(dt, _)| *dt);
        out
    }

    /// DocType `Internal` (uji manifest).
    pub fn internal_doctypes(&self) -> Vec<&str> {
        let mut out: Vec<_> = self.internal.keys().map(String::as_str).collect();
        out.sort_unstable();
        out
    }
}

/// Satu DocType inti di manifest controller (ADR 0004 butir 3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoreController {
    pub module: String,
    /// Path modul controller relatif akar app (`frappe/core/doctype/.../x.py`).
    pub path: String,
    /// Kelas `doctype.replace(" ", "").replace("-", "")` ditemukan di modul.
    pub class_found: bool,
    /// Kelas dasar apa adanya (`ast.unparse`).
    pub bases: Vec<String>,
    /// Hook lifecycle yang badannya tidak kosong (nama [`Event::as_str`]).
    pub hooks: Vec<String>,
    /// Override method dasar `Document` (`db_insert`, `load_from_db`, ...).
    pub overrides: Vec<String>,
    /// Method kelas berdekorator `frappe.whitelist`.
    pub whitelisted: Vec<String>,
    /// Fungsi modul (`has_permission`, `get_permission_query_conditions`, `on_doctype_update`, ...).
    pub module_functions: Vec<String>,
    /// Kelas mendefinisikan `get_permission_log_options` (`permission_log.make_perm_log` aktif).
    pub perm_log: bool,
    pub istable: bool,
    pub issingle: bool,
    pub is_virtual: bool,
    /// `__init__`/`__setup__` kelas yang badannya tidak trivial (bukan hanya `pass`, docstring, atau
    /// `super().__init__(*args, **kwargs)`). `__setup__` dipanggil `Document.init_from_dict` dan `load_from_db`
    /// (`model/document.py:477`, `:545`) di setiap dokumen, jadi logikanya berjalan di luar event mana pun.
    pub init: Vec<String>,
    /// Atribut kelas di luar blok `if TYPE_CHECKING:`: nama -> `ast.unparse(nilai)` (string JSON), mis.
    /// `"no_feed_on_delete": "True"`.
    pub class_attrs: BTreeMap<String, Json>,
    /// Method berdekorator `property` (juga `cached_property`).
    pub properties: Vec<String>,
    /// `sha256(ast.dump(fn))[:16]` per fungsi, kunci `"<jenis>:<nama>"`: `hook:`, `override:`, `whitelisted:`,
    /// `init:`, `method:` (method kelas lain), `module:` (semua fungsi tingkat modul). Format `ast.dump` bergantung
    /// versi Python pembangkit (kunci `generator` manifest).
    pub fingerprints: BTreeMap<String, String>,
}

impl CoreController {
    /// Event `ev` menjalankan logika controller: hook tidak kosong, kelas dasar selain `Document` (hook kelas
    /// dasar tidak dipindai, jadi fail-closed), atau `init` tidak kosong (ADR 0004 varian D+: logika
    /// `__init__`/`__setup__` dianggap hook di semua event sampai di-port).
    pub fn has_hook(&self, ev: Event) -> bool {
        !self.init.is_empty()
            || self.bases.iter().any(|b| b != "Document")
            || self.hooks.iter().any(|h| h == ev.as_str())
    }

    /// Atribut kelas `no_feed_on_delete = True` (`model/delete_doc.py:insert_feed`, `getattr(doc,
    /// "no_feed_on_delete", False)`).
    pub fn no_feed_on_delete(&self) -> bool {
        self.class_attrs
            .get("no_feed_on_delete")
            .and_then(Json::as_str)
            == Some("True")
    }
}

/// Manifest controller inti frappe pada tag yang dipatok.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoreManifest {
    /// Tag upstream (`v16.63.1`).
    pub upstream: String,
    pub doctypes: HashMap<String, CoreController>,
}

impl CoreManifest {
    pub fn get(&self, doctype: &str) -> Option<&CoreController> {
        self.doctypes.get(doctype)
    }
}

/// Isi `data/core_controllers.v16.63.1.json` (dibangkitkan `oracle/scripts/gen_core_controllers.py`).
pub const CORE_MANIFEST_JSON: &str = include_str!("../data/core_controllers.v16.63.1.json");

fn str_list(v: Option<&Json>) -> Result<Vec<String>, String> {
    match v {
        None => Ok(Vec::new()),
        Some(Json::Array(items)) => items
            .iter()
            .map(|i| {
                i.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("bukan string: {i}"))
            })
            .collect(),
        Some(other) => Err(format!("bukan list: {other}")),
    }
}

fn flag(v: Option<&Json>) -> bool {
    match v {
        Some(Json::Bool(b)) => *b,
        Some(Json::Number(n)) => n.as_i64().is_some_and(|i| i != 0),
        _ => false,
    }
}

/// Peta string -> string (`fingerprints`).
fn str_map(v: Option<&Json>) -> Result<BTreeMap<String, String>, String> {
    match v {
        None => Ok(BTreeMap::new()),
        Some(Json::Object(items)) => items
            .iter()
            .map(|(k, i)| {
                i.as_str()
                    .map(|s| (k.clone(), s.to_owned()))
                    .ok_or_else(|| format!("{k}: bukan string: {i}"))
            })
            .collect(),
        Some(other) => Err(format!("bukan objek: {other}")),
    }
}

/// Peta nama -> nilai JSON (`class_attrs`).
fn json_map(v: Option<&Json>) -> Result<BTreeMap<String, Json>, String> {
    match v {
        None => Ok(BTreeMap::new()),
        Some(Json::Object(items)) => {
            Ok(items.iter().map(|(k, i)| (k.clone(), i.clone())).collect())
        }
        Some(other) => Err(format!("bukan objek: {other}")),
    }
}

/// Parse manifest controller inti (format `gen_core_controllers.py`).
pub fn parse_core_manifest(raw: &str) -> Result<CoreManifest, String> {
    let root: Json = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let upstream = root
        .get("upstream")
        .and_then(Json::as_str)
        .ok_or("manifest tanpa `upstream`")?
        .to_owned();
    let Some(Json::Object(dts)) = root.get("doctypes") else {
        return Err("manifest tanpa `doctypes`".into());
    };
    let mut doctypes = HashMap::with_capacity(dts.len());
    for (name, e) in dts {
        let text = |k: &str| {
            e.get(k)
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let entry = CoreController {
            module: text("module"),
            path: text("path"),
            class_found: flag(e.get("class_found")),
            bases: str_list(e.get("bases")).map_err(|m| format!("{name}.bases: {m}"))?,
            hooks: str_list(e.get("hooks")).map_err(|m| format!("{name}.hooks: {m}"))?,
            overrides: str_list(e.get("overrides"))
                .map_err(|m| format!("{name}.overrides: {m}"))?,
            whitelisted: str_list(e.get("whitelisted"))
                .map_err(|m| format!("{name}.whitelisted: {m}"))?,
            module_functions: str_list(e.get("module_functions"))
                .map_err(|m| format!("{name}.module_functions: {m}"))?,
            perm_log: flag(e.get("perm_log")),
            istable: flag(e.get("istable")),
            issingle: flag(e.get("issingle")),
            is_virtual: flag(e.get("is_virtual")),
            init: str_list(e.get("init")).map_err(|m| format!("{name}.init: {m}"))?,
            class_attrs: json_map(e.get("class_attrs"))
                .map_err(|m| format!("{name}.class_attrs: {m}"))?,
            properties: str_list(e.get("properties"))
                .map_err(|m| format!("{name}.properties: {m}"))?,
            fingerprints: str_map(e.get("fingerprints"))
                .map_err(|m| format!("{name}.fingerprints: {m}"))?,
        };
        for h in &entry.hooks {
            if Event::from_name(h).is_none() {
                return Err(format!("{name}: hook tidak dikenal {h}"));
            }
        }
        doctypes.insert(name.clone(), entry);
    }
    Ok(CoreManifest { upstream, doctypes })
}

static CORE_MANIFEST: OnceLock<Result<CoreManifest, String>> = OnceLock::new();

/// Manifest controller inti (di-parse sekali per proses).
pub fn core_manifest() -> FrappeResult<&'static CoreManifest> {
    CORE_MANIFEST
        .get_or_init(|| parse_core_manifest(CORE_MANIFEST_JSON))
        .as_ref()
        .map_err(|e| karat_core::FrappeError::internal(format!("manifest controller inti: {e}")))
}

/// Event `ev` DocType inti `doctype` menjalankan logika controller Python. DocType yang tidak ada di manifest
/// (bukan DocType inti frappe) dianggap punya hook (fail-closed, ADR 0004 butir 5).
pub fn core_hook(doctype: &str, ev: Event) -> FrappeResult<bool> {
    Ok(core_manifest()?.get(doctype).is_none_or(|c| c.has_hook(ev)))
}

/// `getattr(doc, "no_feed_on_delete", False)` (`model/delete_doc.py:insert_feed` 595–614) untuk DocType inti
/// `doctype`: benar bila kelas controllernya menetapkan `no_feed_on_delete = True` (Deleted Document, Data Import
/// Log, Comment, File, DocShare, Communication). DocType tanpa entri manifest (karat_fixtures, kustom) memakai
/// kelas tanpa atribut itu, jadi salah.
pub fn no_feed_on_delete(doctype: &str) -> FrappeResult<bool> {
    Ok(core_manifest()?
        .get(doctype)
        .is_some_and(CoreController::no_feed_on_delete))
}

static REGISTRY: OnceLock<ControllerRegistry> = OnceLock::new();

/// Pasang registri proses ini (`karat-cli`, sekali saat start). Gagal (registri dikembalikan) bila sudah terpasang
/// atau [`registry`] sudah dibaca.
pub fn install(reg: ControllerRegistry) -> Result<(), Box<ControllerRegistry>> {
    REGISTRY.set(reg).map_err(Box::new)
}

/// Registri terpasang, atau [`ControllerRegistry::builtin`] bila belum ada yang dipasang (uji, alat).
pub fn registry() -> &'static ControllerRegistry {
    REGISTRY.get_or_init(ControllerRegistry::builtin)
}

/// Kelas controller Rust DocType ini: controller `Ported`, atau controller sempit `Internal`
/// ([`ControllerRegistry::internal_with`]). Padanan `get_controller(doctype)` untuk method kelas di luar event
/// (`__setup__`, `db_insert`, `get_permission_log_options`); `None` = kelas `Document` dasar (atau belum di-port, yang
/// dipagari per event oleh dispatcher).
pub fn controller_of(meta: &DocMeta) -> Option<Arc<dyn DocController>> {
    let reg = registry();
    match reg.status(meta) {
        Status::Ported(c) => Some(c),
        Status::Internal(_) => reg.internal_controller(&meta.name),
        Status::Plain | Status::Unported => None,
    }
}

/// `self.__setup__()` (`model/document.py:Document.init_from_dict` 477, `load_from_db` 545) untuk `DocState` yang
/// baru dibangun: [`DocController::init`] kelas controller (M5-D1 c, S7).
pub fn run_init(st: &mut DocState) {
    if let Some(c) = controller_of(&st.metas.parent) {
        c.init(st);
    }
}

/// `hasattr(frappe.get_meta_module(doctype), function)` untuk fungsi tingkat modul controller yang dipanggil kode
/// Desk (mis. `get_timeline_data` di `desk/notifications.py:_get_linked_document_counts`): manifest controller inti
/// (`module_functions`) mencatat fungsi itu -> D-4 (logika Python belum di-port); DocType tanpa entri manifest
/// (karat_fixtures, kustom) tidak punya modul ber-fungsi itu. `Ok(())` = fungsi tidak ada.
pub fn check_module_function(doctype: &str, function: &str) -> FrappeResult<()> {
    if core_manifest()?
        .get(doctype)
        .is_some_and(|c| c.module_functions.iter().any(|f| f == function))
    {
        // STUB S-DOC-12: fungsi modul controller Python (`get_timeline_data`, ...) belum di-port.
        return Err(karat_core::FrappeError::not_implemented(format!(
            "fungsi modul {doctype}.{function}"
        )));
    }
    Ok(())
}

/// Controller DocType ini setara `Document` dasar untuk pemakaian `use_`.
pub fn is_plain(meta: &DocMeta, use_: Use) -> bool {
    registry().status(meta).allows(use_)
}

/// `get_controller(doctype)` (`model/document.py:import_controller`) untuk nama DocType persis seperti yang diminta
/// klien, setelah meta-nya ditemukan (`frappe.db.get_value("DocType", doctype, ...)` memakai kolasi MariaDB, jadi
/// beda huruf atau spasi di akhir tetap cocok). Untuk DocType non-kustom, upstream memuat modul
/// `<app>.<module>.doctype.<scrub(doctype)>` lalu kelas `doctype.replace(" ", "").replace("-", "")`; nama yang
/// berbeda dari nama kanonis gagal di salah satunya (temuan review DOC-2):
///
/// - `scrub` berbeda (mis. spasi di akhir): `ImportError` `load_doctype_module`, `Module import failed for ...` +
///   `Error: No module named '<paket>'`.
/// - `scrub` sama (beda huruf): kelas tidak ada -> `ImportError(doctype)`.
///
/// DocType kustom memakai `Document` tanpa import dan nama apa adanya (D-4, STUB S-DOC-12: perilakunya bergantung
/// pada nama yang diminta di setiap pemakaian `doc.doctype` berikutnya, tidak direkam karena oracle tidak punya
/// DocType kustom dan membuatnya butuh DDL).
pub async fn check_requested_name(
    ctx: &mut karat_core::Ctx,
    requested: &str,
    meta: &DocMeta,
) -> karat_core::FrappeResult<()> {
    use karat_core::{ExcType, FrappeError};
    use karat_meta::modules::{doctype_package, scrub};
    if requested == meta.name {
        return Ok(());
    }
    if meta.custom() {
        // STUB S-DOC-12: DocType kustom diminta dengan nama beda huruf/spasi (upstream memakai nama itu apa adanya).
        return Err(FrappeError::not_implemented(format!(
            "DocType kustom {} diminta sebagai {requested:?}",
            meta.name
        )));
    }
    if scrub(requested) != scrub(&meta.name) {
        let module = meta.module().unwrap_or("Core").to_owned();
        let Some(package) = doctype_package(ctx, &module, requested).await? else {
            return Err(FrappeError::not_implemented(format!(
                "modul DocType {requested:?} di luar pipeline request"
            )));
        };
        return Err(FrappeError::new(
            ExcType::ImportError,
            format!(
                "Module import failed for {requested}, the DocType you're trying to open might be deleted.\nError: No module named '{package}'"
            ),
        ));
    }
    let classname = |d: &str| d.replace([' ', '-'], "");
    if classname(requested) != classname(&meta.name) {
        return Err(FrappeError::new(ExcType::ImportError, requested));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::Value;

    fn meta(name: &str, module: &str, custom: bool, tree: bool) -> DocMeta {
        let mut m = DocMeta::new(name);
        m.attrs.insert("module".into(), Value::from(module));
        m.attrs
            .insert("custom".into(), Value::Int(i64::from(custom)));
        m.attrs
            .insert("is_tree".into(), Value::Int(i64::from(tree)));
        m
    }

    #[test]
    fn event_nama_upstream_bolak_balik() {
        let mut seen = HashSet::new();
        for ev in Event::ALL {
            assert!(seen.insert(ev.as_str()), "nama ganda {}", ev.as_str());
            assert_eq!(Event::from_name(ev.as_str()), Some(ev));
        }
        assert_eq!(
            Event::BeforeUpdateAfterSubmit.as_str(),
            "before_update_after_submit"
        );
        assert_eq!(Event::Onload.as_str(), "onload");
        assert_eq!(Event::from_name("_validate"), None);
    }

    /// Status bawaan: aturan `is_plain` M1/M2, ditambah `Deleted Document` dan `Comment` `Internal` (M3-D2).
    #[test]
    fn status_bawaan_sama_dengan_m2() {
        let reg = ControllerRegistry::builtin();
        let fixture = meta("KT Simple", "Karat Fixtures", false, false);
        let custom = meta("Custom X", "Custom", true, false);
        let custom_tree = meta("Custom Tree", "Custom", true, true);
        let version = meta("Version", "Core", false, false);
        let activity = meta("Activity Log", "Core", false, false);
        // User `Ported` sejak M5 S17; contoh DocType inti yang belum di-port: Address (U4 a, M6/M7).
        let user = meta("Address", "Contacts", false, false);
        let all = [
            Use::Load,
            Use::Save,
            Use::InternalInsert,
            Use::Submit,
            Use::Cancel,
            Use::Delete,
        ];
        for u in all {
            assert!(reg.status(&fixture).allows(u));
            assert!(reg.status(&custom).allows(u));
            assert!(!reg.status(&custom_tree).allows(u));
            assert!(!reg.status(&user).allows(u));
            assert_eq!(
                reg.status(&version).allows(u),
                matches!(u, Use::InternalInsert | Use::Load)
            );
            assert_eq!(reg.status(&activity).allows(u), u == Use::InternalInsert);
        }
        for dt in ["Deleted Document"] {
            let m = meta(dt, "Core", false, false);
            for u in all {
                assert_eq!(reg.status(&m).allows(u), u == Use::InternalInsert, "{dt}");
            }
        }
        // M5 S19: Comment `Ported` (dulu `Internal` dengan controller sempit K6).
        let comment = meta("Comment", "Core", false, false);
        assert!(matches!(reg.status(&comment), Status::Ported(_)));
        let core: Vec<&str> = reg
            .internal_doctypes()
            .into_iter()
            .filter(|d| !crate::desk_widgets::DOCTYPES.contains(d))
            // Error Log `Internal` (K-2, S9 M4) diuji di `error_log.rs` dan `tests/core_controllers.rs`.
            .filter(|d| *d != crate::error_log::DOCTYPE)
            .collect();
        assert_eq!(core, vec!["Activity Log", "Deleted Document", "Version"]);
        assert!(matches!(reg.status(&user), Status::Unported));
        assert!(matches!(reg.status(&fixture), Status::Plain));
        // M5 S19: Version membawa controller sempit `onload`; DocType Internal lain tidak.
        let version_c = reg
            .internal_controller("Version")
            .expect("controller Version");
        assert_eq!(version_c.events(), &[Event::Onload]);
        for dt in ["Activity Log", "Deleted Document", "Comment", "KT Simple"] {
            assert!(reg.internal_controller(dt).is_none(), "{dt}");
        }
        assert!(is_plain(&fixture, Use::Save));
        assert!(!is_plain(&version, Use::Save));
        assert!(is_plain(&version, Use::InternalInsert));
    }

    /// K-G2-1 (G2): modul fixture v4 `Karat Fixtures V4` (M4 U1, controller kosong) `Plain` seperti `Karat Fixtures`,
    /// sehingga `getdoc` KT Attach/KT Restricted tidak jatuh ke D-4 S-DOC-12; nama modul lain yang mirip tetap
    /// `Unported`.
    #[test]
    fn status_modul_fixture_v4_plain() {
        let reg = ControllerRegistry::builtin();
        for dt in ["KT Attach", "KT Restricted", "KT Sub Hash"] {
            let m = meta(dt, "Karat Fixtures V4", false, false);
            assert!(matches!(reg.status(&m), Status::Plain), "{dt}");
            assert!(is_plain(&m, Use::Save), "{dt}");
        }
        for module in [
            "Karat Fixtures V6",
            "karat fixtures v4",
            "Karat Fixtures V4 ",
        ] {
            let m = meta("KT Lain", module, false, false);
            assert!(matches!(reg.status(&m), Status::Unported), "{module}");
        }
    }

    /// G1E-1 (review G1, K-M5-20): ketujuh DocType fixture v5 (modul `Karat Fixtures V5`, M5 U1, controller `pass`)
    /// `Plain` seperti v1-v4, sehingga `getdoc` dan insert tidak jatuh ke D-4 S-DOC-12; nama modul yang mirip (beda
    /// huruf besar, spasi, nomor versi) tetap `Unported`.
    #[test]
    fn status_modul_fixture_v5_plain() {
        let reg = ControllerRegistry::builtin();
        for dt in [
            "KT Customize",
            "KT Customize Row",
            "KT Customized",
            "KT Customized Row",
            "KT Perm Target",
            "KT Timeline",
            "KT Queued Submit",
        ] {
            let m = meta(dt, "Karat Fixtures V5", false, false);
            assert!(matches!(reg.status(&m), Status::Plain), "{dt}");
            for u in [Use::Load, Use::Save, Use::Submit, Use::Cancel, Use::Delete] {
                assert!(is_plain(&m, u), "{dt} {u:?}");
            }
        }
        for module in [
            "Karat Fixtures V6",
            "karat fixtures v5",
            "Karat Fixtures V5 ",
            " Karat Fixtures V5",
            "Karat Fixtures  V5",
            "Karat Fixtures V50",
            "Karat Fixtures",
        ] {
            let m = meta("KT Lain V5", module, false, false);
            let st = reg.status(&m);
            if module == "Karat Fixtures" {
                // Kontrol: modul v1-v3 memang Plain.
                assert!(matches!(st, Status::Plain), "{module}");
            } else {
                assert!(matches!(st, Status::Unported), "{module:?}");
            }
        }
        // Tree di modul V5 tetap mengikuti aturan modul (bukan aturan custom non-tree): Plain.
        let tree = meta("KT Tree V5", "Karat Fixtures V5", false, true);
        assert!(matches!(reg.status(&tree), Status::Plain));
    }

    /// Varian D+: `init` tidak kosong membuat semua event ber-hook; kelas dasar selain `Document` juga;
    /// `no_feed_on_delete` hanya untuk nilai `True`.
    #[test]
    fn has_hook_init_dan_no_feed_on_delete() {
        let plain = CoreController {
            bases: vec!["Document".into()],
            hooks: vec!["validate".into()],
            ..CoreController::default()
        };
        assert!(plain.has_hook(Event::Validate));
        assert!(!plain.has_hook(Event::OnTrash));
        let with_init = CoreController {
            init: vec!["__setup__".into()],
            ..plain.clone()
        };
        for ev in Event::ALL {
            assert!(with_init.has_hook(ev), "{ev:?}");
        }
        let nested = CoreController {
            bases: vec!["NestedSet".into()],
            ..CoreController::default()
        };
        assert!(nested.has_hook(Event::OnTrash));
        let mut attrs = plain.clone();
        assert!(!attrs.no_feed_on_delete());
        attrs
            .class_attrs
            .insert("no_feed_on_delete".into(), Json::from("False"));
        assert!(!attrs.no_feed_on_delete());
        attrs
            .class_attrs
            .insert("no_feed_on_delete".into(), Json::from("True"));
        assert!(attrs.no_feed_on_delete());
    }

    #[test]
    fn parse_kunci_d_plus() {
        let raw = r#"{"upstream": "v16.63.1", "doctypes": {
            "X": {"module": "Core", "path": "x.py", "bases": ["Document"], "hooks": ["validate"],
                  "init": ["__init__"], "class_attrs": {"no_feed_on_delete": "True"},
                  "properties": ["p"], "fingerprints": {"hook:validate": "0123456789abcdef"}},
            "Y": {"module": "Core", "path": "y.py"}}}"#;
        let m = parse_core_manifest(raw).expect("parse");
        let x = m.get("X").expect("X");
        assert_eq!(x.init, vec!["__init__"]);
        assert!(x.no_feed_on_delete());
        assert_eq!(x.properties, vec!["p"]);
        assert_eq!(
            x.fingerprints.get("hook:validate").map(String::as_str),
            Some("0123456789abcdef")
        );
        let y = m.get("Y").expect("Y");
        assert!(y.init.is_empty() && y.class_attrs.is_empty() && y.fingerprints.is_empty());
        let bad = r#"{"upstream": "v", "doctypes": {"X": {"fingerprints": {"hook:validate": 1}}}}"#;
        assert!(parse_core_manifest(bad).is_err());
        let bad = r#"{"upstream": "v", "doctypes": {"X": {"class_attrs": []}}}"#;
        assert!(parse_core_manifest(bad).is_err());
    }

    struct Noop;

    impl DocController for Noop {
        fn events(&self) -> &'static [Event] {
            &[Event::Validate]
        }

        fn run<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            _st: &'a mut DocState,
            _ev: Event,
        ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
            Box::pin(async { Ok(None) })
        }
    }

    fn handler<'a>(
        _ctx: &'a mut Ctx,
        _st: &'a mut DocState,
        _ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async { Ok(None) })
    }

    #[test]
    fn promosi_eksplisit_mengalahkan_aturan_bawaan() {
        let mut reg = ControllerRegistry::builtin();
        reg.port("User", Arc::new(Noop))
            .plain("ToDo")
            // Comment `Ported` sejak M5 S19: contoh `Internal` diganti Deleted Document.
            .internal("Deleted Document", &[Use::InternalInsert, Use::Delete])
            .doc_event("frappe.x.y", handler);
        let user = meta("User", "Core", false, false);
        let todo = meta("ToDo", "Desk", false, false);
        let comment = meta("Deleted Document", "Core", false, false);
        assert!(matches!(reg.status(&user), Status::Ported(_)));
        assert!(reg.status(&todo).allows(Use::Delete));
        assert!(reg.status(&comment).allows(Use::Delete));
        assert!(!reg.status(&comment).allows(Use::Save));
        assert!(reg.doc_event_handler("frappe.x.y").is_some());
        assert!(reg.doc_event_handler("frappe.x.z").is_none());
        assert_eq!(format!("{:?}", reg.status(&user)), "Ported([Validate])");
    }
}
