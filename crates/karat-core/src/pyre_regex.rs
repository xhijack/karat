//! `re.match`/`re.sub` Python lewat `fancy-regex` untuk pola yang lolos [`super::compile`] dan
//! [`super::Pattern::translate`] (M5 S23; dipindah dari `karat-desk` `www/redirect.rs` di G4-fix-j, K-M5-68 (1)):
//! satu fungsi build ([`PyRegex::new`]) dengan batas yang sama dipakai saat simpan Website Settings
//! (`website/doctype/website_settings/website_settings.py:validate_redirects`, lewat [`super::check_redirect`]) dan
//! saat request (`website/path_resolver.py:resolve_redirect`), jadi pola yang lolos simpan pasti bisa dievaluasi.
//!
//! Batas build: `delegate_size_limit` dan `delegate_dfa_size_limit` [`DELEGATE_SIZE_LIMIT`] dan
//! [`DELEGATE_DFA_SIZE_LIMIT`] (bawaan crate `regex`, ditulis eksplisit). Pengulangan berhitung yang NFA-nya
//! melewati batas itu (mis. `[\w.-]{1,255}` dan `slug/[\w-]{1,500}`: kelas `\w` Unicode ±700 rentang disalin per
//! iterasi, butuh 16-32 MiB NFA dan ±45 MB RSS per regex) dibangun ulang dengan pengulangan berhitung di mesin
//! backtracking `fancy-regex` (kelasnya didelegasikan sekali; < 1 MB, < 1 ms build), semantik sama (prioritas
//! backtracking = `sre`). Hasil kompilasi, termasuk kegagalannya, di-cache per teks pola ([`compiled`], G4D-2).

use super::{PyReError, TItem, Translate};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// `delegate_size_limit` (ukuran NFA `regex-automata` per delegasi): bawaan crate `regex` 10 MiB, eksplisit
/// supaya simpan dan request memakai angka yang sama.
pub const DELEGATE_SIZE_LIMIT: usize = 10 << 20;
/// `delegate_dfa_size_limit` (cache DFA malas per delegasi): bawaan crate `regex` 2 MiB.
pub const DELEGATE_DFA_SIZE_LIMIT: usize = 2 << 20;
/// `_MAXCACHE` `re` (`re/__init__.py`): cache dikosongkan saat penuh.
const MAX_CACHE: usize = 512;

/// Pola `re` Python yang sudah dikompilasi ke `fancy-regex`.
#[derive(Debug)]
pub struct PyRegex {
    re: fancy_regex::Regex,
    /// `(?:pola)(?!\G)` (dicari berjangkar; `\G...(?!\G)` keliru gagal di `fancy-regex` 0.21 lewat jalan pintas
    /// `at_start`): kecocokan tidak kosong berprioritas tertinggi yang mulai tepat di posisi pencarian
    /// (`must_advance` `sre` sesudah kecocokan kosong).
    nonempty: fancy_regex::Regex,
    pattern: super::Pattern,
}

fn runtime(e: fancy_regex::Error) -> PyReError {
    PyReError::Unsupported(format!("batas eksekusi fancy-regex: {e}"))
}

fn build(src: &str) -> Result<fancy_regex::Regex, PyReError> {
    fancy_regex::RegexBuilder::new(src)
        .delegate_size_limit(DELEGATE_SIZE_LIMIT)
        .delegate_dfa_size_limit(DELEGATE_DFA_SIZE_LIMIT)
        .optimize(false)
        .build()
        .map_err(|e| PyReError::Unsupported(format!("terjemahan regex ditolak fancy-regex: {e}")))
}

fn build_pair(translated: &str) -> Result<(fancy_regex::Regex, fancy_regex::Regex), PyReError> {
    Ok((
        build(translated)?,
        build(&format!("(?:{translated})(?!\\G)"))?,
    ))
}

impl PyRegex {
    /// `re.compile(pattern)` lalu terjemahan dan build `fancy-regex`; terjemahan yang tetap ditolak `fancy-regex`
    /// sesudah pengulangan berhitung dipindah ke mesin backtracking-nya di luar subset (D-4 S-WWW-13).
    pub fn new(pattern: &str) -> Result<Self, PyReError> {
        let pattern = super::compile(pattern)?;
        let translated = pattern.translate_with(Translate::default())?;
        let (re, nonempty) = match build_pair(&translated) {
            Ok(pair) => pair,
            Err(first) => {
                let vm = pattern.translate_with(Translate { counted_vm: true })?;
                if vm == translated {
                    return Err(first);
                }
                build_pair(&vm)?
            }
        };
        Ok(Self {
            re,
            nonempty,
            pattern,
        })
    }

    /// `re.match(pattern, text) is not None`: dicoba hanya di posisi 0 seperti `sre` (`pattern_match`); pencarian
    /// tanpa jangkar akan mencoba posisi lain dan bisa menghabiskan batas backtracking di posisi yang tidak pernah
    /// dicoba Python (`(a*)*foo$` pada `s/aaaa...`). `find_input`, bukan `is_match_input`: yang terakhir
    /// mengabaikan `anchored` untuk pola yang seluruhnya didelegasikan (`RegexImpl::Wrap`, `fancy-regex` 0.21).
    pub fn is_match(&self, text: &str) -> Result<bool, PyReError> {
        let input = fancy_regex::RegexInput::new(text).anchored(true);
        Ok(self.re.find_input(input).map_err(runtime)?.is_some())
    }

    /// `re.match(pattern, text)`: `Match.span(g)` setiap grup (offset byte UTF-8; `None` untuk grup yang tidak
    /// ikut), atau `None` bila tidak cocok.
    pub fn match_spans(&self, text: &str) -> Result<Option<Spans>, PyReError> {
        let input = fancy_regex::RegexInput::new(text).anchored(true);
        let Some(caps) = self.re.captures_input(input).map_err(runtime)? else {
            return Ok(None);
        };
        Ok(Some(
            (0..=self.pattern.groups)
                .map(|g| caps.get(g).map(|m| (m.start(), m.end())))
                .collect(),
        ))
    }

    /// `re.sub(pattern, repl, text)` (`_sre` `pattern_subx`).
    pub fn sub(&self, repl: &str, text: &str) -> Result<String, PyReError> {
        let template = if repl.contains('\\') {
            self.pattern.parse_template(repl)?
        } else {
            vec![TItem::Lit(repl.to_owned())]
        };
        let (mut out, mut last, mut pos, mut must_advance) = (String::new(), 0, 0, false);
        while pos <= text.len() {
            let Some(mut caps) = self.re.captures_from_pos(text, pos).map_err(runtime)? else {
                break;
            };
            if must_advance
                && caps
                    .get(0)
                    .is_some_and(|m| m.start() == pos && m.end() == pos)
            {
                // `sre` mencari kecocokan tidak kosong di `pos` dulu, baru maju satu karakter.
                let input = fancy_regex::RegexInput::new(text)
                    .from_pos(pos)
                    .anchored(true);
                match self.nonempty.captures_input(input).map_err(runtime)? {
                    Some(c) => caps = c,
                    None => {
                        let Some(c) = text[pos..].chars().next() else {
                            break;
                        };
                        (pos, must_advance) = (pos + c.len_utf8(), false);
                        continue;
                    }
                }
            }
            let Some(m) = caps.get(0) else { break };
            out.push_str(&text[last..m.start()]);
            for item in &template {
                match item {
                    TItem::Lit(s) => out.push_str(s),
                    TItem::Group(g) => out.push_str(caps.get(*g).map_or("", |g| g.as_str())),
                }
            }
            (last, pos, must_advance) = (m.end(), m.end(), m.start() == m.end());
        }
        out.push_str(&text[last..]);
        Ok(out)
    }
}

type Compiled = Result<Arc<PyRegex>, PyReError>;

/// `Match.span(g)` per grup, indeks 0 = seluruh kecocokan; `None` untuk grup yang tidak ikut.
pub type Spans = Vec<Option<(usize, usize)>>;

/// `re._compile` memakai cache; di sini cache proses per teks pola, termasuk hasil gagal (G4D-2: request Guest
/// tidak mengulang parse, terjemahan, dan build untuk aturan yang sama), dikosongkan di 512 entri seperti
/// `_MAXCACHE`. Teks pola menentukan hasilnya sepenuhnya, jadi versi Website Settings yang memuat pola yang sama
/// memakai entri yang sama dan pola baru mendapat entri baru (tanpa invalidasi).
pub fn compiled(pattern: &str) -> Compiled {
    static CACHE: OnceLock<Mutex<HashMap<String, Compiled>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Mutex::default);
    if let Some(hit) = cache.lock().ok().and_then(|c| c.get(pattern).cloned()) {
        return hit;
    }
    let result = PyRegex::new(pattern).map(Arc::new);
    if let Ok(mut c) = cache.lock() {
        if c.len() >= MAX_CACHE {
            c.clear();
        }
        c.insert(pattern.to_owned(), result.clone());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `$` Python = akhir teks atau sebelum `\n` terakhir; `re.sub` mengganti kecocokan kosong di akhir juga.
    #[test]
    fn semantik_sre() {
        let re = PyRegex::new("(.*)$").unwrap();
        assert_eq!(re.sub(r"/x/\1", "abc").unwrap(), "/x/abc/x/");
        assert_eq!(
            PyRegex::new("x*").unwrap().sub("-", "abxd").unwrap(),
            "-a-b--d-"
        );
        assert!(PyRegex::new("app$").unwrap().is_match("app\n").unwrap());
        assert!(!PyRegex::new("app$").unwrap().is_match("app\n\n").unwrap());
        assert!(!PyRegex::new("b").unwrap().is_match("ab").unwrap());
        // `re.match` hanya mencoba posisi 0: tidak ada backtracking eksponensial di posisi lain.
        let long = format!("s/{}", "a".repeat(255));
        assert!(!PyRegex::new("(a*)*foo$").unwrap().is_match(&long).unwrap());
    }

    /// `fancy-regex` 0.21 `optimize` menulis ulang pengulangan bersarang tanpa memperhatikan kuantor malas dan
    /// prioritas `sre` (`(x+?)*` jadi `(x+?)?`; `(?:x+(?:,x+)?)*` jadi `x+(?:,x+)*`; `x+(a?)??x*` kehilangan
    /// kemalasan tengah), jadi build mematikannya. Nilai harapan dari Python 3.14.8 (`re.match(...).span(g)`).
    #[test]
    fn tanpa_optimasi_fancy_regex() {
        let spans = |p: &str, x: &str| PyRegex::new(p).unwrap().match_spans(x).unwrap();
        assert_eq!(
            spans("(x+?)*", "xx"),
            Some(vec![Some((0, 2)), Some((1, 2))])
        );
        assert_eq!(spans("(?:x+(?:,x+)?)*", "x,x,x"), Some(vec![Some((0, 3))]));
        assert_eq!(spans("x+(a?)??x*", "xbx"), Some(vec![Some((0, 1)), None]));
        assert!(
            !PyRegex::new("(?:x+(?:,x+)?)*$")
                .unwrap()
                .is_match("x,x,x")
                .unwrap()
        );
    }

    /// Kegagalan ikut di-cache: panggilan kedua mengembalikan galat yang sama tanpa build ulang.
    #[test]
    fn cache_menyimpan_kegagalan() {
        let a = compiled("(?i)(a)\\1$");
        let b = compiled("(?i)(a)\\1$");
        assert!(matches!(a, Err(PyReError::Unsupported(_))), "{a:?}");
        assert_eq!(a.err(), b.err());
        let ok1 = compiled("app/(.*)$").unwrap();
        let ok2 = compiled("app/(.*)$").unwrap();
        assert!(Arc::ptr_eq(&ok1, &ok2));
    }
}
