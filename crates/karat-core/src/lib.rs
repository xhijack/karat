//! Value, Document, DocMeta, the `frappe.model` constants, error types and their mapping to HTTP, site config, Redis
//! cache per site (a facade without a dependency on `redis`), Ctx.

pub mod after_commit;
pub mod apps;
pub mod busy;
pub mod cache;
pub mod cast;
pub mod clock;
pub mod config;
pub mod cookies;
pub mod ctx;
pub mod dateutil;
pub mod db_pool;
pub mod document;
pub mod email;
pub mod error;
pub mod extensions;
pub mod html;
pub mod jobs;
pub mod json;
pub mod limits;
pub mod markdown;
pub mod messages;
pub mod meta;
pub mod model;
pub mod patch;
pub mod patch_state;
pub mod pyre;
pub mod pyrepr;
pub mod pystr;
pub mod random;
pub mod realtime;
pub mod render;
pub mod request;
pub mod server_script;
pub mod settings;
pub mod site;
pub mod sqlparse;
pub mod tx;
pub mod urls;
pub mod value;

use std::future::Future;
use std::pin::Pin;

pub use apps::{AppFiles, AppSource};
pub use cache::{CacheEpochs, CacheError, CacheKind, SiteCache};
pub use clock::{Clock, SystemClock};
pub use config::SiteConfig;
pub use ctx::{Ctx, GUEST};
pub use document::Document;
pub use error::{ExcType, FrappeError, FrappeResult};
pub use extensions::Extensions;
pub use messages::{Message, MsgPrint};
pub use meta::{DocMeta, FieldRef, MetaRow};
pub use request::RequestHead;
pub use settings::SingleDoc;
pub use site::Site;
pub use tx::Tx;
pub use value::Value;

/// A boxed future that is `Send`, for async handlers and hooks across crates.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
