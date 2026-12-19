//! `getpass.getpass(prompt)` Python (`Lib/getpass.py:unix_getpass`, Python 3.14 oracle) untuk prompt sandi CLI
//! (G4C-4, K-M5-76): `set-admin-password` (`frappe/commands/site.py:set_user_password`), `drop-site` dan `restore`
//! (`frappe/database/mariadb/setup_db.py:get_root_connection`, `getpass("MySQL root password: ")`).
//!
//! Urutan upstream: (1) baca dan tulis langsung `/dev/tty` tanpa echo; (2) bila `/dev/tty` tidak bisa dibuka
//! (proses tanpa terminal pengendali: `docker exec` tanpa `-t`, `setsid`, CI), stdin tanpa echo bila stdin terminal
//! (`termios.tcgetattr` berhasil) dengan prompt ke stderr; (3) selain itu `fallback_getpass`: `GetPassWarning` dan
//! "Warning: Password input may be echoed." ke stderr, prompt ke stderr, lalu satu baris stdin (`\n` akhir dibuang,
//! stdin habis = `EOFError`), lalu `\n` ke stderr. Sebelum G4-fix-j Karat hanya memakai `rpassword::prompt_password`
//! (selalu `/dev/tty`), sehingga sandi yang disalurkan lewat pipa gagal dengan "/dev/tty: No such device or address".
//!
//! Teks peringatan `warnings.warn` upstream memuat path dan nomor baris `getpass.py` serta baris sumbernya; Karat
//! mencetak kelas dan pesannya saja (`GetPassWarning: Can not control echo on the terminal.`).

use crate::CliError;
use std::io::{BufRead, IsTerminal, Write};

/// Galat `getpass`.
#[derive(Debug)]
pub enum GetpassError {
    /// `EOFError` (`_raw_input`: `input.readline()` kosong).
    Eof,
    /// Galat baca/tulis terminal atau stdin.
    Io(std::io::Error),
}

impl std::fmt::Display for GetpassError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GetpassError::Eof => f.write_str("EOFError"),
            GetpassError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for GetpassError {}

impl From<GetpassError> for CliError {
    fn from(e: GetpassError) -> Self {
        match e {
            // Traceback `EOFError` upstream, exit 1 (`CommandFailed` exit 2 milik galat pemakaian).
            GetpassError::Eof => CliError::Io {
                path: "<stdin>".into(),
                source: std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "EOFError"),
            },
            GetpassError::Io(source) => CliError::Io {
                path: "/dev/tty".into(),
                source,
            },
        }
    }
}

/// `getpass.getpass(prompt)`.
pub fn getpass(prompt: &str) -> Result<String, GetpassError> {
    if std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .is_ok()
    {
        return rpassword::prompt_password(prompt).map_err(GetpassError::Io);
    }
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        let config = rpassword::ConfigBuilder::new()
            .input_file_path("/dev/stdin")
            .output_writer(std::io::stderr())
            .build();
        return rpassword::prompt_password_with_config(prompt, config).map_err(GetpassError::Io);
    }
    fallback(prompt, &mut stdin.lock(), &mut std::io::stderr())
}

/// `fallback_getpass(prompt, sys.stderr)` lalu `stream.write('\n')` (`unix_getpass`).
pub fn fallback(
    prompt: &str,
    input: &mut impl BufRead,
    err: &mut impl Write,
) -> Result<String, GetpassError> {
    // Galat tulis stderr diabaikan seperti pesan diagnostik lain; masukan tetap dibaca.
    let _ = writeln!(err, "GetPassWarning: Can not control echo on the terminal.");
    let _ = writeln!(err, "Warning: Password input may be echoed.");
    let _ = write!(err, "{prompt}");
    let _ = err.flush();
    let mut line = String::new();
    if input.read_line(&mut line).map_err(GetpassError::Io)? == 0 {
        return Err(GetpassError::Eof);
    }
    if line.ends_with('\n') {
        line.pop();
    }
    let _ = writeln!(err);
    let _ = err.flush();
    Ok(line)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn fallback_seperti_python() {
        let mut err = Vec::new();
        let got = fallback("P: ", &mut "ra\u{e9}hasia \r\nlain\n".as_bytes(), &mut err).unwrap();
        // Hanya `\n` akhir yang dibuang (`line[:-1]`), spasi dan `\r` tetap.
        assert_eq!(got, "ra\u{e9}hasia \r");
        assert_eq!(
            String::from_utf8(err).unwrap(),
            "GetPassWarning: Can not control echo on the terminal.\nWarning: Password input may be echoed.\nP: \n"
        );
        let mut err = Vec::new();
        assert_eq!(fallback("P: ", &mut "x".as_bytes(), &mut err).unwrap(), "x");
        assert!(matches!(
            fallback("P: ", &mut "".as_bytes(), &mut Vec::new()),
            Err(GetpassError::Eof)
        ));
        let e: CliError = GetpassError::Eof.into();
        assert_eq!(
            (e.exit_code(), e.to_string()),
            (1, "<stdin>: EOFError".to_owned())
        );
    }
}
