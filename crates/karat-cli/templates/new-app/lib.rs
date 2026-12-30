//! {{title}}.
//!
//! `{{name}}/` holds the files of the app in the layout of a Frappe app package; they are compiled into the binary.
//! The code is in `src/`. The server does not start when a DocType in `{{name}}/` is not listed below.

pub mod api;

karat::app!(App {
    title: "{{title}}",
    version: env!("CARGO_PKG_VERSION"),
    methods: [api::hello],
    // DocTypes without a controller. With one: `controllers: { "My DocType" => my_doctype::MyDocType }`.
    plain: ["{{title}} Note"],
});
