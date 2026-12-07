//! Wadah state per site bertipe (cache meta, store sesi, dll.) tanpa membuat karat-core bergantung pada
//! crate pemiliknya. Kunci = tipe. NFR-8: setiap site punya wadah sendiri, jadi cache terisolasi.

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
    /// Ambil state bertipe `T`, buat dengan `Default` bila belum ada.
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
    fn sama_untuk_tipe_sama() {
        let ext = Extensions::default();
        let a = ext.get_or_default::<Mutex<Vec<u8>>>();
        a.lock().unwrap().push(1);
        let b = ext.get_or_default::<Mutex<Vec<u8>>>();
        assert_eq!(*b.lock().unwrap(), vec![1]);
    }
}
