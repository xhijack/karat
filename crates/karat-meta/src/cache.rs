//! Cache meta per site (D-1: in-process di `Site::ext`, tanpa Redis).
//!
//! Padanan `frappe.client_cache` untuk `doctype_meta::<dt>`, `doctype_form_meta::<dt>`, dan `is_table`.
//! STUB S-META-01: tanpa invalidasi lintas proses (FR-META-3, M2); M1 tidak mengubah DocType, Custom Field, atau
//! Property Setter, dan harness me-restart Karat setelah DB dipulihkan (G7).

use crate::form::FormMeta;
use karat_core::{DocMeta, Site};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

// STUB S-META-01
#[derive(Default)]
pub(crate) struct MetaCache {
    meta: RwLock<HashMap<String, Arc<DocMeta>>>,
    form: RwLock<HashMap<String, Arc<FormMeta>>>,
    is_table: RwLock<Option<Arc<Vec<String>>>>,
}

pub(crate) fn of(site: &Site) -> Arc<MetaCache> {
    site.ext.get_or_default::<MetaCache>()
}

fn read<K, V: Clone>(lock: &RwLock<HashMap<K, V>>, key: &str) -> Option<V>
where
    K: std::borrow::Borrow<str> + std::hash::Hash + Eq,
{
    match lock.read() {
        Ok(g) => g.get(key).cloned(),
        Err(p) => p.into_inner().get(key).cloned(),
    }
}

fn write<V>(lock: &RwLock<HashMap<String, V>>, key: String, value: V) {
    match lock.write() {
        Ok(mut g) => {
            g.insert(key, value);
        }
        Err(p) => {
            p.into_inner().insert(key, value);
        }
    }
}

impl MetaCache {
    pub(crate) fn meta(&self, doctype: &str) -> Option<Arc<DocMeta>> {
        read(&self.meta, doctype)
    }

    pub(crate) fn set_meta(&self, meta: Arc<DocMeta>) {
        write(&self.meta, meta.name.clone(), meta);
    }

    pub(crate) fn form(&self, doctype: &str) -> Option<Arc<FormMeta>> {
        read(&self.form, doctype)
    }

    pub(crate) fn set_form(&self, doctype: &str, form: Arc<FormMeta>) {
        write(&self.form, doctype.to_owned(), form);
    }

    pub(crate) fn is_table(&self) -> Option<Arc<Vec<String>>> {
        match self.is_table.read() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    pub(crate) fn set_is_table(&self, tables: Arc<Vec<String>>) {
        match self.is_table.write() {
            Ok(mut g) => *g = Some(tables),
            Err(p) => *p.into_inner() = Some(tables),
        }
    }

    /// `clear_meta_cache(doctype)` + `doctype_form_meta::` (`cache_manager.py:clear_doctype_cache`).
    pub(crate) fn clear(&self, doctype: Option<&str>) {
        clear_map(&self.meta, doctype);
        clear_map(&self.form, doctype);
        match self.is_table.write() {
            Ok(mut g) => *g = None,
            Err(p) => *p.into_inner() = None,
        }
    }
}

fn clear_map<V>(m: &RwLock<HashMap<String, V>>, doctype: Option<&str>) {
    let mut g = match m.write() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    match doctype {
        Some(dt) => {
            g.remove(dt);
        }
        None => g.clear(),
    }
}
