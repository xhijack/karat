//! `Ctx`: pengganti `frappe.local` per request (SPEC "Tipe inti"). Selalu dioper eksplisit; tidak ada state
//! global per request.

use crate::after_commit::AfterCommitFlush;
use crate::clock::Clock;
use crate::cookies::CookieManager;
use crate::error::{ExcType, FrappeError, FrappeResult};
use crate::jobs::{EnqueueRequest, JobId, JobInfo, JobQueue};
use crate::messages::{Message, MsgPrint};
use crate::request::RequestHead;
use crate::settings::SingleDoc;
use crate::site::Site;
use crate::tx::Tx;
use serde_json::{Map, Value as Json};
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::Arc;
use time::PrimitiveDateTime;

/// User tamu (`frappe.session.user` sebelum login).
pub const GUEST: &str = "Guest";

/// `frappe.local.flags` yang dibaca lapisan HTTP.
#[derive(Debug, Clone, Default)]
pub struct RequestFlags {
    /// `frappe.local.flags.commit`: commit walau method aman (`app.py:sync_database`).
    pub commit: bool,
    /// `flags.disable_traceback`: tanpa `exception`/`exc` di body error (CSRF).
    pub disable_traceback: bool,
    /// `flags.mute_messages`: `msgprint` tidak menulis `message_log`.
    pub mute_messages: bool,
    /// `flags.error_message` -> `_error_message` di respons.
    pub error_message: Option<String>,
    /// `flags.read_only` (maintenance mode).
    pub read_only: bool,
}

/// Wadah state per request bertipe untuk crate fitur (mis. objek sesi `karat-auth`), kunci = tipe.
#[derive(Default)]
pub struct RequestExt {
    map: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
}

impl std::fmt::Debug for RequestExt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RequestExt")
            .field("len", &self.map.len())
            .finish()
    }
}

impl RequestExt {
    pub fn insert<T: Any + Send + Sync>(&mut self, value: T) -> Option<T> {
        self.map
            .insert(TypeId::of::<T>(), Box::new(value))
            .and_then(|old| old.downcast::<T>().ok().map(|b| *b))
    }

    pub fn get<T: Any + Send + Sync>(&self) -> Option<&T> {
        self.map
            .get(&TypeId::of::<T>())
            .and_then(|b| b.downcast_ref::<T>())
    }

    pub fn get_mut<T: Any + Send + Sync>(&mut self) -> Option<&mut T> {
        self.map
            .get_mut(&TypeId::of::<T>())
            .and_then(|b| b.downcast_mut::<T>())
    }

    pub fn remove<T: Any + Send + Sync>(&mut self) -> Option<T> {
        self.map
            .remove(&TypeId::of::<T>())
            .and_then(|b| b.downcast::<T>().ok().map(|b| *b))
    }
}

#[derive(Debug)]
pub struct Ctx {
    pub site: Arc<Site>,
    /// `frappe.request`.
    pub request: RequestHead,
    /// `frappe.local.form_dict`: argumen request (`app.py:make_form_dict`), urutan sisip.
    pub form_dict: Map<String, Json>,
    /// `frappe.session.user`. `"Guest"` sampai lapisan sesi mengisinya.
    pub user: String,
    /// `User.user_type` milik `user` (`"System User"`, `"Website User"`), diisi lapisan sesi.
    pub user_type: Option<String>,
    /// `frappe.local.lang`: `conf.lang or "en"`, lalu `HTTPRequest.set_lang`.
    pub lang: String,
    /// `frappe.local.request_ip`.
    pub request_ip: Option<String>,
    /// Transaksi request (lazy).
    pub db: Tx,
    pub clock: Arc<dyn Clock>,
    /// System Settings (cache per site).
    pub system_settings: Arc<SingleDoc>,
    /// `frappe.local.message_log`.
    pub message_log: Vec<Message>,
    /// `frappe.local.error_log` (`frappe.errprint`) -> `exc`.
    pub error_log: Vec<String>,
    /// `frappe.local.debug_log` -> `_debug_messages`.
    pub debug_log: Vec<String>,
    /// `frappe.local.response`. Dimulai `{"docs": []}`; `docs` kosong dibuang saat respons dibangun. Key lain
    /// (`docinfo`, `_link_titles`, `session_expired`, `home_page`, ...) muncul top-level dalam urutan sisip.
    pub response: Map<String, Json>,
    /// `frappe.response.http_status_code`: status respons sukses selain 200.
    pub http_status_code: Option<u16>,
    /// `frappe.local.response_headers`: header tambahan (mis. `Cache-Control` milik `@http_cache`).
    pub response_headers: http::HeaderMap,
    pub flags: RequestFlags,
    /// `frappe.local.cookie_manager`: di-flush saat respons dibangun, juga untuk respons error.
    pub cookies: CookieManager,
    /// State per request milik crate lain.
    pub ext: RequestExt,
}

impl Ctx {
    pub fn new(
        site: Arc<Site>,
        request: RequestHead,
        clock: Arc<dyn Clock>,
        system_settings: Arc<SingleDoc>,
    ) -> Self {
        let lang = site
            .config
            .str("lang")
            .filter(|s| !s.is_empty())
            .unwrap_or("en")
            .to_owned();
        let db = Tx::new(site.pool.clone());
        let mut response = Map::new();
        response.insert("docs".into(), Json::Array(Vec::new()));
        Self {
            site,
            request,
            form_dict: Map::new(),
            user: GUEST.to_owned(),
            user_type: None,
            lang,
            request_ip: None,
            db,
            clock,
            system_settings,
            message_log: Vec::new(),
            error_log: Vec::new(),
            debug_log: Vec::new(),
            response,
            http_status_code: None,
            response_headers: http::HeaderMap::new(),
            flags: RequestFlags::default(),
            cookies: CookieManager::default(),
            ext: RequestExt::default(),
        }
    }

    pub fn is_guest(&self) -> bool {
        self.user == GUEST
    }

    /// Set user sesi (dipanggil lapisan sesi setelah resume/login).
    pub fn set_user(&mut self, user: impl Into<String>, user_type: Option<String>) {
        self.user = user.into();
        self.user_type = user_type;
    }

    /// `frappe.permissions.is_system_user()`: `User.user_type == "System User"`.
    pub fn is_system_user(&self) -> bool {
        self.user_type.as_deref() == Some("System User")
    }

    /// `frappe.utils.now_datetime()`: waktu naive di zona System Settings (D-2).
    pub fn now(&self) -> FrappeResult<PrimitiveDateTime> {
        let tz = self.system_settings.time_zone();
        crate::clock::utc_to_zone(self.clock.now_utc(), tz).map_err(|e| match e {
            crate::clock::TzError::UnknownZone(_) => {
                FrappeError::new(ExcType::ZoneInfoNotFoundError, e.to_string())
            }
            other => FrappeError::internal(other),
        })
    }

    /// `frappe.msgprint(...)`. Dengan `raise`, mengembalikan `Err` berisi exception yang dilempar.
    pub fn msgprint(&mut self, m: MsgPrint) -> FrappeResult<()> {
        let raise = m.raise_exception();
        let text = m.message_text();
        if self.flags.mute_messages {
            return match raise {
                Some(exc) => Err(FrappeError::new(exc, text)),
                None => Ok(()),
            };
        }
        let msg = m.build();
        let exc_id = msg.exc_id.clone();
        self.message_log.push(msg);
        match raise {
            Some(exc) => Err(FrappeError {
                exc,
                message: text,
                exc_id,
                status_override: None,
                pending_message: None,
                doctype: None,
                uncaught: false,
            }),
            None => Ok(()),
        }
    }

    /// `frappe.throw(msg, exc)`: pesan merah ke `message_log`, lalu exception. Pakai
    /// `return Err(ctx.throw(...))`.
    pub fn throw(&mut self, exc: ExcType, msg: impl Into<String>) -> FrappeError {
        self.throw_with(MsgPrint::new(msg).raise(exc).indicator("red"))
    }

    /// `frappe.throw` dengan opsi lain (title, as_list, ...). `exc` diambil dari `MsgPrint::raise`
    /// (default `ValidationError`).
    pub fn throw_with(&mut self, m: MsgPrint) -> FrappeError {
        let m = if m.raise_exception().is_none() {
            m.raise(ExcType::ValidationError)
        } else {
            m
        };
        match self.msgprint(m) {
            Err(e) => e,
            Ok(()) => FrappeError::new(ExcType::ValidationError, ""),
        }
    }

    /// D-4: `NotImplementedError` 501 `Karat M1: <fitur>` lewat `throw`.
    pub fn not_implemented(&mut self, feature: impl std::fmt::Display) -> FrappeError {
        self.throw(ExcType::NotImplementedError, format!("Karat M1: {feature}"))
    }

    /// `frappe.throw_permission_error()`.
    pub fn permission_error(&mut self) -> FrappeError {
        self.throw(ExcType::PermissionError, "Not permitted")
    }

    /// `frappe.clear_messages()`.
    pub fn clear_messages(&mut self) {
        self.message_log.clear();
    }

    /// `frappe.clear_last_message()`.
    pub fn clear_last_message(&mut self) {
        self.message_log.pop();
    }

    /// `frappe.response[key] = value`.
    pub fn set_response(&mut self, key: impl Into<String>, value: Json) {
        self.response.insert(key.into(), value);
    }

    /// Jalankan item after-commit yang sudah siap tepat setelah commit tengah handler (M4-D10;
    /// `database.py:Database.commit` 1224-1243 menjalankan `after_commit` di setiap commit). Dipanggil sesudah
    /// `self.db.commit_and_chain()` (S9 `delete_bulk`). Penjalannya [`AfterCommitFlush`] di `self.ext` yang dipasang
    /// pipeline `karat-http`; tanpa itu (uji, `Ctx` di luar pipeline) no-op. Bawaan gelombang 1 juga no-op: item siap
    /// tetap dijalankan runner di akhir request (perilaku M3). Kegagalan dicatat penjalannya, tidak dilempar.
    pub async fn flush_after_commit(&mut self) {
        let flusher = self.ext.get::<Arc<dyn AfterCommitFlush>>().cloned();
        if let Some(f) = flusher {
            f.flush(self).await;
        }
    }

    /// `frappe.enqueue(...)` (`utils/background_jobs.py:enqueue` 42-176, M5-D1 a): diteruskan ke [`JobQueue`] di
    /// `self.ext` (dipasang komposisi `karat-http`/`karat-cli`; badan langkah 1-13 milik penyedia antrean S5/S10).
    /// Tanpa antrean terpasang: galat komposisi [`crate::jobs::queue_missing`] (tidak pernah fail-open).
    pub async fn enqueue(&mut self, req: EnqueueRequest) -> FrappeResult<Option<JobId>> {
        let queue = self.ext.get::<Arc<dyn JobQueue>>().cloned();
        match queue {
            Some(q) => q.enqueue(self, req).await,
            None => Err(crate::jobs::queue_missing(&req.method)),
        }
    }

    /// `frappe.local.job`: info job bila `Ctx` ini dibangun pelaksana job (`execute_job`), selain itu `None`.
    pub fn job(&self) -> Option<&JobInfo> {
        self.ext.get::<JobInfo>()
    }

    /// Masukkan pesan tertunda milik error yang dibuat tanpa `Ctx` ([`FrappeError::throw`]).
    pub fn absorb_pending_message(&mut self, err: &mut FrappeError) {
        if let Some(msg) = err.pending_message.take()
            && !self.flags.mute_messages
        {
            self.message_log.push(*msg);
        }
    }
}
