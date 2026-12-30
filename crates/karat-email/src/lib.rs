//! Outgoing email (M6-D15, FR-JOB-4): `frappe.sendmail` down to the MIME content ([`builder`], [`html`], [`mime`]).

pub mod account;
pub mod account_smtp;
pub mod builder;
mod composer;
mod contacts;
mod css;
mod header;
pub mod html;
mod inbox;
mod inline_css;
mod lxml;
pub mod mime;
pub mod queue;
mod queue_controller;
mod queue_job;
mod queue_method;
mod queue_send;
mod queue_unsubscribe;

/// Controller DocType email.
pub fn register_controllers(reg: &mut karat_doc::controller::ControllerRegistry) {
    account::register_controller(reg);
    queue_controller::register(reg);
}

/// Email methods that clients can call, and the queue jobs.
pub fn register(reg: &mut karat_http::registry::Registry) {
    account::register(reg);
    composer::register(reg);
    contacts::register(reg);
    inbox::register(reg);
    queue::register(reg);
}

#[cfg(test)]
mod tests;
