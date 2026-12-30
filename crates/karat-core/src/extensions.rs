//! Container of typed per-site state (meta cache, session store, etc.) that does not make karat-core depend on
//! the crate that owns it. Key = type. NFR-8: every site has its own container, so caches are isolated.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

#[derive(Default)]
pub struct Extensions {
    map: RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
}

impl std::fmt::Debug for Extensions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.map.read().map(|m| m.len()).unwrap_or(0);
        f.debug_struct("Extensions").field("len", &n).finish()
    }
}

impl Extensions {
    /// Get the state of type `T`, create it with `Default` if it does not exist yet.
    pub fn get_or_default<T: Default + Send + Sync + 'static>(&self) -> Arc<T> {
        let id = TypeId::of::<T>();
        if let Ok(map) = self.map.read()
            && let Some(found) = map.get(&id).cloned()
            && let Ok(typed) = found.downcast::<T>()
        {
            return typed;
        }
        let mut map = match self.map.write() {
            Ok(m) => m,
            Err(poisoned) => poisoned.into_inner(),
        };
        let entry = map
            .entry(id)
            .or_insert_with(|| Arc::new(T::default()) as Arc<dyn Any + Send + Sync>)
            .clone();
        entry
            .downcast::<T>()
            .unwrap_or_else(|_| Arc::new(T::default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn same_for_same_type() {
        let ext = Extensions::default();
        let a = ext.get_or_default::<Mutex<Vec<u8>>>();
        a.lock().unwrap().push(1);
        let b = ext.get_or_default::<Mutex<Vec<u8>>>();
        assert_eq!(*b.lock().unwrap(), vec![1]);
    }
}
