//! Random source. Port of `frappe/__init__.py:generate_hash` (`secrets.token_hex(ceil(length / 2))[:length]`).

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, thiserror::Error)]
#[error("the OS random source failed: {0}")]
pub struct RandomError(String);

/// `frappe.generate_hash(length=56)`: lower-case hex from the OS CSPRNG. For secrets (sid, CSRF token).
pub fn generate_hash(length: usize) -> Result<String, RandomError> {
    let mut buf = vec![0u8; length.div_ceil(2)];
    getrandom::fill(&mut buf).map_err(|e| RandomError(e.to_string()))?;
    let mut s = hex(&buf);
    s.truncate(length);
    Ok(s)
}

/// `__frappe_exc_id`: 56 hex. Not a secret; if the CSPRNG fails (does not happen on Linux), it falls back to a process
/// counter so that `msgprint` still cannot fail, like upstream.
pub fn exc_id() -> String {
    static FALLBACK: AtomicU64 = AtomicU64::new(1);
    generate_hash(56).unwrap_or_else(|_| {
        let n = FALLBACK.fetch_add(1, Ordering::Relaxed);
        format!("{n:056x}")
    })
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(char::from(DIGITS[usize::from(b >> 4)]));
        s.push(char::from(DIGITS[usize::from(b & 0xf)]));
    }
    s
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn length_and_alphabet() {
        let h = generate_hash(56).unwrap();
        assert_eq!(h.len(), 56);
        assert!(
            h.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_eq!(generate_hash(7).unwrap().len(), 7);
        assert_ne!(exc_id(), exc_id());
    }
}
