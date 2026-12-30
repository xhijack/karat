//! Python's `getpass.getpass(prompt)` (`Lib/getpass.py:unix_getpass`, the oracle's Python 3.14) for the CLI password
//! prompts (G4C-4, K-M5-76): `set-admin-password` (`frappe/commands/site.py:set_user_password`), `drop-site` and
//! `restore` (`frappe/database/mariadb/setup_db.py:get_root_connection`, `getpass("MySQL root password: ")`).
//!
//! Upstream order: (1) read and write `/dev/tty` directly without echo; (2) if `/dev/tty` cannot be opened (a process
//! without a controlling terminal: `docker exec` without `-t`, `setsid`, CI), stdin without echo if stdin is a terminal
//! (`termios.tcgetattr` succeeds), with the prompt on stderr; (3) otherwise `fallback_getpass`: `GetPassWarning` and
//! "Warning: Password input may be echoed." to stderr, the prompt to stderr, then one line of stdin (the trailing `\n`
//! is dropped, exhausted stdin = `EOFError`), then `\n` to stderr. Before G4-fix-j Karat only used
//! `rpassword::prompt_password` (always `/dev/tty`), so a password sent through a pipe failed with "/dev/tty: No such
//! device or address".
//!
//! The upstream `warnings.warn` text contains the path and line number of `getpass.py` and its source line; Karat
//! prints only the class and the message (`GetPassWarning: Can not control echo on the terminal.`).

use crate::CliError;
use std::io::{BufRead, IsTerminal, Write};

/// A `getpass` error.
#[derive(Debug)]
pub enum GetpassError {
    /// `EOFError` (`_raw_input`: `input.readline()` is empty).
    Eof,
    /// A read/write error of the terminal or stdin.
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
            // The upstream `EOFError` traceback, exit 1 (exit 2 of `CommandFailed` is for usage errors).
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

/// `fallback_getpass(prompt, sys.stderr)` and then `stream.write('\n')` (`unix_getpass`).
pub fn fallback(
    prompt: &str,
    input: &mut impl BufRead,
    err: &mut impl Write,
) -> Result<String, GetpassError> {
    // A stderr write error is ignored like for other diagnostic messages; the input is still read.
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
    fn fallback_matches_python() {
        let mut err = Vec::new();
        let got = fallback("P: ", &mut "ra\u{e9}hasia \r\nlain\n".as_bytes(), &mut err).unwrap();
        // Only the trailing `\n` is dropped (`line[:-1]`), spaces and `\r` stay.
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
