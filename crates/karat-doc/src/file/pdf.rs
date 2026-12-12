//! `utils/pdf.py:pdf_contains_js` (486-541) tanpa pypdf (U5 b, DEV-36): pemindai token PDF minimal. Kunci `/JS`
//! di objek mana pun di luar string dan stream dianggap JavaScript; token nama didekode `#xx` dulu seperti
//! `pypdf.generic.NameObject.unnumber` (`/J#53`, `/#4AS` = `/JS`, review G2 C-3). Beda dari pypdf (DEV-36): objek di dalam
//! object stream terkompresi (`/ObjStm`) tidak dipindai, pengecualian `/Parent` tidak berlaku (kunci `/JS` di objek
//! yang hanya terjangkau lewat `/Parent` ikut terdeteksi), dan PDF terenkripsi tidak dikenali.

/// True bila ada kunci `/JS` (token nama persis sesudah dekode `#xx`, bukan awalan `/JSON`).
pub fn pdf_contains_js(bytes: &[u8]) -> bool {
    let mut i = 0usize;
    let n = bytes.len();
    while i < n {
        match bytes[i] {
            b'%' => {
                while i < n && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    i += 1;
                }
            }
            b'(' => i = skip_string(bytes, i),
            b'/' => {
                let start = i + 1;
                let mut j = start;
                while j < n && !is_delim(bytes[j]) {
                    j += 1;
                }
                if unnumber(&bytes[start..j]) == b"JS" {
                    return true;
                }
                i = j;
                continue;
            }
            b's' if bytes[i..].starts_with(b"stream") && (i == 0 || is_delim(bytes[i - 1])) => {
                // Lompati isi stream sampai `endstream`.
                match find(bytes, i + 6, b"endstream") {
                    Some(e) => i = e + 9,
                    None => return false,
                }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

/// `NameObject.unnumber`: setiap `#` diikuti dua digit heksadesimal menjadi byte itu; `#` lain dibiarkan. Hasil
/// dekode tidak didekode ulang (`#2353` = `#53`, bukan `S`).
fn unnumber(name: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len());
    let mut i = 0;
    while i < name.len() {
        let hex = |k: usize| name.get(k).and_then(|c| char::from(*c).to_digit(16));
        match (name[i], hex(i + 1), hex(i + 2)) {
            (b'#', Some(hi), Some(lo)) => {
                out.push(u8::try_from(hi * 16 + lo).unwrap_or(0));
                i += 3;
            }
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn is_delim(c: u8) -> bool {
    matches!(
        c,
        b' ' | b'\t'
            | b'\r'
            | b'\n'
            | b'\x0c'
            | b'\0'
            | b'('
            | b')'
            | b'<'
            | b'>'
            | b'['
            | b']'
            | b'{'
            | b'}'
            | b'/'
            | b'%'
    )
}

/// Indeks setelah string literal `( ... )` (kurung bersarang, escape `\`).
fn skip_string(b: &[u8], start: usize) -> usize {
    let mut depth = 0usize;
    let mut i = start;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    b.len()
}

fn find(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kunci_js_di_luar_string_dan_stream() {
        assert!(pdf_contains_js(
            b"%PDF-1.4\n1 0 obj << /OpenAction << /S /JavaScript /JS (app.alert(1)) >> >> endobj"
        ));
        assert!(!pdf_contains_js(
            b"%PDF-1.4\n1 0 obj << /Title (x /JS y) /JSON 1 >> endobj"
        ));
        assert!(!pdf_contains_js(
            b"%PDF-1.4\n1 0 obj << /Length 5 >> stream\n/JS 1\nendstream endobj"
        ));
        assert!(!pdf_contains_js(b"%PDF-1.4 % /JS komentar\n"));
    }

    /// Review G2 C-3: nama ber-escape `#xx` (PDF 1.2+) didekode seperti pypdf sebelum dibandingkan.
    #[test]
    fn nama_ber_escape_didekode() {
        for name in ["/J#53", "/#4AS", "/#4a#53", "/#4A#53"] {
            let pdf = format!(
                "%PDF-1.4\n1 0 obj << /OpenAction << /S /JavaScript {name} (app.alert(1)) >> >> endobj"
            );
            assert!(pdf_contains_js(pdf.as_bytes()), "{name}");
        }
        for name in ["/J#5", "/J#5G", "/JS#20", "/J#2353", "/#JS"] {
            let pdf = format!(
                "%PDF-1.4\n1 0 obj << /OpenAction << /S /JavaScript {name} (x) >> >> endobj"
            );
            assert!(!pdf_contains_js(pdf.as_bytes()), "{name}");
        }
        assert_eq!(unnumber(b"a#20b#2"), b"a b#2");
        assert_eq!(unnumber(b"#2353"), b"#53");
    }

    /// Berkas uji reviewer G2 (`mkpdf.py`): OpenAction ke kamus `/S /JavaScript` dengan kunci `/JS` polos dan
    /// ber-escape; pypdf 6.21.4 oracle mendeteksi ketiganya.
    #[test]
    fn pdf_reviewer_g2() {
        let pdf = |js_key: &str| {
            format!(
                "%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R /OpenAction 4 0 R >>\nendobj\n2 0 obj\n<< /Type \
                 /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 \
                 10] >>\nendobj\n4 0 obj\n<< /S /JavaScript {js_key} (app.alert\\(1\\)) >>\nendobj\ntrailer\n<< \
                 /Root 1 0 R >>\n%%EOF\n"
            )
        };
        assert!(pdf_contains_js(pdf("/JS").as_bytes()));
        assert!(pdf_contains_js(pdf("/J#53").as_bytes()));
        assert!(pdf_contains_js(pdf("/#4AS").as_bytes()));
        assert!(!pdf_contains_js(pdf("/JSX").as_bytes()));
    }
}
