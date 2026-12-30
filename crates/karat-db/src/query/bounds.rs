//! Limits of one query (K-M6-36, DEV-83; the thresholds are in [`karat_core::limits`]). The guards sit where a query
//! part is formed from client input, before its condition tree or expression is assembled: the sea-query SQL writer,
//! `Drop`, and `clone` all recurse into that tree, and an exhausted stack kills the whole process.

use super::{QueryError, QueryResult};
use karat_core::limits::QUERY_PARTS;
use karat_core::{ExcType, FrappeError};
use serde_json::Value as Json;

/// Python's `RecursionError`: the tree depth is above the limit.
pub(crate) fn too_deep() -> QueryError {
    QueryError::Limit(Box::new(FrappeError::new(
        ExcType::RecursionError,
        "maximum recursion depth exceeded",
    )))
}

/// The query, or the copies of its result, is larger than its budget.
pub(crate) fn too_large() -> QueryError {
    QueryError::Limit(Box::new(FrappeError::throw(
        ExcType::ValidationError,
        crate::too_large_message(),
    )))
}

/// Remaining [`QUERY_PARTS`] budget of one group of query parts.
pub(crate) struct Parts(usize);

impl Default for Parts {
    fn default() -> Self {
        Parts(QUERY_PARTS)
    }
}

impl Parts {
    /// Use `n` parts; an exhausted budget rejects the whole query.
    pub(crate) fn take(&mut self, n: usize) -> QueryResult<()> {
        match self.0.checked_sub(n) {
            Some(rest) => {
                self.0 = rest;
                Ok(())
            }
            None => Err(too_large()),
        }
    }

    /// Use as many parts as there are values in `v` (list elements and dict values, nested). However large `v` is, it
    /// is only walked until the budget runs out.
    pub(crate) fn take_values(&mut self, v: &Json) -> QueryResult<()> {
        let mut open = Vec::new();
        let mut next = Some(v);
        while let Some(v) = next {
            match v {
                Json::Array(items) => {
                    self.take(items.len())?;
                    open.extend(items.iter().filter(|x| x.is_array() || x.is_object()));
                }
                Json::Object(map) => {
                    self.take(map.len())?;
                    open.extend(map.values().filter(|x| x.is_array() || x.is_object()));
                }
                _ => {}
            }
            next = open.pop();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
