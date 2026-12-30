//! Output of the migrate commands: stdout, or a buffer for tests.

use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};

/// Destination of `print()` in the migrate steps.
#[derive(Debug, Clone, Default)]
pub struct Output(Option<Arc<Mutex<String>>>);

impl Output {
    pub fn stdout() -> Self {
        Self(None)
    }

    /// Keeps the text instead of printing it; read it with [`Output::text`].
    pub fn capture() -> Self {
        Self(Some(Arc::default()))
    }

    /// `print(text)`.
    pub fn line(&self, text: impl AsRef<str>) {
        self.write(&format!("{}\n", text.as_ref()));
    }

    /// `sys.stdout.write(text)` and then `flush()`. A reader that closes the pipe does not stop the migrate.
    pub fn write(&self, text: &str) {
        match &self.0 {
            None => {
                let mut out = std::io::stdout();
                let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
            }
            Some(buf) => buf
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push_str(text),
        }
    }

    /// The text buffered so far; empty for stdout.
    pub fn text(&self) -> String {
        self.0.as_ref().map_or_else(String::new, |buf| {
            buf.lock().unwrap_or_else(PoisonError::into_inner).clone()
        })
    }
}
