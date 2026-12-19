//! Kelas exception Frappe dan pemetaannya ke status HTTP (FR-API-5).
//!
//! Port `frappe/exceptions.py`: setiap kelas punya nama (`exc_type` di body error), modul (untuk baris
//! `exception`), induk, dan `http_status_code` yang diwarisi bila kelas itu tidak menimpanya (Python mencari
//! atribut kelas lewat MRO). Ditambah kelas builtin Python yang terlihat dari luar (`TypeError` 500,
//! `AttributeError` 500, dst.) dan `NotImplementedError` untuk konvensi D-4.

use crate::messages::Message;
use std::fmt;

macro_rules! exc_types {
    (@name $variant:ident) => { stringify!($variant) };
    (@name $variant:ident $pyname:literal) => { $pyname };
    ($( $(#[$doc:meta])* $variant:ident $(as $pyname:literal)? => ($module:literal, $parent:expr, $status:expr) ),* $(,)?) => {
        /// Satu kelas exception (`type(e)`).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[allow(clippy::enum_variant_names)]
        pub enum ExcType {
            $( $(#[$doc])* $variant, )*
        }

        impl ExcType {
            /// Semua kelas yang dikenal, urut seperti `frappe/exceptions.py` lalu builtin.
            pub const ALL: &'static [ExcType] = &[$(ExcType::$variant),*];

            /// `type(e).__name__`, nilai `exc_type` (default nama varian; `as "..."` bila dua kelas Python
            /// bernama sama di modul berbeda).
            pub fn name(self) -> &'static str {
                match self { $(ExcType::$variant => exc_types!(@name $variant $($pyname)?),)* }
            }

            /// `type(e).__module__`.
            pub fn module(self) -> &'static str {
                match self { $(ExcType::$variant => $module,)* }
            }

            /// Kelas induk (None untuk akar yang tidak relevan, mis. `Exception`).
            pub fn parent(self) -> Option<ExcType> {
                match self { $(ExcType::$variant => $parent,)* }
            }

            /// `http_status_code` yang didefinisikan kelas itu sendiri (bukan warisan).
            fn own_status(self) -> Option<u16> {
                match self { $(ExcType::$variant => $status,)* }
            }
        }
    };
}

use ExcType as E;

exc_types! {
    // frappe/exceptions.py, urutan file.
    SiteNotSpecifiedError => ("frappe.exceptions", Some(E::Exception), None),
    DatabaseModificationError => ("frappe.exceptions", Some(E::Exception), None),
    UrlSchemeNotSupported => ("frappe.exceptions", Some(E::Exception), None),
    ValidationError => ("frappe.exceptions", Some(E::Exception), Some(417)),
    FrappeTypeError => ("frappe.exceptions", Some(E::TypeError), Some(417)),
    AuthenticationError => ("frappe.exceptions", Some(E::Exception), Some(401)),
    SessionExpired => ("frappe.exceptions", Some(E::Exception), Some(401)),
    PermissionError => ("frappe.exceptions", Some(E::Exception), Some(403)),
    DoesNotExistError => ("frappe.exceptions", Some(E::ValidationError), Some(404)),
    PageDoesNotExistError => ("frappe.exceptions", Some(E::ValidationError), Some(404)),
    NameError => ("frappe.exceptions", Some(E::Exception), Some(409)),
    OutgoingEmailError => ("frappe.exceptions", Some(E::Exception), Some(501)),
    SessionStopped => ("frappe.exceptions", Some(E::Exception), Some(503)),
    UnsupportedMediaType => ("frappe.exceptions", Some(E::Exception), Some(415)),
    RequestToken => ("frappe.exceptions", Some(E::Exception), Some(200)),
    /// `Redirect(http_status_code=301)`: status per instance, default 301.
    Redirect => ("frappe.exceptions", Some(E::Exception), Some(301)),
    CSRFTokenError => ("frappe.exceptions", Some(E::Exception), Some(400)),
    TooManyRequestsError => ("frappe.exceptions", Some(E::Exception), Some(429)),
    ServiceUnavailableError => ("frappe.exceptions", Some(E::Exception), Some(503)),
    ImproperDBConfigurationError => ("frappe.exceptions", Some(E::Exception), None),
    DuplicateEntryError => ("frappe.exceptions", Some(E::NameError), None),
    DataError => ("frappe.exceptions", Some(E::ValidationError), None),
    UnknownDomainError => ("frappe.exceptions", Some(E::Exception), None),
    MappingMismatchError => ("frappe.exceptions", Some(E::ValidationError), None),
    InvalidStatusError => ("frappe.exceptions", Some(E::ValidationError), None),
    MandatoryError => ("frappe.exceptions", Some(E::ValidationError), None),
    NonNegativeError => ("frappe.exceptions", Some(E::ValidationError), None),
    InvalidSignatureError => ("frappe.exceptions", Some(E::ValidationError), None),
    RateLimitExceededError => ("frappe.exceptions", Some(E::ValidationError), Some(429)),
    CannotChangeConstantError => ("frappe.exceptions", Some(E::ValidationError), None),
    CharacterLengthExceededError => ("frappe.exceptions", Some(E::ValidationError), None),
    UpdateAfterSubmitError => ("frappe.exceptions", Some(E::ValidationError), None),
    LinkValidationError => ("frappe.exceptions", Some(E::ValidationError), None),
    CancelledLinkError => ("frappe.exceptions", Some(E::LinkValidationError), None),
    DocstatusTransitionError => ("frappe.exceptions", Some(E::ValidationError), None),
    TimestampMismatchError => ("frappe.exceptions", Some(E::ValidationError), None),
    EmptyTableError => ("frappe.exceptions", Some(E::ValidationError), None),
    LinkExistsError => ("frappe.exceptions", Some(E::ValidationError), None),
    InvalidEmailAddressError => ("frappe.exceptions", Some(E::ValidationError), None),
    InvalidNameError => ("frappe.exceptions", Some(E::ValidationError), None),
    InvalidPhoneNumberError => ("frappe.exceptions", Some(E::ValidationError), None),
    TemplateNotFoundError => ("frappe.exceptions", Some(E::ValidationError), None),
    UniqueValidationError => ("frappe.exceptions", Some(E::ValidationError), None),
    AppNotInstalledError => ("frappe.exceptions", Some(E::ValidationError), None),
    /// Subkelas `werkzeug.exceptions.NotFound`: dijawab halaman HTML Werkzeug 404, bukan body JSON.
    IncorrectSitePath => ("frappe.exceptions", Some(E::NotFound), Some(404)),
    ImplicitCommitError => ("frappe.exceptions", Some(E::ValidationError), None),
    RetryBackgroundJobError => ("frappe.exceptions", Some(E::Exception), None),
    DocumentLockedError => ("frappe.exceptions", Some(E::ValidationError), None),
    CircularLinkingError => ("frappe.exceptions", Some(E::ValidationError), None),
    SecurityException => ("frappe.exceptions", Some(E::Exception), None),
    InvalidColumnName => ("frappe.exceptions", Some(E::ValidationError), None),
    IncompatibleApp => ("frappe.exceptions", Some(E::ValidationError), None),
    InvalidDates => ("frappe.exceptions", Some(E::ValidationError), None),
    DataTooLongException => ("frappe.exceptions", Some(E::ValidationError), None),
    FileAlreadyAttachedException => ("frappe.exceptions", Some(E::Exception), None),
    DocumentAlreadyRestored => ("frappe.exceptions", Some(E::ValidationError), None),
    AttachmentLimitReached => ("frappe.exceptions", Some(E::ValidationError), None),
    QueryTimeoutError => ("frappe.exceptions", Some(E::Exception), None),
    QueryDeadlockError => ("frappe.exceptions", Some(E::Exception), None),
    InReadOnlyMode => ("frappe.exceptions", Some(E::ValidationError), Some(503)),
    SessionBootFailed => ("frappe.exceptions", Some(E::ValidationError), Some(500)),
    QueueOverloaded => ("frappe.exceptions", Some(E::ValidationError), Some(503)),
    PrintFormatError => ("frappe.exceptions", Some(E::ValidationError), None),
    DocumentAccessNotAllowedError => ("frappe.exceptions", Some(E::ValidationError), None),
    TooManyWritesError => ("frappe.exceptions", Some(E::Exception), None),
    InvalidAuthorizationHeader => ("frappe.exceptions", Some(E::CSRFTokenError), None),
    InvalidAuthorizationPrefix => ("frappe.exceptions", Some(E::CSRFTokenError), None),
    InvalidAuthorizationToken => ("frappe.exceptions", Some(E::CSRFTokenError), None),
    InvalidDatabaseFile => ("frappe.exceptions", Some(E::ValidationError), None),
    ExecutableNotFound => ("frappe.exceptions", Some(E::FileNotFoundError), None),
    InvalidRoundingMethod => ("frappe.exceptions", Some(E::FileNotFoundError), None),
    InvalidRemoteException => ("frappe.exceptions", Some(E::Exception), None),
    LinkExpired => ("frappe.exceptions", Some(E::ValidationError), Some(410)),
    CommandFailedError => ("frappe.exceptions", Some(E::Exception), None),

    // Kelas Frappe di luar `frappe/exceptions.py`.
    /// `api/discovery.py:DiscoveryCacheUnavailable(frappe.ValidationError)`, `http_status_code = 503`.
    DiscoveryCacheUnavailable => ("frappe.api.discovery", Some(E::ValidationError), Some(503)),
    /// `model/naming.py:InvalidNamingSeriesError(frappe.ValidationError)` (`NamingSeries.validate`).
    InvalidNamingSeriesError => ("frappe.model.naming", Some(E::ValidationError), None),
    /// `model/naming.py:InvalidUUIDValue(frappe.ValidationError)` (`set_new_name`, autoname UUID).
    InvalidUUIDValue => ("frappe.model.naming", Some(E::ValidationError), None),
    /// `core/doctype/file/exceptions.py:MaxFileSizeReachedError(frappe.ValidationError)` (`File.check_max_file_size`,
    /// S10).
    MaxFileSizeReachedError => ("frappe.core.doctype.file.exceptions", Some(E::ValidationError), None),
    /// `core/doctype/file/exceptions.py:FolderNotEmpty` (`File.validate_empty_folder`, S10).
    FolderNotEmpty => ("frappe.core.doctype.file.exceptions", Some(E::ValidationError), None),
    /// `core/doctype/file/exceptions.py:FileTypeNotAllowed` (`File.validate_file_extension`, S10).
    FileTypeNotAllowed => ("frappe.core.doctype.file.exceptions", Some(E::ValidationError), None),
    // `core/doctype/doctype/doctype.py` 55-84 (`validate_fields`, M5 S13): delapan subkelas `ValidationError` modul
    // controller DocType.
    /// `title_field`, `image_field`, `timeline_field`, `sort_field`, pola judul, dan Document Links.
    InvalidFieldNameError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_unique_fieldname`: fieldname ganda.
    UniqueFieldnameError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_illegal_mandatory`: field tanpa nilai yang `reqd`.
    IllegalMandatoryError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_link_table_options`: opsi Link/Table kosong atau beda huruf.
    DoctypeLinkError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_link_table_options`: opsi bukan DocType.
    WrongOptionsDoctypeLinkError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_hidden_and_mandatory`.
    HiddenAndMandatoryWithoutDefaultError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_unique_and_text`: fieldtype tidak boleh unik atau ada nilai ganda.
    NonUniqueError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_unique_and_text`: fieldtype teks ber-`search_index`.
    CannotIndexedError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),

    // croniter 6.0.0 (`croniter/croniter.py`, MRO diperiksa di image oracle, docs/m5/jobs.md 3.6): galat
    // `croniter(expr)`/`get_next` yang lolos dari Scheduled Job Type (`next_execution`, M5 S11).
    /// `CroniterError(ValueError)`.
    CroniterError => ("croniter.croniter", Some(E::ValueError), None),
    /// Sintaks/nilai cron tidak sah (`croniter._expand`); satu-satunya yang ditangkap `ScheduledJobType.validate`.
    CroniterBadCronError => ("croniter.croniter", Some(E::CroniterError), None),
    /// `failed to find next date` (tidak ada waktu cocok dalam 50 tahun, mis. `0 0 31 2 *`).
    CroniterBadDateError => ("croniter.croniter", Some(E::CroniterError), None),
    /// Nama hari/bulan tidak dikenal (`_alphaconv`).
    CroniterNotAlphaError => ("croniter.croniter", Some(E::CroniterBadCronError), None),
    /// Campuran nilai hari-minggu biasa dan `#`.
    CroniterUnsupportedSyntaxError => ("croniter.croniter", Some(E::CroniterBadCronError), None),

    // python-dateutil 2.9.0.post0 dan modul `decimal` CPython (MRO diperiksa di image oracle, M5 S23): galat
    // `dateutil.parser.parse` (`karat_core::dateutil`) yang lolos dari `utils/data.py:get_datetime`, `get_time`,
    // dan `to_timedelta` ke respons.
    /// `dateutil.parser._parser.ParserError(ValueError)`: `Unknown string format: ...`, `String does not contain a
    /// date: ...`, atau `<ValueError datetime>: ...` dari `_build_naive`.
    ParserError => ("dateutil.parser._parser", Some(E::ValueError), None),
    /// `decimal.DecimalException(ArithmeticError)`.
    DecimalException => ("decimal", Some(E::ArithmeticError), None),
    /// `decimal.InvalidOperation(DecimalException)`: `Decimal % 1` dengan hasil bagi bulat lebih dari 28 digit
    /// (`[<class 'decimal.DivisionImpossible'>]`, `_parser.py:_parse_min_sec`/`_assign_hms`).
    InvalidOperation => ("decimal", Some(E::DecimalException), None),
    /// `re.PatternError(Exception)` (alias `re.error`, modul `re`, MRO diperiksa di image oracle): pola tersimpan yang
    /// rusak di `website/path_resolver.py:resolve_redirect` (`except re.error:` lalu `frappe.log_error("Broken
    /// Redirect: ...")`, `karat_core::pyre`, M5 S23).
    PatternError => ("re", Some(E::Exception), None),

    // Builtin Python yang terlihat dari luar.
    /// Akar. Dipakai juga untuk error internal Karat (DB, IO) yang di oracle menjadi exception non-Frappe 500.
    Exception => ("builtins", None, None),
    TypeError => ("builtins", Some(E::Exception), None),
    AttributeError => ("builtins", Some(E::Exception), None),
    /// Induk `KeyError` dan `IndexError`.
    LookupError => ("builtins", Some(E::Exception), None),
    KeyError => ("builtins", Some(E::LookupError), None),
    /// Mis. `filters[0]` pada list kosong di mesin query (`query.py`, docs/m2/query.md).
    IndexError => ("builtins", Some(E::LookupError), None),
    ValueError => ("builtins", Some(E::Exception), None),
    /// Induk `OverflowError`.
    ArithmeticError => ("builtins", Some(E::Exception), None),
    /// `bytes % mapping` dengan karakter konversi >= 0x80 di `cursors.py:_mogrify` mysqlclient (`PyErr_Format`
    /// `%c` char bertanda), mis. nama baris child dict di query DELETE pypika (K13).
    OverflowError => ("builtins", Some(E::ArithmeticError), None),
    /// `bytes % mapping` dengan lebar raksasa di `cursors.py:_mogrify` mysqlclient (alokasi gagal, temuan review
    /// L1e-33).
    MemoryError => ("builtins", Some(E::Exception), None),
    FileNotFoundError => ("builtins", Some(E::Exception), None),
    /// `IOError`/`OSError`, mis. `File.validate_file_on_disk` (`frappe.throw(..., IOError)`, S10).
    OSError => ("builtins", Some(E::Exception), None),
    /// `File.handle_is_private_changed`: berkas tujuan sudah ada (S10).
    FileExistsError => ("builtins", Some(E::OSError), None),
    /// `zipfile.BadZipFile(Exception)`: `File.unzip` membuka arsip rusak (`core/api/file.py:unzip_file`, S10).
    BadZipFile => ("zipfile", Some(E::Exception), None),
    /// `PIL.UnidentifiedImageError(OSError)`: `Image.open` tidak mengenali isi (`utils/image.py:strip_exif_data`
    /// lewat `File.save_file`, review G2 C-4).
    UnidentifiedImageError => ("PIL", Some(E::OSError), None),
    /// `PIL.Image.DecompressionBombError(Exception)`: `Image.open` -> `_decompression_bomb_check` (piksel header
    /// > `2 * MAX_IMAGE_PIXELS`, review G2 C-1).
    DecompressionBombError => ("PIL.Image", Some(E::Exception), None),
    /// `pypdf.errors.PyPdfError(Exception)`: induk galat pypdf.
    PyPdfError => ("pypdf.errors", Some(E::Exception), None),
    /// `pypdf.errors.LimitReachedError(PyPdfError)`: batas dekompresi pypdf terlampaui saat `File.check_content` ->
    /// `utils/pdf.py:pdf_contains_js` me-resolve object stream (K-G3-1, review G3 B-4).
    LimitReachedError => ("pypdf.errors", Some(E::PyPdfError), None),
    /// `binascii.Error(ValueError)`: base64 rusak di `safe_b64decode` (`File.get_content` dengan `decode`, S10).
    BinasciiError as "Error" => ("binascii", Some(E::ValueError), None),
    /// `modules/utils.py:load_doctype_module` (`Module import failed for ...`), DocType tak dikenal di REST v1.
    ImportError => ("builtins", Some(E::Exception), None),
    ModuleNotFoundError => ("builtins", Some(E::ImportError), None),
    /// `assert` gagal, mis. `Document.get_invalid_links`: nilai Link bukan `str | int` (temuan review DOC-7).
    AssertionError => ("builtins", Some(E::Exception), None),
    /// Induk `RecursionError`.
    RuntimeError => ("builtins", Some(E::Exception), None),
    /// `json.loads` di `utils/html_utils.py:is_json` (lewat `sanitize_html`) melewati batas stack C CPython 3.14
    /// (`karat_core::html::JsonRecursionError`, M3-D8).
    RecursionError => ("builtins", Some(E::RuntimeError), None),
    /// D-4: fitur yang belum didukung Karat (501 dari override Karat, bukan dari Python).
    NotImplementedError => ("builtins", Some(E::Exception), Some(501)),
    /// `ZoneInfo(<zona tidak dikenal>)` di `utils/data.py:now_datetime`.
    ZoneInfoNotFoundError => ("zoneinfo", Some(E::KeyError), None),
    /// `json.loads` gagal (mis. `user_settings.save` dengan teks bukan JSON).
    JSONDecodeError => ("json.decoder", Some(E::ValueError), None),
    /// `orjson.loads` gagal (`utils/data.py:parse_json`); subkelas `json.JSONDecodeError`, `exc_type` sama.
    OrjsonJSONDecodeError as "JSONDecodeError" => ("orjson", Some(E::JSONDecodeError), None),

    // mysqlclient: `__module__` semua kelas = `MySQLdb` [oracle], MRO `<Kelas> -> DatabaseError -> Error ->
    // MySQLError -> Exception`. Pesan `str(e)` = `(errno, 'pesan')`; pemetaan errno ada di `karat-db` (M2-D8).
    MySQLError => ("MySQLdb", Some(E::Exception), None),
    /// `MySQLdb.Error`.
    MySqlError as "Error" => ("MySQLdb", Some(E::MySQLError), None),
    /// `MySQLdb.DatabaseError`.
    DatabaseError => ("MySQLdb", Some(E::MySqlError), None),
    /// `MySQLdb.OperationalError`, mis. 1054 `Unknown column`, 1969 statement timeout.
    OperationalError => ("MySQLdb", Some(E::DatabaseError), None),
    /// `MySQLdb.ProgrammingError`, mis. 1064 sintaks, 1146 tabel tidak ada, `TableMissingError('DocType', X)`,
    /// `converters.py:Float2Str` untuk `inf`/`nan`.
    ProgrammingError => ("MySQLdb", Some(E::DatabaseError), None),
    /// `MySQLdb.IntegrityError`, mis. 1062 duplikat.
    IntegrityError => ("MySQLdb", Some(E::DatabaseError), None),
    /// `MySQLdb.DataError` (bukan `frappe.exceptions.DataError`; `exc_type` sama, `from_name` memberi kelas Frappe).
    MySqlDataError as "DataError" => ("MySQLdb", Some(E::DatabaseError), None),
    /// `MySQLdb.InternalError`.
    InternalError => ("MySQLdb", Some(E::DatabaseError), None),
    /// `MySQLdb.NotSupportedError`, mis. 1235 `ER_NOT_SUPPORTED_YET`.
    NotSupportedError => ("MySQLdb", Some(E::DatabaseError), None),

    // werkzeug: `HTTPException` dijawab halaman HTML werkzeug (`e.get_response`), bukan body JSON Frappe.
    HTTPException => ("werkzeug.exceptions", Some(E::Exception), None),
    /// `werkzeug.exceptions.NotFound(description)`, mis. `Document.is_whitelisted`: `Method x not found`.
    NotFound => ("werkzeug.exceptions", Some(E::HTTPException), Some(404)),
}

impl ExcType {
    /// `getattr(e, "http_status_code", 500)`: atribut kelas sendiri, lalu warisan, default 500.
    pub fn http_status_code(self) -> u16 {
        let mut cur = Some(self);
        while let Some(t) = cur {
            if let Some(s) = t.own_status() {
                return s;
            }
            cur = t.parent();
        }
        500
    }

    /// `isinstance(e, other)`.
    pub fn is_a(self, other: ExcType) -> bool {
        let mut cur = Some(self);
        while let Some(t) = cur {
            if t == other {
                return true;
            }
            cur = t.parent();
        }
        false
    }

    /// Nama berkualifikasi seperti baris terakhir traceback: `frappe.exceptions.ValidationError`, `TypeError`.
    pub fn qualified_name(self) -> String {
        match self.module() {
            "builtins" => self.name().to_owned(),
            m => format!("{m}.{}", self.name()),
        }
    }

    pub fn from_name(name: &str) -> Option<ExcType> {
        Self::ALL.iter().copied().find(|t| t.name() == name)
    }
}

impl fmt::Display for ExcType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Exception yang dilempar handler, setara instance exception Python.
///
/// Dua cara membuatnya:
///
/// - [`crate::Ctx::throw`] (disarankan): pesan langsung masuk `ctx.message_log`, persis
///   `frappe.throw` (`utils/messages.py:msgprint` dengan `raise_exception`).
/// - [`FrappeError::throw`] tanpa `Ctx`: pesan disimpan di error dan dimasukkan ke `message_log` oleh lapisan
///   HTTP saat error ditangani. Urutannya sama selama tidak ada pesan lain di antara lempar dan tangkap.
///
/// [`FrappeError::new`] setara `raise frappe.X(msg)` tanpa `msgprint` (tidak ada `_server_messages`).
#[derive(Debug, Clone, PartialEq)]
pub struct FrappeError {
    pub exc: ExcType,
    /// `str(e)`: isi baris `exception` setelah `Kelas: `.
    pub message: String,
    /// `e.__frappe_exc_id` bila dilempar lewat `throw`.
    pub exc_id: Option<String>,
    /// Status per instance (hanya `Redirect`); selain itu status kelas.
    pub status_override: Option<u16>,
    /// Pesan `msgprint` yang belum masuk `message_log` (lihat [`FrappeError::throw`]).
    pub pending_message: Option<Box<Message>>,
    /// Atribut `doctype` exception (`DoesNotExistError(doctype=...)`, `exceptions.py`): diisi
    /// `Document.load_from_db` (termasuk meta DocType tak dikenal: `"DocType"`), `getpage` (`"Page"`). Dipakai
    /// `permissions.py:handle_does_not_exist_error` (404 menjadi 403 untuk user tanpa hak DocType itu).
    pub doctype: Option<String>,
    /// Exception yang lolos dari `app.py:application` karena `handle_exception` sendiri gagal (mis. nilai respons
    /// yang tidak bisa diserialisasi `json_handler`, gagal lagi di `utils/response.py:report_error`): tidak ada
    /// respons Frappe (tanpa cookie, `process_response`, atau `after_response`), gunicorn menjawab 500 HTML polos
    /// (`gunicorn/workers/base.py:Worker.handle_error`). Dibuat [`FrappeError::uncaught()`].
    pub uncaught: bool,
}

impl FrappeError {
    /// `raise exc(message)` tanpa `msgprint`.
    pub fn new(exc: ExcType, message: impl Into<String>) -> Self {
        Self {
            exc,
            message: message.into(),
            exc_id: None,
            status_override: None,
            pending_message: None,
            doctype: None,
            uncaught: false,
        }
    }

    /// Exception yang lolos ke gunicorn (field `uncaught`): `exc`/`message` hanya untuk log proses.
    pub fn uncaught(exc: ExcType, message: impl Into<String>) -> Self {
        Self {
            uncaught: true,
            ..Self::new(exc, message)
        }
    }

    /// `frappe.throw(message, exc)` tanpa akses `Ctx`: pesan merah `raise_exception` dengan `__frappe_exc_id`
    /// baru, dimasukkan ke `message_log` saat ditangani lapisan HTTP.
    pub fn throw(exc: ExcType, message: impl Into<String>) -> Self {
        let message = message.into();
        let msg = Message::thrown(&message);
        Self {
            exc,
            message,
            exc_id: msg.exc_id.clone(),
            status_override: None,
            pending_message: Some(Box::new(msg)),
            doctype: None,
            uncaught: false,
        }
    }

    /// Isi atribut `doctype` exception (`DoesNotExistError(doctype=...)`).
    pub fn with_doctype(mut self, doctype: impl Into<String>) -> Self {
        self.doctype = Some(doctype.into());
        self
    }

    /// `raise werkzeug.exceptions.NotFound(description)` dari dalam endpoint: pipeline menjawab halaman HTML
    /// werkzeug 404 dengan deskripsi ini walau klien meminta JSON (docs/m2/api.md 2.9).
    pub fn http_not_found(description: impl Into<String>) -> Self {
        Self::new(ExcType::NotFound, description)
    }

    /// `isinstance(e, werkzeug.exceptions.HTTPException)`: dijawab `e.get_response()` (HTML), bukan
    /// `report_error`.
    pub fn is_http_exception(&self) -> bool {
        self.exc.is_a(ExcType::HTTPException)
    }

    /// D-4: fitur yang belum didukung Karat. 501, `exc_type` `NotImplementedError`, pesan `Karat M1: <fitur>`.
    pub fn not_implemented(feature: impl fmt::Display) -> Self {
        Self::throw(ExcType::NotImplementedError, format!("Karat M1: {feature}"))
    }

    /// `frappe.throw_permission_error()`: 403 `Not permitted`.
    pub fn permission_error() -> Self {
        Self::throw(ExcType::PermissionError, "Not permitted")
    }

    /// Error internal (DB, IO) yang di oracle menjadi exception non-Frappe: 500 tanpa `_server_messages`.
    pub fn internal(err: impl fmt::Display) -> Self {
        Self::new(ExcType::Exception, err.to_string())
    }

    pub fn http_status_code(&self) -> u16 {
        self.status_override
            .unwrap_or_else(|| self.exc.http_status_code())
    }

    /// Baris terakhir traceback Python (`traceback.splitlines()[-1]`), isi `response.exception`.
    pub fn exception_line(&self) -> String {
        let full = if self.message.is_empty() {
            self.exc.qualified_name()
        } else {
            format!("{}: {}", self.exc.qualified_name(), self.message)
        };
        crate::pystr::splitlines(&full)
            .last()
            .map(|s| (*s).to_owned())
            .unwrap_or(full)
    }
}

impl fmt::Display for FrappeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.message.is_empty() {
            f.write_str(&self.exc.qualified_name())
        } else {
            write!(f, "{}: {}", self.exc.qualified_name(), self.message)
        }
    }
}

impl std::error::Error for FrappeError {}

impl ExcType {
    /// Kelas exception mysqlclient 2.2.7 untuk nomor error server (`MySQLdb/_mysql.c:_mysql_Exception`, dengan
    /// `#ifdef` yang aktif di build oracle; diverifikasi lewat `SIGNAL ... MYSQL_ERRNO` ke MariaDB 11.8 di
    /// container oracle, M2-D8). `WARN_NULL_TO_NOTNULL` (1263) tidak terdefinisi di header build itu, jadi
    /// jatuh ke `OperationalError`.
    pub fn from_mysql_errno(errno: u16) -> ExcType {
        match errno {
            // CR_COMMANDS_OUT_OF_SYNC, ER_DB_CREATE_EXISTS, ER_SYNTAX_ERROR, ER_PARSE_ERROR, ER_NO_SUCH_TABLE,
            // ER_WRONG_DB_NAME, ER_WRONG_TABLE_NAME, ER_FIELD_SPECIFIED_TWICE, ER_INVALID_GROUP_FUNC_USE,
            // ER_UNSUPPORTED_EXTENSION, ER_TABLE_MUST_HAVE_COLUMNS, ER_CANT_DO_THIS_DURING_AN_TRANSACTION.
            2014 | 1007 | 1149 | 1064 | 1146 | 1102 | 1103 | 1110 | 1111 | 1112 | 1113 | 1179 => {
                ExcType::ProgrammingError
            }
            // WARN_DATA_TRUNCATED, ER_WARN_DATA_OUT_OF_RANGE, ER_NO_DEFAULT, ER_PRIMARY_CANT_HAVE_NULL,
            // ER_DATA_TOO_LONG, ER_DATETIME_FUNCTION_OVERFLOW.
            1265 | 1264 | 1230 | 1171 | 1406 | 1441 => ExcType::MySqlDataError,
            // ER_DUP_ENTRY, ER_DUP_UNIQUE, ER_NO_REFERENCED_ROW(_2), ER_ROW_IS_REFERENCED(_2),
            // ER_CANNOT_ADD_FOREIGN, ER_NO_DEFAULT_FOR_FIELD, ER_BAD_NULL_ERROR.
            1062 | 1169 | 1216 | 1452 | 1217 | 1451 | 1215 | 1364 | 1048 => ExcType::IntegrityError,
            // ER_WARNING_NOT_COMPLETE_ROLLBACK, ER_NOT_SUPPORTED_YET, ER_FEATURE_DISABLED,
            // ER_UNKNOWN_STORAGE_ENGINE.
            1196 | 1235 | 1289 | 1286 => ExcType::NotSupportedError,
            n if n < 1000 => ExcType::InternalError,
            _ => ExcType::OperationalError,
        }
    }
}

impl FrappeError {
    /// `MySQLdb.<Kelas>((errno, pesan))`: `str(e)` = `(errno, 'pesan')` dengan `repr` Python untuk pesan.
    pub fn mysqldb(errno: u16, message: &str) -> Self {
        Self::new(
            ExcType::from_mysql_errno(errno),
            format!("({errno}, {})", crate::pystr::repr_str(message)),
        )
    }

    /// Error server MariaDB sebagai exception yang dilihat klien oracle (`database/database.py:Database.sql`):
    /// `is_deadlocked` (1213 `ER_LOCK_DEADLOCK`, 1020 `ER_CHECKREAD`) -> `QueryDeadlockError(e)`, `is_timedout`
    /// (1205 `ER_LOCK_WAIT_TIMEOUT`) -> `QueryTimeoutError(e)`, `is_read_only_mode_error` (1792) ->
    /// `frappe.throw(..., InReadOnlyMode)`; selain itu kelas mysqlclient apa adanya
    /// ([`ExcType::from_mysql_errno`], M2-D8). None untuk error sqlx yang bukan error server.
    pub fn from_db_error(err: &sqlx::Error) -> Option<Self> {
        let sqlx::Error::Database(db) = err else {
            return None;
        };
        let my = db.try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()?;
        let text = format!(
            "({}, {})",
            my.number(),
            crate::pystr::repr_str(my.message())
        );
        Some(match my.number() {
            1213 | 1020 => Self::new(ExcType::QueryDeadlockError, text),
            1205 => Self::new(ExcType::QueryTimeoutError, text),
            // Karat tidak membuka transaksi baca-saja (`in_read_only_transaction` selalu False).
            1792 => {
                let message = "Site is running in read only mode for maintenance or site update, this action can not be performed right now. Please try again later.";
                let built = crate::messages::MsgPrint::new(message)
                    .raise(ExcType::InReadOnlyMode)
                    .indicator("red")
                    .title("In Read Only Mode")
                    .build();
                Self {
                    exc: ExcType::InReadOnlyMode,
                    message: message.to_owned(),
                    exc_id: built.exc_id.clone(),
                    status_override: None,
                    pending_message: Some(Box::new(built)),
                    doctype: None,
                    uncaught: false,
                }
            }
            n => Self::mysqldb(n, my.message()),
        })
    }
}

impl From<sqlx::Error> for FrappeError {
    fn from(err: sqlx::Error) -> Self {
        // Error server dipetakan ke kelas MySQLdb; kegagalan koneksi/IO/decode tetap 500 `Exception`.
        FrappeError::from_db_error(&err).unwrap_or_else(|| FrappeError::internal(err))
    }
}

/// Hasil fungsi yang bisa melempar exception Frappe.
pub type FrappeResult<T> = Result<T, FrappeError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mengikuti_pewarisan() {
        assert_eq!(ExcType::ValidationError.http_status_code(), 417);
        assert_eq!(ExcType::MandatoryError.http_status_code(), 417);
        assert_eq!(ExcType::CancelledLinkError.http_status_code(), 417);
        assert_eq!(ExcType::DoesNotExistError.http_status_code(), 404);
        assert_eq!(ExcType::DuplicateEntryError.http_status_code(), 409);
        assert_eq!(ExcType::InvalidAuthorizationToken.http_status_code(), 400);
        assert_eq!(ExcType::RateLimitExceededError.http_status_code(), 429);
        assert_eq!(ExcType::InReadOnlyMode.http_status_code(), 503);
        assert_eq!(ExcType::SessionBootFailed.http_status_code(), 500);
        assert_eq!(ExcType::LinkExpired.http_status_code(), 410);
        assert_eq!(ExcType::FrappeTypeError.http_status_code(), 417);
        assert_eq!(ExcType::ExecutableNotFound.http_status_code(), 500);
        assert_eq!(ExcType::TypeError.http_status_code(), 500);
        assert_eq!(ExcType::NotImplementedError.http_status_code(), 501);
        assert!(ExcType::DoesNotExistError.is_a(ExcType::ValidationError));
        assert!(!ExcType::PermissionError.is_a(ExcType::ValidationError));
    }

    #[test]
    fn baris_exception() {
        let e = FrappeError::new(ExcType::MandatoryError, "[KT Simple, abc]: title");
        assert_eq!(
            e.exception_line(),
            "frappe.exceptions.MandatoryError: [KT Simple, abc]: title"
        );
        let e = FrappeError::new(
            ExcType::TypeError,
            "f() missing 1 required positional argument: 'a'",
        );
        assert_eq!(
            e.exception_line(),
            "TypeError: f() missing 1 required positional argument: 'a'"
        );
        assert_eq!(
            FrappeError::new(ExcType::DoesNotExistError, "").exception_line(),
            "frappe.exceptions.DoesNotExistError"
        );
        assert_eq!(
            FrappeError::new(ExcType::ValidationError, "baris1\nbaris2").exception_line(),
            "baris2"
        );
    }

    #[test]
    fn orjson_decode_error() {
        let e = FrappeError::new(
            ExcType::OrjsonJSONDecodeError,
            "unexpected character: line 1 column 1 (char 0)",
        );
        assert_eq!(e.exc.name(), "JSONDecodeError");
        assert_eq!(e.http_status_code(), 500);
        assert!(e.exc.is_a(ExcType::ValueError));
        assert_eq!(
            e.exception_line(),
            "orjson.JSONDecodeError: unexpected character: line 1 column 1 (char 0)"
        );
        // from_name memberi kelas `json.decoder` (pertama di ALL).
        assert_eq!(
            ExcType::from_name("JSONDecodeError"),
            Some(ExcType::JSONDecodeError)
        );
    }

    #[test]
    fn kelas_m2_mysqldb_werkzeug_builtin() {
        // MySQLdb: `exc_type` nama kelas, baris exception `MySQLdb.<Kelas>`, 500, MRO lewat DatabaseError.
        let e = FrappeError::new(
            ExcType::OperationalError,
            "(1054, \"Unknown column 'x' in 'SELECT'\")",
        );
        assert_eq!(e.exc.name(), "OperationalError");
        assert_eq!(e.http_status_code(), 500);
        assert_eq!(
            e.exception_line(),
            "MySQLdb.OperationalError: (1054, \"Unknown column 'x' in 'SELECT'\")"
        );
        for t in [
            ExcType::OperationalError,
            ExcType::ProgrammingError,
            ExcType::IntegrityError,
            ExcType::MySqlDataError,
            ExcType::InternalError,
        ] {
            assert!(t.is_a(ExcType::DatabaseError));
            assert!(t.is_a(ExcType::MySqlError));
            assert!(t.is_a(ExcType::MySQLError));
            assert_eq!(t.module(), "MySQLdb");
        }
        assert_eq!(ExcType::MySqlError.name(), "Error");
        assert_eq!(ExcType::MySqlDataError.name(), "DataError");
        assert_eq!(
            ExcType::MySqlDataError.qualified_name(),
            "MySQLdb.DataError"
        );
        // `from_name("DataError")` tetap kelas Frappe (pertama di ALL).
        assert_eq!(ExcType::from_name("DataError"), Some(ExcType::DataError));
        assert!(!ExcType::MySqlDataError.is_a(ExcType::ValidationError));

        assert_eq!(ExcType::ImportError.qualified_name(), "ImportError");
        assert!(ExcType::ModuleNotFoundError.is_a(ExcType::ImportError));
        assert!(ExcType::IndexError.is_a(ExcType::LookupError));
        assert!(ExcType::KeyError.is_a(ExcType::LookupError));
        assert_eq!(ExcType::IndexError.http_status_code(), 500);

        assert_eq!(ExcType::DiscoveryCacheUnavailable.http_status_code(), 503);
        assert!(ExcType::DiscoveryCacheUnavailable.is_a(ExcType::ValidationError));
        assert_eq!(
            ExcType::DiscoveryCacheUnavailable.qualified_name(),
            "frappe.api.discovery.DiscoveryCacheUnavailable"
        );

        let nf = FrappeError::http_not_found("Method x not found");
        assert!(nf.is_http_exception());
        assert_eq!(nf.http_status_code(), 404);
        assert!(FrappeError::new(ExcType::IncorrectSitePath, "").is_http_exception());
        assert!(!FrappeError::new(ExcType::DoesNotExistError, "").is_http_exception());
    }

    /// Kelas `frappe.model.naming` (M3, S7): 417 lewat `ValidationError`, baris exception bermodul.
    #[test]
    fn kelas_model_naming() {
        for t in [ExcType::InvalidNamingSeriesError, ExcType::InvalidUUIDValue] {
            assert_eq!(t.http_status_code(), 417);
            assert!(t.is_a(ExcType::ValidationError));
            assert_eq!(t.module(), "frappe.model.naming");
        }
        let e = FrappeError::new(ExcType::InvalidNamingSeriesError, "x");
        assert_eq!(
            e.exception_line(),
            "frappe.model.naming.InvalidNamingSeriesError: x"
        );
        assert_eq!(
            ExcType::from_name("InvalidUUIDValue"),
            Some(ExcType::InvalidUUIDValue)
        );
    }

    #[test]
    fn doctype_does_not_exist() {
        let e = FrappeError::throw(ExcType::DoesNotExistError, "DocType X not found")
            .with_doctype("DocType");
        assert_eq!(e.doctype.as_deref(), Some("DocType"));
        assert!(
            FrappeError::new(ExcType::DoesNotExistError, "")
                .doctype
                .is_none()
        );
    }

    #[test]
    fn d4_not_implemented() {
        let e = FrappeError::not_implemented("API v2");
        assert_eq!(e.http_status_code(), 501);
        assert_eq!(e.exc.name(), "NotImplementedError");
        assert_eq!(e.message, "Karat M1: API v2");
        assert!(e.pending_message.is_some());
    }

    /// Pemetaan errno -> kelas MySQLdb, data dari oracle (`SIGNAL SQLSTATE '45000' SET MYSQL_ERRNO = n` lewat
    /// MySQLdb 2.2.7 di container oracle ke DB pribadi): kelas dan `str(e)`.
    #[test]
    fn errno_mysqldb_seperti_oracle() {
        let cases: &[(u16, &str)] = &[
            (1, "InternalError"),
            (999, "InternalError"),
            (1000, "OperationalError"),
            (1007, "ProgrammingError"),
            (1048, "IntegrityError"),
            (1052, "OperationalError"),
            (1054, "OperationalError"),
            (1062, "IntegrityError"),
            (1064, "ProgrammingError"),
            (1102, "ProgrammingError"),
            (1113, "ProgrammingError"),
            (1146, "ProgrammingError"),
            (1149, "ProgrammingError"),
            (1169, "IntegrityError"),
            (1171, "DataError"),
            (1179, "ProgrammingError"),
            (1196, "NotSupportedError"),
            (1205, "OperationalError"),
            (1215, "IntegrityError"),
            (1230, "DataError"),
            (1235, "NotSupportedError"),
            (1263, "OperationalError"),
            (1264, "DataError"),
            (1265, "DataError"),
            (1286, "NotSupportedError"),
            (1289, "NotSupportedError"),
            (1292, "OperationalError"),
            (1364, "IntegrityError"),
            (1366, "OperationalError"),
            (1406, "DataError"),
            (1441, "DataError"),
            (1451, "IntegrityError"),
            (1452, "IntegrityError"),
            (1969, "OperationalError"),
            (4025, "OperationalError"),
        ];
        for (n, class) in cases {
            let t = ExcType::from_mysql_errno(*n);
            assert_eq!(t.name(), *class, "errno {n}");
            assert_eq!(t.qualified_name(), format!("MySQLdb.{class}"), "errno {n}");
            assert!(t.is_a(ExcType::DatabaseError));
            assert_eq!(t.http_status_code(), 500);
        }
        let e = FrappeError::mysqldb(1054, "msg it's");
        assert_eq!(
            e.exception_line(),
            "MySQLdb.OperationalError: (1054, \"msg it's\")"
        );
        assert!(e.pending_message.is_none());
        assert_eq!(
            FrappeError::mysqldb(1292, "x").exception_line(),
            "MySQLdb.OperationalError: (1292, 'x')"
        );
    }
}
