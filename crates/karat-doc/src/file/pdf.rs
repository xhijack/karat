//! `utils/pdf.py:pdf_contains_js` (486-541) tanpa pypdf (U5 b, DEV-36): pemindai token PDF minimal. Kunci `/JS`
//! di objek mana pun di luar string dan stream dianggap JavaScript. Beda dari pypdf (DEV-36): objek di dalam
//! object stream terkompresi (`/ObjStm`) tidak dipindai, pengecualian `/Parent` tidak berlaku (kunci `/JS` di objek
//! yang hanya terjangkau lewat `/Parent` ikut terdeteksi), dan PDF terenkripsi tidak dikenali.

/// True bila ada kunci `/JS` (token nama persis, bukan awalan `/JSON`).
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
                if &bytes[start..j] == b"JS" {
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
}
