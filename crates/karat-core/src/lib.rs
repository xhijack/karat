//! Value, Document, DocMeta, konstanta `frappe.model`, tipe error dan pemetaannya ke HTTP, config site, cache
//! Redis per site (fasad tanpa dependency `redis`), Ctx.

pub mod after_commit;
pub mod apps;
pub mod cache;
pub mod cast;
pub mod clock;
pub mod config;
pub mod cookies;
pub mod ctx;
pub mod dateutil;
pub mod document;
pub mod error;
pub mod extensions;
pub mod html;
pub mod jobs;
pub mod json;
pub mod markdown;
pub mod messages;
pub mod meta;
pub mod model;
pub mod pyre;
pub mod pyrepr;
pub mod pystr;
pub mod random;
pub mod realtime;
pub mod request;
pub mod settings;
pub mod site;
pub mod sqlparse;
pub mod tx;
pub mod urls;
pub mod value;

use std::future::Future;
use std::pin::Pin;

pub use apps::AppFiles;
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

/// Future ber-box yang `Send`, untuk handler dan hook async lintas crate.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
