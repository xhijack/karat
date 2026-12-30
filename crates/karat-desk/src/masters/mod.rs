//! Contacts, naming, and small settings that need Jinja, an XML parser, or Desk search (M6 S36, FR-DESK-9). The
//! rest is in `karat_doc::masters`.

mod address;
mod contact;
mod country;
mod custom_icon;
mod global_search;
pub mod queries;
mod settings_map;
mod system_settings;
mod vcard;

use karat_doc::controller::ControllerRegistry;
use karat_http::Registry;

pub fn register(reg: &mut Registry) {
    address::register(reg);
    contact::register(reg);
    global_search::register(reg);
    settings_map::register(reg);
    system_settings::register(reg);
}

pub fn register_controllers(reg: &mut ControllerRegistry) {
    address::register_controllers(reg);
    country::register(reg);
    custom_icon::register(reg);
}
