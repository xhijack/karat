//! Limits on work whose cost follows the client's input (K-M6-36, DEV-82, DEV-83).
//!
//! Frappe runs many worker processes, so one expensive request only holds up or kills one worker. Karat
//! serves all sites and all users in one process. So all work whose size the client determines
//! must be linear or bounded, and the limit is checked before a large or deep structure is built (`Drop` and `clone`
//! of nested structures are recursive too).
//!
//! Every constant says what is limited and why.
//!
//! The allowances of one process are taken in this order: body content ([`BODY_BYTES_IN_FLIGHT`]), JSON weight
//! ([`JSON_VALUES_IN_FLIGHT`]), HTML nodes ([`HTML_NODES_IN_FLIGHT`]), then the image permit ([`IMAGE_WORK_BYTES`]).
//! Whoever holds a later allowance never waits for an earlier one, so there is no mutual waiting. The first two are
//! waited for before the request takes a DB connection, for at most `proxy_read_timeout` (504). The last two are waited
//! for while holding the connection and its transaction, so their waiting times ([`HTML_WAIT`], [`IMAGE_WAIT`]) are
//! much shorter than the pool's wait limit (`karat_db::ACQUIRE_TIMEOUT`, 30 seconds); beyond that 503. The turn for a
//! template child process ([`crate::render`]) is waited for in the same way, and whoever holds it does not wait for
//! another allowance.

// K1: body, JSON, HTML, messages, passwords, realtime (DEV-82).

/// Bytes of a request body held in memory before the body is complete. A larger one is written to a temporary file in
/// the sites directory, like nginx (`client_body_buffer_size`), so that a client that sends slowly does not hold
/// memory; once complete, the body counts towards [`BODY_BYTES_IN_FLIGHT`].
pub const BODY_BYTES_UNSPOOLED: usize = 64 * 1024;

/// Bytes of the temporary body files of all requests of one process. Over the limit = 503, so that bodies that never
/// complete do not fill up the disk that MariaDB uses too.
pub const BODY_BYTES_SPOOLED: usize = 2 * 1024 * 1024 * 1024;

/// Memory for the large bodies of all requests that one process is serving; every body counts as many times as it is
/// copied ([`TEXT_BODY_COPIES`], [`MULTIPART_BODY_COPIES`]). What does not fit waits for its turn, for at most
/// `proxy_read_timeout` (504). A quarter is set aside for small bodies (`karat_http::quota`), and the requested amount
/// is clamped to its share. The small share is not held while waiting for the large share of [`JSON_VALUES_IN_FLIGHT`]:
/// a body that waits there is released from memory and queues again in the large share.
pub const BODY_BYTES_IN_FLIGHT: usize = 256 * 1024 * 1024;

/// Copies of a JSON or urlencoded body that are alive at the same time while the request is served: `form_dict`, the
/// document, SQL values, the response, and so on. This is an estimate, not a hard limit: measured at 7.5 to 11 times
/// the length of the text when saving one large field. In the worst case the bodies that together fill
/// [`BODY_BYTES_IN_FLIGHT`] (32 MiB of text) use about 350 MiB, 96 MiB over their allowance. A body over 24 MiB gets
/// the whole share for large bodies; the largest one (50 MiB, the nginx limit; Frappe's default is 25 MiB) uses up to
/// 550 MiB.
pub const TEXT_BODY_COPIES: usize = 8;

/// Copies of a multipart body: its file is not copied while parsing, but is read once more while saving.
pub const MULTIPART_BODY_COPIES: usize = 2;

/// Weight of the values in one JSON text from a client (a request body, or an argument that holds JSON text): scalar 1,
/// array 3, object a good 6. The value tree in memory uses about 115 bytes per unit of weight, so this limit keeps it
/// at about 230 MB however dense the text is. That is the size of one tree: `form_dict` stays alive while the request
/// is served, and REST and RPC hold a second tree (the result of another parse, or a copy of the arguments) before the
/// document itself is built, so one body at this limit uses a good 460 MB. A 25 MB document (the default body limit)
/// with 20,000 child rows still fits. A body over it = 413, an argument = `JSONDecodeError`.
pub const JSON_VALUES: usize = 2_000_000;

/// Total weight ([`JSON_VALUES`]) of all request bodies that one process is serving: about 460 MB for one tree, and
/// about 900 MB for two trees per body. The weight is an estimate from the punctuation, computed before the body is
/// parsed. A request that does not fit first waits for its turn (at most `proxy_read_timeout`, 504), like the queue for
/// a gunicorn worker. A quarter is set aside for light bodies (`karat_http::quota`); the rest is at least as large as
/// one body of the maximum size.
pub const JSON_VALUES_IN_FLIGHT: usize = 4_000_000;

/// Weight of a body that is served without counting towards [`JSON_VALUES_IN_FLIGHT`]: ordinary documents are below
/// this.
pub const PLAIN_JSON_VALUES: usize = 50_000;

/// Number of indentation spaces that `frappe.as_json` would write for one JSON text from a client (the sum of the
/// depths of all its values). A Frappe document is at most three levels deep; a structure that is very deep as well as
/// long is rejected because its output grows with the number of values times the depth.
pub const JSON_INDENT: usize = 16 * 1024 * 1024;

/// Key-value pairs in one `application/x-www-form-urlencoded` body. A Desk form has tens of them. More than this is a
/// 413.
pub const FORM_PAIRS: usize = 100_000;

/// Bytes of the header block of one `multipart/form-data` part. Field names and file names from browsers are far below
/// this. Over the limit = the same 413 as for `max_form_parts`.
pub const PART_HEADER_BYTES: usize = 64 * 1024;

/// Tags, comments, and attributes in one HTML text that is sanitised: its tree in memory is tens of times larger than
/// the text. The content of a Text Editor has hundreds to thousands. Over the limit = the same error as for
/// [`HTML_WORK`].
pub const HTML_NODES: usize = 500_000;

/// Nodes ([`HTML_NODES`]) of all large sanitises that run at the same time in one process. One node uses up to 370
/// bytes, so this limit keeps them at about 370 MB. Parse error memory ([`HTML_ERROR_BYTES`]) is weighed in units of a
/// node. That is an estimate from the punctuation, so an ordinary document weighs up to about 2.5 times its number of
/// nodes. What does not fit waits outside the tokio workers.
pub const HTML_NODES_IN_FLIGHT: usize = 1_000_000;

/// A sanitise up to this weight (about 8,000 nodes of an ordinary document) runs directly, without counting towards
/// [`HTML_NODES_IN_FLIGHT`]: it costs up to about 50 ms. The content of an ordinary Text Editor is far below it.
pub const PLAIN_HTML_NODES: usize = 20_000;

/// Waiters for [`HTML_NODES_IN_FLIGHT`], and how long one waits. Every waiter uses one tokio blocking thread and
/// usually holds one DB connection; the pool has 16 per site (`karat_db::DEFAULT_MAX_CONNECTIONS`), so the number and
/// the duration are kept small so that other requests still get a connection. Over either one = 503.
pub const HTML_WAITERS: usize = 8;
pub const HTML_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Cost of the HTML parse before sanitising, in parser element visits (about 10 ns), on top of an allowance that grows
/// linearly with the length of the text. `sanitize_html` on text over it = `ValidationError`, and `clean_html`
/// (`msgprint` messages) shows the text as is, fully escaped. This limit and [`HTML_WAIT`] add up over all texts of one
/// request; jobs and the CLI count them per text.
pub const HTML_WORK: usize = 3_000_000;

/// Memory of the parse error messages of one HTML text: ammonia keeps them all until its tree is dropped, about 90
/// bytes per misplaced character, so more than a million errors fit. Over the limit = the same error as for
/// [`HTML_WORK`]. The same limit applies to the list of text tokens that the parser holds inside a table: 48 bytes per
/// line ending and character reference in text that contains a table.
pub const HTML_ERROR_BYTES: usize = 96 * 1024 * 1024;

/// Emphasis and link work when converting the content of one Comment from markdown to HTML, in text read: about one per
/// byte for emphasis and one per character for links, including the first read. Above it Karat answers as for markdown
/// syntax that is not supported yet (`NotImplementedError`). This limit does not add up across Comments: a document
/// with many heavy Comments can still be opened.
pub const MARKDOWN_WORK: usize = 10_000_000;

/// A markdown conversion up to this much work and text bytes (a few milliseconds) runs directly on the caller's thread.
/// Anything more takes turns together with the large sanitises ([`HTML_NODES_IN_FLIGHT`]), with a weight of
/// [`MARKDOWN_NODES`] plus the size of its text.
pub const PLAIN_MARKDOWN_WORK: usize = 500_000;
pub const PLAIN_MARKDOWN_BYTES: usize = 64 * 1024;
pub const MARKDOWN_NODES: usize = 50_000;

/// Bytes of one error or `msgprint` message. A message can contain a value from the client in full, and every copy of
/// it (response, Error Log, process log) is that large too. The part over the limit is replaced with a marker that
/// states its number of bytes.
pub const MESSAGE_BYTES: usize = 1024 * 1024;

/// Elements of `user_data` for `test_password_strength`. Frappe itself sends five User columns; each element becomes
/// one zxcvbn dictionary word. More than this is a `ValidationError`.
pub const PASSWORD_USER_INPUTS: usize = 1000;

/// Bytes of the view settings of one user for one DocType, as JSON text: the size of the column `__UserSettings.data`
/// (TEXT). Larger settings are rejected on save.
pub const USER_SETTINGS_BYTES: usize = 65_535;

/// Socket.IO rooms that one socket follows (subscriptions to DocTypes, documents, and job progress), and the length of
/// its `subscribed_documents` list. Desk never leaves a document room (`doc_unsubscribe` is not called from anywhere in
/// v16.63.1), so there are one or two more rooms for every document that is opened until the page is reloaded; this
/// limit allows thousands. Further subscriptions are ignored.
pub const ROOMS_PER_SOCKET: usize = 10_000;

/// Total bytes of those room names, and of the names in `subscribed_documents`: 200 bytes per room on average, about
/// four times an ordinary name. Every name is stored several times while its socket is alive.
pub const ROOM_BYTES_PER_SOCKET: usize = 2_000_000;

/// Bytes of one Socket.IO room name: the longest DocType and document name (140 characters, four bytes per character)
/// fit.
pub const ROOM_NAME_BYTES: usize = 2048;

/// Estimated bytes of the `metadata` of one Error Log (the request's `form_dict` or the job's kwargs as
/// `frappe.as_json`). A value that does not fit is replaced with a visible marker, so that recording an error is not
/// more expensive than the request that failed.
pub const ERROR_METADATA_BYTES: usize = 1024 * 1024;

// K2: queries, documents, Desk, meta, permissions (DEV-83).

/// Depth of the `AND`/`OR` tree of one clause: `n` conditions joined one after another are a tree of depth `n`, and so
/// are `n` levels of nested filters. The SQL writers (sea-query and pypika) recurse over that tree, and so do its
/// `Drop` and `clone`. Upstream answers `RecursionError` 500 from 966-978 conditions on, depending on the entry point
/// (measured on OE on 23 Dec 2026); this number is Python's recursion limit, so Karat rejects no query that upstream
/// serves.
pub const QUERY_CRITERIA_DEPTH: usize = 1_000;

/// Nested functions and operators in `fields`. Upstream answers `RecursionError` above 326 nested `IFNULL` or 484
/// nested operators (measured on OE on 23 Dec 2026).
pub const QUERY_EXPR_DEPTH: usize = 500;

/// Filter conditions plus their values (including the nodes a nested set operator gives), and separately from that:
/// `fields` items plus function arguments, operator operands, and the fields of child queries, `ORDER BY` declarations,
/// and `GROUP BY` columns of one query. Equal to the maximum number of parameters of one MariaDB prepared statement:
/// the server rejects a query with more values (1390), so this limit only makes the rejection happen earlier.
pub const QUERY_PARTS: usize = 65_535;

/// Column values of child rows that are copied again to parent rows with the same name when `parent` and `parentfield`
/// are requested in a child query, added up over all child queries of one query. Upstream puts a reference to the same
/// dict, Karat copies it. Only the second and later copies count, one per column of every child row: the size of the
/// first copy follows the query result, so a request without parents of the same name is never affected.
pub const QUERY_CHILD_COPIES: usize = 1_000_000;

/// Working memory for decoding and resizing images: the limit of one image, and also the allowance of all images being
/// processed in this process (reservations queue). Equal to three bytes per pixel at PIL's `Image.open` threshold
/// (178,956,970 pixels), so the EXIF of a baseline JPEG of any size that upstream opens is still removed, as long as
/// all its components are in one scan; kinds that need more bytes per pixel (16-bit, with alpha, JPEG that is
/// progressive or per component, WebP) are rejected from 31 million pixels on. `optimize` also holds a resize buffer as
/// wide as the original image: a square JPEG fits up to 130 million pixels in the default 1024x768 box, and 25 million
/// pixels if `max_width`/`max_height` do not shrink it. Not counted: the file content and its copy in the decoder
/// (proportional to the bytes uploaded). The tables of a lossless WebP are estimated from the length of its bitstream
/// and never reject an image; one whose estimate exceeds the allowance runs alone, and its peak can be above this
/// number.
pub const IMAGE_WORK_BYTES: u64 = 512 * 1024 * 1024;

/// Steps for reassembling extended XMP in a JPEG header: the number of its chunks times the number of markers in the
/// file. The decoder walks all chunks again at every marker; a reasonable file needs one chunk per 64 KB, so it is far
/// below this.
pub const JPEG_XMP_STEPS: u64 = 50_000_000;

/// How long one image queues for the [`IMAGE_WORK_BYTES`] allowance before its request fails with
/// `ServiceUnavailableError` 503; far below the wait limit for a DB connection (30 seconds), because the request keeps
/// holding its connection. Applies per image: a request that saves several images starts counting again for each image.
/// Upstream does not have this queue.
pub const IMAGE_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Size of an image file that `upload_file` still accepts although it is over `max_file_size`. As upstream,
/// `max_file_size` is checked on the image after it has been shrunk or rewritten. Other
/// file types use `max_file_size` directly.
pub const UPLOAD_IMAGE_BYTES: i64 = 100 * 1024 * 1024;

/// Points of one time series Dashboard Chart (about 137 years of days). The date range comes from the client, and every
/// point becomes three JSON values.
pub const CHART_POINTS: usize = 50_000;

/// Memory of the result of `get_events`: every occurrence of a recurring event is a full copy of its row, including its
/// description. About 60,000 occurrences of an event without a long description; the date range comes from the client.
pub const EVENT_BYTES: usize = 192 * 1024 * 1024;

/// Memory of the copies of linked records in `attach_expanded_links` (`expand`, `expand_links`), added up for one
/// request. Upstream puts a reference to the same dict, Karat copies it. Only the second and later copies of one record
/// count: the size of the first copy follows the query result, so rows that each point to a different record are never
/// affected.
pub const EXPAND_COPY_BYTES: usize = 192 * 1024 * 1024;

/// Nested set descendant entries in the User Permissions of one user. User Permission rows on nodes that are nested in
/// each other collect the same descendants over and over, and the result is parsed again per request.
pub const USER_PERMISSION_ENTRIES: usize = 100_000;

/// Smallest value of the limit on the number of names in the order of fields, links, actions, and states of a meta;
/// above it the limit is twice the number of its rows (`karat_meta::sort::order_limit`). Upstream puts a reference to
/// the same object, Karat copies the row.
pub const META_ORDER_MIN: usize = 100;

/// Total size of the file contents (before compression) of one `zip_files`; if `max_file_size` is larger, that size.
pub const ZIP_BYTES: u64 = 256 * 1024 * 1024;

/// Total bytes of all inline images (`<img embed=...>`) that are read from app assets and the site's public files while
/// building one email. The size is read from the metadata before the file is opened; an image that pushes the total
/// over this limit is dropped (its attribute disappears), like a file that is not found.
pub const EMAIL_EMBED_BYTES: u64 = 10 * 1024 * 1024;

/// Different paths in the inline images of one email. Paths after that are dropped, like a file that is not found.
pub const EMAIL_EMBED_PATHS: usize = 200;

/// Addresses in one Communication with medium Email (recipients, cc, and bcc; also the unique addresses including the
/// sender). Every address is looked up in Contact. Over the limit is a `ValidationError` before the first write.
pub const EMAIL_ADDRESSES: usize = 10_000;

/// Copies of cc and bcc addresses if one email is split into one queue entry per recipient (`queue_separately`, or more
/// than 100 recipients): the number of recipients times the number of cc and bcc, because each recipient gets them.
/// Over the limit is a `ValidationError`.
pub const EMAIL_COPIES: usize = 100_000;

/// Total size of the attachment contents of one email; if `max_file_size` is larger, that size. All of it is in memory
/// while the message is composed, plus its base64.
pub const EMAIL_ATTACHMENT_BYTES: u64 = 100 * 1024 * 1024;

/// Attachments of one email from the Desk composer (`communication.email.make`). Every attachment reads and copies its
/// file record. More than this is rejected before the first write.
pub const EMAIL_ATTACHMENTS: usize = 200;
