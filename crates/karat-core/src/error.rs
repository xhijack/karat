//! Frappe exception classes and their mapping to HTTP status (FR-API-5).
//!
//! Port of `frappe/exceptions.py`: every class has a name (`exc_type` in the error body), a module (for the `exception`
//! line), a parent, and an `http_status_code` that is inherited if the class does not override it (Python looks up
//! class attributes through the MRO). Plus the builtin Python classes that are visible from outside (`TypeError` 500,
//! `AttributeError` 500, etc.) and `NotImplementedError` for the D-4 convention.

use crate::messages::Message;
use std::fmt;

macro_rules! exc_types {
    (@name $variant:ident) => { stringify!($variant) };
    (@name $variant:ident $pyname:literal) => { $pyname };
    ($( $(#[$doc:meta])* $variant:ident $(as $pyname:literal)? => ($module:literal, $parent:expr, $status:expr) ),* $(,)?) => {
        /// One exception class (`type(e)`).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[allow(clippy::enum_variant_names)]
        pub enum ExcType {
            $( $(#[$doc])* $variant, )*
        }

        impl ExcType {
            /// All known classes, in the order of `frappe/exceptions.py` and then builtins.
            pub const ALL: &'static [ExcType] = &[$(ExcType::$variant),*];

            /// `type(e).__name__`, the value of `exc_type` (default the variant name; `as "..."` if two Python classes
            /// have the same name in different modules).
            pub fn name(self) -> &'static str {
                match self { $(ExcType::$variant => exc_types!(@name $variant $($pyname)?),)* }
            }

            /// `type(e).__module__`.
            pub fn module(self) -> &'static str {
                match self { $(ExcType::$variant => $module,)* }
            }

            /// Parent class (None for roots that do not matter, e.g. `Exception`).
            pub fn parent(self) -> Option<ExcType> {
                match self { $(ExcType::$variant => $parent,)* }
            }

            /// The `http_status_code` defined by the class itself (not inherited).
            fn own_status(self) -> Option<u16> {
                match self { $(ExcType::$variant => $status,)* }
            }
        }
    };
}

use ExcType as E;

exc_types! {
    // frappe/exceptions.py, in file order.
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
    /// Subclass of `werkzeug.exceptions.NotFound`: answered with Werkzeug's 404 HTML page, not a JSON body.
    IncorrectSitePath => ("frappe.exceptions", Some(E::NotFound), Some(404)),
    ImplicitCommitError => ("frappe.exceptions", Some(E::ValidationError), None),
    RetryBackgroundJobError => ("frappe.exceptions", Some(E::Exception), None),
    DocumentLockedError => ("frappe.exceptions", Some(E::ValidationError), None),
    InvalidEmailCredentials => ("frappe.email.smtp", Some(E::ValidationError), None),
    CircularLinkingError => ("frappe.exceptions", Some(E::ValidationError), None),
    SecurityException => ("frappe.exceptions", Some(E::Exception), None),
    /// `frappe.db.InvalidColumnName` (nested class of `database/database.py:Database`), the only one raised on MariaDB;
    /// `frappe.exceptions.InvalidColumnName` is only used by SQLite.
    InvalidColumnName => ("frappe.database.database.Database", Some(E::ValidationError), None),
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

    // Frappe classes outside `frappe/exceptions.py`.
    /// `utils/safe_exec.py:ServerScriptNotEnabled(frappe.PermissionError)` (M6 S2, [`crate::server_script`]).
    ServerScriptNotEnabled => ("frappe.utils.safe_exec", Some(E::PermissionError), None),
    /// `api/discovery.py:DiscoveryCacheUnavailable(frappe.ValidationError)`, `http_status_code = 503`.
    DiscoveryCacheUnavailable => ("frappe.api.discovery", Some(E::ValidationError), Some(503)),
    /// `model/naming.py:InvalidNamingSeriesError(frappe.ValidationError)` (`NamingSeries.validate`).
    InvalidNamingSeriesError => ("frappe.model.naming", Some(E::ValidationError), None),
    /// `model/naming.py:InvalidUUIDValue(frappe.ValidationError)` (`set_new_name`, autoname UUID).
    InvalidUUIDValue => ("frappe.model.naming", Some(E::ValidationError), None),
    // `model/workflow.py` 21-30 (M6 S15): subclasses of `frappe.ValidationError`.
    WorkflowStateError => ("frappe.model.workflow", Some(E::ValidationError), None),
    WorkflowTransitionError => ("frappe.model.workflow", Some(E::ValidationError), None),
    WorkflowPermissionError => ("frappe.model.workflow", Some(E::ValidationError), None),
    // `utils/nestedset.py` 23-34 (K-M6-115): a node moved under its own descendant, a node deleted that still has
    // children.
    NestedSetRecursionError => ("frappe.utils.nestedset", Some(E::ValidationError), None),
    NestedSetChildExistsError => ("frappe.utils.nestedset", Some(E::ValidationError), None),
    /// `core/doctype/file/exceptions.py:MaxFileSizeReachedError(frappe.ValidationError)` (`File.check_max_file_size`,
    /// S10).
    MaxFileSizeReachedError => ("frappe.core.doctype.file.exceptions", Some(E::ValidationError), None),
    /// `core/doctype/file/exceptions.py:FolderNotEmpty` (`File.validate_empty_folder`, S10).
    FolderNotEmpty => ("frappe.core.doctype.file.exceptions", Some(E::ValidationError), None),
    /// `core/doctype/file/exceptions.py:FileTypeNotAllowed` (`File.validate_file_extension`, S10).
    FileTypeNotAllowed => ("frappe.core.doctype.file.exceptions", Some(E::ValidationError), None),
    // `core/doctype/doctype/doctype.py` 55-84 (`validate_fields`, M5 S13): eight `ValidationError` subclasses of the
    // module of the DocType controller.
    /// `title_field`, `image_field`, `timeline_field`, `sort_field`, title pattern, and Document Links.
    InvalidFieldNameError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_unique_fieldname`: duplicate fieldname.
    UniqueFieldnameError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_illegal_mandatory`: a field without a value that is `reqd`.
    IllegalMandatoryError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_link_table_options`: Link/Table options empty or different in case.
    DoctypeLinkError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_link_table_options`: options are not a DocType.
    WrongOptionsDoctypeLinkError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_hidden_and_mandatory`.
    HiddenAndMandatoryWithoutDefaultError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_unique_and_text`: the fieldtype may not be unique, or there are duplicate values.
    NonUniqueError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `check_unique_and_text`: text fieldtype with `search_index`.
    CannotIndexedError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),
    /// `DocType.check_developer_mode`: a standard DocType without `developer_mode`, or a custom virtual one (K-M6-18,
    /// S9).
    CannotCreateStandardDoctypeError => ("frappe.core.doctype.doctype.doctype", Some(E::ValidationError), None),

    // croniter 6.0.0 (`croniter/croniter.py`, MRO checked in the oracle image, docs/m5/jobs.md 3.6): errors of
    // `croniter(expr)`/`get_next` that escape from Scheduled Job Type (`next_execution`, M5 S11).
    /// `CroniterError(ValueError)`.
    CroniterError => ("croniter.croniter", Some(E::ValueError), None),
    /// Invalid cron syntax/value (`croniter._expand`); the only one that `ScheduledJobType.validate` catches.
    CroniterBadCronError => ("croniter.croniter", Some(E::CroniterError), None),
    /// `failed to find next date` (no matching time within 50 years, e.g. `0 0 31 2 *`).
    CroniterBadDateError => ("croniter.croniter", Some(E::CroniterError), None),
    /// Unknown day/month name (`_alphaconv`).
    CroniterNotAlphaError => ("croniter.croniter", Some(E::CroniterBadCronError), None),
    /// Mix of ordinary day-of-week values and `#`.
    CroniterUnsupportedSyntaxError => ("croniter.croniter", Some(E::CroniterBadCronError), None),

    /// `Workbook.add_worksheet` of xlsxwriter 3.2.9, derived from `Exception` through `XlsxInputError` (M6 S37).
    InvalidWorksheetName => ("xlsxwriter.exceptions", Some(E::Exception), None),

    // python-dateutil 2.9.0.post0 and CPython's `decimal` module (MRO checked in the oracle image, M5 S23): errors of
    // `dateutil.parser.parse` (`karat_core::dateutil`) that escape from `utils/data.py:get_datetime`, `get_time`,
    // and `to_timedelta` to the response.
    /// `dateutil.parser._parser.ParserError(ValueError)`: `Unknown string format: ...`, `String does not contain a
    /// date: ...`, or `<ValueError datetime>: ...` from `_build_naive`.
    ParserError => ("dateutil.parser._parser", Some(E::ValueError), None),
    /// `decimal.DecimalException(ArithmeticError)`.
    DecimalException => ("decimal", Some(E::ArithmeticError), None),
    /// `decimal.InvalidOperation(DecimalException)`: `Decimal % 1` with an integer quotient of more than 28 digits
    /// (`[<class 'decimal.DivisionImpossible'>]`, `_parser.py:_parse_min_sec`/`_assign_hms`).
    InvalidOperation => ("decimal", Some(E::DecimalException), None),
    /// `re.PatternError(Exception)` (alias `re.error`, module `re`, MRO checked in the oracle image): a broken stored
    /// pattern in `website/path_resolver.py:resolve_redirect` (`except re.error:` and then `frappe.log_error("Broken
    /// Redirect: ...")`, `karat_core::pyre`, M5 S23).
    PatternError => ("re", Some(E::Exception), None),

    // Python builtins that are visible from outside.
    /// Root. Also used for internal Karat errors (DB, IO) that are non-Frappe 500 exceptions on the oracle.
    Exception => ("builtins", None, None),
    TypeError => ("builtins", Some(E::Exception), None),
    AttributeError => ("builtins", Some(E::Exception), None),
    /// Parent of `KeyError` and `IndexError`.
    LookupError => ("builtins", Some(E::Exception), None),
    KeyError => ("builtins", Some(E::LookupError), None),
    /// E.g. `filters[0]` on an empty list in the query engine (`query.py`, docs/m2/query.md).
    IndexError => ("builtins", Some(E::LookupError), None),
    ValueError => ("builtins", Some(E::Exception), None),
    /// Parent of `OverflowError`.
    ArithmeticError => ("builtins", Some(E::Exception), None),
    /// `bytes % mapping` with a conversion character >= 0x80 in mysqlclient's `cursors.py:_mogrify` (`PyErr_Format`
    /// `%c` of a signed char), e.g. a child row dict name in a pypika DELETE query (K13).
    OverflowError => ("builtins", Some(E::ArithmeticError), None),
    /// `bytes % mapping` with a huge width in mysqlclient's `cursors.py:_mogrify` (allocation fails, review finding
    /// L1e-33).
    MemoryError => ("builtins", Some(E::Exception), None),
    FileNotFoundError => ("builtins", Some(E::Exception), None),
    /// `IOError`/`OSError`, e.g. `File.validate_file_on_disk` (`frappe.throw(..., IOError)`, S10).
    OSError => ("builtins", Some(E::Exception), None),
    // Email delivery errors that reach `send_now` (`email_queue.py:EmailQueue.send`).
    SMTPException => ("smtplib", Some(E::OSError), None),
    SMTPServerDisconnected => ("smtplib", Some(E::SMTPException), None),
    SMTPResponseException => ("smtplib", Some(E::SMTPException), None),
    SMTPSenderRefused => ("smtplib", Some(E::SMTPResponseException), None),
    SMTPDataError => ("smtplib", Some(E::SMTPResponseException), None),
    SMTPRecipientsRefused => ("smtplib", Some(E::SMTPException), None),
    /// `File.handle_is_private_changed`: the target file already exists (S10).
    FileExistsError => ("builtins", Some(E::OSError), None),
    /// `zipfile.BadZipFile(Exception)`: `File.unzip` opens a broken archive (`core/api/file.py:unzip_file`, S10).
    BadZipFile => ("zipfile", Some(E::Exception), None),
    /// `PIL.UnidentifiedImageError(OSError)`: `Image.open` does not recognise the content
    /// (`utils/image.py:strip_exif_data` through `File.save_file`, review G2 C-4).
    UnidentifiedImageError => ("PIL", Some(E::OSError), None),
    /// `PIL.Image.DecompressionBombError(Exception)`: `Image.open` -> `_decompression_bomb_check` (header pixels
    /// > `2 * MAX_IMAGE_PIXELS`, review G2 C-1).
    DecompressionBombError => ("PIL.Image", Some(E::Exception), None),
    /// `pypdf.errors.PyPdfError(Exception)`: parent of the pypdf errors.
    PyPdfError => ("pypdf.errors", Some(E::Exception), None),
    /// `pypdf.errors.LimitReachedError(PyPdfError)`: pypdf's decompression limit is exceeded when `File.check_content`
    /// -> `utils/pdf.py:pdf_contains_js` resolves an object stream (K-G3-1, review G3 B-4).
    LimitReachedError => ("pypdf.errors", Some(E::PyPdfError), None),
    /// `binascii.Error(ValueError)`: broken base64 in `safe_b64decode` (`File.get_content` with `decode`, S10).
    BinasciiError as "Error" => ("binascii", Some(E::ValueError), None),
    /// `modules/utils.py:load_doctype_module` (`Module import failed for ...`), an unknown DocType in REST v1.
    ImportError => ("builtins", Some(E::Exception), None),
    ModuleNotFoundError => ("builtins", Some(E::ImportError), None),
    /// A failed `assert`, e.g. `Document.get_invalid_links`: a Link value that is not `str | int` (review finding
    /// DOC-7).
    AssertionError => ("builtins", Some(E::Exception), None),
    /// Parent of `RecursionError`.
    RuntimeError => ("builtins", Some(E::Exception), None),
    /// `json.loads` in `utils/html_utils.py:is_json` (through `sanitize_html`) exceeds the C stack limit of CPython
    /// 3.14 (`karat_core::html::JsonRecursionError`, M3-D8).
    RecursionError => ("builtins", Some(E::RuntimeError), None),
    /// D-4: a feature that Karat does not support yet (501 from a Karat override, not from Python).
    NotImplementedError => ("builtins", Some(E::Exception), Some(501)),
    /// `ZoneInfo(<unknown zone>)` in `utils/data.py:now_datetime`.
    ZoneInfoNotFoundError => ("zoneinfo._common", Some(E::KeyError), None),
    /// `json.loads` failed (e.g. `user_settings.save` with text that is not JSON).
    JSONDecodeError => ("json.decoder", Some(E::ValueError), None),
    /// `orjson.loads` failed (`utils/data.py:parse_json`); a subclass of `json.JSONDecodeError`, same `exc_type`.
    OrjsonJSONDecodeError as "JSONDecodeError" => ("orjson", Some(E::JSONDecodeError), None),

    // mysqlclient: `__module__` of all classes = `MySQLdb` [oracle], MRO `<Class> -> DatabaseError -> Error ->
    // MySQLError -> Exception`. Message `str(e)` = `(errno, 'message')`; the errno mapping is in `karat-db` (M2-D8).
    MySQLError => ("MySQLdb", Some(E::Exception), None),
    /// `MySQLdb.Error`.
    MySqlError as "Error" => ("MySQLdb", Some(E::MySQLError), None),
    /// `MySQLdb.DatabaseError`.
    DatabaseError => ("MySQLdb", Some(E::MySqlError), None),
    /// `MySQLdb.OperationalError`, e.g. 1054 `Unknown column`, 1969 statement timeout.
    OperationalError => ("MySQLdb", Some(E::DatabaseError), None),
    /// `MySQLdb.ProgrammingError`, e.g. 1064 syntax, 1146 table does not exist, `TableMissingError('DocType', X)`,
    /// `converters.py:Float2Str` for `inf`/`nan`.
    ProgrammingError => ("MySQLdb", Some(E::DatabaseError), None),
    /// `MySQLdb.IntegrityError`, e.g. 1062 duplicate.
    IntegrityError => ("MySQLdb", Some(E::DatabaseError), None),
    /// `MySQLdb.DataError` (not `frappe.exceptions.DataError`; same `exc_type`, `from_name` gives the Frappe class).
    MySqlDataError as "DataError" => ("MySQLdb", Some(E::DatabaseError), None),
    /// `MySQLdb.InternalError`.
    InternalError => ("MySQLdb", Some(E::DatabaseError), None),
    /// `MySQLdb.NotSupportedError`, e.g. 1235 `ER_NOT_SUPPORTED_YET`.
    NotSupportedError => ("MySQLdb", Some(E::DatabaseError), None),

    // werkzeug: an `HTTPException` is answered with werkzeug's HTML page (`e.get_response`), not a Frappe JSON body.
    HTTPException => ("werkzeug.exceptions", Some(E::Exception), None),
    /// `werkzeug.exceptions.NotFound(description)`, e.g. `Document.is_whitelisted`: `Method x not found`.
    NotFound => ("werkzeug.exceptions", Some(E::HTTPException), Some(404)),
}

impl ExcType {
    /// `getattr(e, "http_status_code", 500)`: the class's own attribute, then inherited, default 500.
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

    /// Qualified name as in the last line of a traceback: `frappe.exceptions.ValidationError`, `TypeError`.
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

/// Exception raised by a handler, the equivalent of a Python exception instance.
///
/// Two ways to create one:
///
/// - [`crate::Ctx::throw`] (recommended): the message goes straight into `ctx.message_log`, exactly like
///   `frappe.throw` (`utils/messages.py:msgprint` with `raise_exception`).
/// - [`FrappeError::throw`] without a `Ctx`: the message is kept in the error and the HTTP layer puts it into
///   `message_log` when the error is handled. The order is the same as long as there is no other message between raise
///   and catch.
///
/// [`FrappeError::new`] is `raise frappe.X(msg)` without `msgprint` (no `_server_messages`).
#[derive(Debug, Clone, PartialEq)]
pub struct FrappeError {
    pub exc: ExcType,
    /// `str(e)`: the content of the `exception` line after `Class: `.
    pub message: String,
    /// `e.__frappe_exc_id` if raised through `throw`.
    pub exc_id: Option<String>,
    /// Status per instance (only `Redirect`); otherwise the status of the class.
    pub status_override: Option<u16>,
    /// `msgprint` message that is not in `message_log` yet (see [`FrappeError::throw`]).
    pub pending_message: Option<Box<Message>>,
    /// The `doctype` attribute of the exception (`DoesNotExistError(doctype=...)`, `exceptions.py`): set by
    /// `Document.load_from_db` (including the meta of an unknown DocType: `"DocType"`), `getpage` (`"Page"`). Used by
    /// `permissions.py:handle_does_not_exist_error` (404 becomes 403 for a user without rights to that DocType).
    pub doctype: Option<String>,
    /// Exception that escapes from `app.py:application` because `handle_exception` itself failed (e.g. a response value
    /// that `json_handler` cannot serialise, which fails again in `utils/response.py:report_error`): there is no Frappe
    /// response (no cookies, `process_response`, or `after_response`), gunicorn answers a plain 500 HTML page
    /// (`gunicorn/workers/base.py:Worker.handle_error`). Created by [`FrappeError::uncaught()`].
    pub uncaught: bool,
}

impl FrappeError {
    /// `raise exc(message)` without `msgprint`.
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

    /// Exception that escapes to gunicorn (field `uncaught`): `exc`/`message` are only for the process log.
    pub fn uncaught(exc: ExcType, message: impl Into<String>) -> Self {
        Self {
            uncaught: true,
            ..Self::new(exc, message)
        }
    }

    /// `frappe.throw(message, exc)` without access to a `Ctx`: a red `raise_exception` message with a new
    /// `__frappe_exc_id`, put into `message_log` when the HTTP layer handles it.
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

    /// Set the `doctype` attribute of the exception (`DoesNotExistError(doctype=...)`).
    pub fn with_doctype(mut self, doctype: impl Into<String>) -> Self {
        self.doctype = Some(doctype.into());
        self
    }

    /// `raise werkzeug.exceptions.NotFound(description)` from inside an endpoint: the pipeline answers werkzeug's 404
    /// HTML page with this description even if the client asks for JSON (docs/m2/api.md 2.9).
    pub fn http_not_found(description: impl Into<String>) -> Self {
        Self::new(ExcType::NotFound, description)
    }

    /// `isinstance(e, werkzeug.exceptions.HTTPException)`: answered with `e.get_response()` (HTML), not
    /// `report_error`.
    pub fn is_http_exception(&self) -> bool {
        self.exc.is_a(ExcType::HTTPException)
    }

    /// D-4: a feature that Karat does not support yet. 501, `exc_type` `NotImplementedError`, message
    /// `Karat M1: <feature>`. The dialog explains this to the user ([`Message::not_implemented`]).
    pub fn not_implemented(feature: impl fmt::Display) -> Self {
        let message = format!("Karat M1: {feature}");
        let dialog = Message::not_implemented(&message);
        Self {
            exc_id: dialog.exc_id.clone(),
            pending_message: Some(Box::new(dialog)),
            ..Self::new(ExcType::NotImplementedError, message)
        }
    }

    /// `frappe.throw_permission_error()`: 403 `Not permitted`.
    pub fn permission_error() -> Self {
        Self::throw(ExcType::PermissionError, "Not permitted")
    }

    /// Internal error (DB, IO) that is a non-Frappe exception on the oracle: 500 without `_server_messages`.
    pub fn internal(err: impl fmt::Display) -> Self {
        Self::new(ExcType::Exception, err.to_string())
    }

    pub fn http_status_code(&self) -> u16 {
        self.status_override
            .unwrap_or_else(|| self.exc.http_status_code())
    }

    /// Last line of the Python traceback (`traceback.splitlines()[-1]`), the content of `response.exception`.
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
    /// The mysqlclient 2.2.7 exception class for a server error number (`MySQLdb/_mysql.c:_mysql_Exception`, with the
    /// `#ifdef`s that are active in the oracle build; verified through `SIGNAL ... MYSQL_ERRNO` to MariaDB 11.8 in the
    /// oracle container, M2-D8). `WARN_NULL_TO_NOTNULL` (1263) is not defined in the headers of that build, so it
    /// falls to `OperationalError`.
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
    /// `MySQLdb.<Class>((errno, message))`: `str(e)` = `(errno, 'message')` with Python's `repr` of the message.
    pub fn mysqldb(errno: u16, message: &str) -> Self {
        Self::new(
            ExcType::from_mysql_errno(errno),
            format!("({errno}, {})", crate::pystr::repr_str(message)),
        )
    }

    /// A MariaDB server error as the exception that a client of the oracle sees (`database/database.py:Database.sql`):
    /// `is_deadlocked` (1213 `ER_LOCK_DEADLOCK`, 1020 `ER_CHECKREAD`) -> `QueryDeadlockError(e)`, `is_timedout`
    /// (1205 `ER_LOCK_WAIT_TIMEOUT`) -> `QueryTimeoutError(e)`, `is_read_only_mode_error` (1792) ->
    /// `frappe.throw(..., InReadOnlyMode)`; otherwise the mysqlclient class as is
    /// ([`ExcType::from_mysql_errno`], M2-D8). None for a sqlx error that is not a server error.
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
            // Karat does not open read-only transactions (`in_read_only_transaction` is always False).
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
        // Server errors map to a MySQLdb class; connection/IO/decode failures stay a 500 `Exception`.
        FrappeError::from_db_error(&err).unwrap_or_else(|| FrappeError::internal(err))
    }
}

/// Result of a function that can raise a Frappe exception.
pub type FrappeResult<T> = Result<T, FrappeError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_follows_inheritance() {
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
        assert_eq!(ExcType::ServerScriptNotEnabled.http_status_code(), 403);
        assert!(ExcType::ServerScriptNotEnabled.is_a(ExcType::PermissionError));
        assert_eq!(
            FrappeError::new(ExcType::ServerScriptNotEnabled, "x").exception_line(),
            "frappe.utils.safe_exec.ServerScriptNotEnabled: x"
        );
    }

    #[test]
    fn exception_line_text() {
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
        // from_name gives the `json.decoder` class (the first in ALL).
        assert_eq!(
            ExcType::from_name("JSONDecodeError"),
            Some(ExcType::JSONDecodeError)
        );
    }

    #[test]
    fn m2_mysqldb_werkzeug_builtin_classes() {
        // MySQLdb: `exc_type` is the class name, exception line `MySQLdb.<Class>`, 500, MRO through DatabaseError.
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
        // `from_name("DataError")` stays the Frappe class (the first in ALL).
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

    /// Classes of `frappe.model.naming` (M3, S7): 417 through `ValidationError`, exception line with the module.
    #[test]
    fn model_naming_classes() {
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
        let dialog = e.pending_message.unwrap();
        assert_eq!(dialog.title, "Not supported by Karat yet");
        assert_eq!(dialog.exc_id, e.exc_id);
        let e = FrappeError::not_implemented("method <img src=x onerror=\"a()\">");
        assert_eq!(e.message, "Karat M1: method <img src=x onerror=\"a()\">");
        assert_eq!(
            e.pending_message.unwrap().message,
            "This action is not available in Karat yet.<br><small class=\"text-muted\">Karat M1: method &lt;img src=x \
             onerror=&quot;a()&quot;&gt;</small>"
        );
    }

    /// Mapping errno -> MySQLdb class, data from the oracle (`SIGNAL SQLSTATE '45000' SET MYSQL_ERRNO = n` through
    /// MySQLdb 2.2.7 in the oracle container to a private DB): class and `str(e)`.
    #[test]
    fn mysqldb_errno_like_oracle() {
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
