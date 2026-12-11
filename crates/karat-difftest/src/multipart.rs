//! Body `multipart/form-data` untuk `Request.multipart` (H1, docs/m4/plan.md tahap S3, M4-D1).
//!
//! Dirakit manual tanpa crate: boundary deterministik (sama di kedua sisi dan antar-run, jadi `raw` request tidak
//! menjadi sumber selisih), baris `CRLF`, nama field dan nama berkas di-escape seperti algoritma
//! "multipart/form-data encoding" HTML yang dipakai browser (`"` → `%22`, CR → `%0D`, LF → `%0A`). Urutan bagian
//! bawaan mengikuti Desk `frappe/public/js/frappe/file_uploader/FileUploader.vue:upload_file` (berkas dulu, lalu
//! field); `fields_first: true` membalik urutan itu. Sisi server (Werkzeug `MultiPartParser`) mengurai body ini sama
//! seperti body dari browser.

use crate::scenario::{Multipart, MultipartFile};
use crate::template::{Vars, render_str, render_value};
use serde_json::Value;

/// Awal boundary. Diakhiri angka penanda bila (jarang) muncul di isi bagian, sampai tidak muncul lagi.
pub const BOUNDARY_BASE: &str = "----KaratDifftestBoundary7c1e94a0";

/// `Content-Type` bawaan bagian berkas (browser untuk berkas tanpa tipe yang dikenal).
pub const DEFAULT_FILE_TYPE: &str = "application/octet-stream";

/// Kesalahan merakit body multipart.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MultipartError {
    #[error("multipart.fields.{field}: {msg}")]
    Field { field: String, msg: String },
    #[error("multipart.files[{index}]: {msg}")]
    File { index: usize, msg: String },
}

/// Satu bagian siap rakit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    /// `Some` untuk bagian berkas.
    pub filename: Option<String>,
    pub content_type: Option<String>,
    pub data: Vec<u8>,
}

/// Body hasil rakitan dan nilai header `Content-Type`-nya.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoded {
    pub content_type: String,
    pub body: Vec<u8>,
}

/// Render `m` dengan variabel sisi lalu rakit body-nya.
pub fn build(m: &Multipart, vars: &Vars) -> Result<Encoded, MultipartError> {
    let mut fields = Vec::with_capacity(m.fields.len());
    for (name, v) in &m.fields {
        let rendered = render_value(v, vars).map_err(|e| MultipartError::Field {
            field: name.clone(),
            msg: e.to_string(),
        })?;
        fields.push(Part {
            name: name.clone(),
            filename: None,
            content_type: None,
            data: field_text(&rendered).into_bytes(),
        });
    }
    let mut files = Vec::with_capacity(m.files.len());
    for (index, f) in m.files.iter().enumerate() {
        files.push(file_part(f, vars).map_err(|msg| MultipartError::File { index, msg })?);
    }
    let parts: Vec<Part> = if m.fields_first {
        fields.into_iter().chain(files).collect()
    } else {
        files.into_iter().chain(fields).collect()
    };
    Ok(encode(&parts))
}

/// Nilai field seperti `FormData.append`: string apa adanya, nilai lain `JSON.stringify` (sama dengan `form`).
fn field_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn file_part(f: &MultipartFile, vars: &Vars) -> Result<Part, String> {
    let filename = render_str(&f.filename, vars).map_err(|e| format!("filename: {e}"))?;
    let data = match (&f.content, &f.content_hex) {
        (Some(c), None) => render_str(c, vars)
            .map_err(|e| format!("content: {e}"))?
            .into_bytes(),
        (None, Some(h)) => decode_hex(h).map_err(|e| format!("content_hex: {e}"))?,
        _ => return Err("pilih tepat satu dari content, content_hex".to_owned()),
    };
    Ok(Part {
        name: f.field.clone(),
        filename: Some(filename),
        content_type: Some(
            f.content_type
                .clone()
                .unwrap_or_else(|| DEFAULT_FILE_TYPE.to_owned()),
        ),
        data,
    })
}

/// Heksadesimal (spasi dan baris baru diabaikan) ke byte.
pub fn decode_hex(text: &str) -> Result<Vec<u8>, String> {
    let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !digits.len().is_multiple_of(2) {
        return Err("jumlah digit ganjil".to_owned());
    }
    let nib = |b: u8| -> Result<u8, String> {
        match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            b'A'..=b'F' => Ok(b - b'A' + 10),
            _ => Err(format!("bukan digit heksadesimal: {:?}", char::from(b))),
        }
    };
    digits
        .chunks(2)
        .map(|p| Ok((nib(p[0])? << 4) | nib(p[1])?))
        .collect()
}

/// Escape nama field/berkas di `Content-Disposition` (HTML "multipart/form-data encoding algorithm").
pub fn escape_name(s: &str) -> String {
    s.replace('"', "%22")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// Boundary yang tidak muncul di isi bagian mana pun.
pub fn boundary_for(parts: &[Part]) -> String {
    let collides = |b: &str| {
        let needle = format!("--{b}");
        parts
            .iter()
            .any(|p| contains(&p.data, needle.as_bytes()) || p.name.contains(&needle))
    };
    let mut b = BOUNDARY_BASE.to_owned();
    let mut n = 0u32;
    while collides(&b) {
        n += 1;
        b = format!("{BOUNDARY_BASE}{n}");
    }
    b
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

/// Rakit body dari bagian-bagian berurutan.
pub fn encode(parts: &[Part]) -> Encoded {
    let boundary = boundary_for(parts);
    let mut body = Vec::new();
    for p in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        let mut disp = format!(
            "Content-Disposition: form-data; name=\"{}\"",
            escape_name(&p.name)
        );
        if let Some(f) = &p.filename {
            disp.push_str(&format!("; filename=\"{}\"", escape_name(f)));
        }
        body.extend_from_slice(disp.as_bytes());
        body.extend_from_slice(b"\r\n");
        if let Some(ct) = &p.content_type {
            body.extend_from_slice(format!("Content-Type: {ct}\r\n").as_bytes());
        }
        body.extend_from_slice(b"\r\n");
        body.extend_from_slice(&p.data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Encoded {
        content_type: format!("multipart/form-data; boundary={boundary}"),
        body,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn vars() -> Vars {
        let mut v = Vars::new();
        v.insert("uniq".into(), json!("u17"));
        v
    }

    #[test]
    fn body_deterministik_berkas_dulu_seperti_desk() {
        let m: Multipart = serde_yaml_ng::from_str(
            r#"
fields: { is_private: 1, folder: Home, doctype: KT Simple, extra: { a: [1] } }
files:
  - { field: file, filename: "e2e-${uniq}.txt", content: "isi ${uniq}\n", content_type: text/plain }
"#,
        )
        .unwrap();
        let a = build(&m, &vars()).unwrap();
        let b = build(&m, &vars()).unwrap();
        assert_eq!(a, b);
        assert_eq!(
            a.content_type,
            format!("multipart/form-data; boundary={BOUNDARY_BASE}")
        );
        let text = String::from_utf8(a.body).unwrap();
        let bd = format!("--{BOUNDARY_BASE}");
        let expected = format!(
            "{bd}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"e2e-u17.txt\"\r\n\
             Content-Type: text/plain\r\n\r\nisi u17\n\r\n\
             {bd}\r\nContent-Disposition: form-data; name=\"is_private\"\r\n\r\n1\r\n\
             {bd}\r\nContent-Disposition: form-data; name=\"folder\"\r\n\r\nHome\r\n\
             {bd}\r\nContent-Disposition: form-data; name=\"doctype\"\r\n\r\nKT Simple\r\n\
             {bd}\r\nContent-Disposition: form-data; name=\"extra\"\r\n\r\n{{\"a\":[1]}}\r\n\
             {bd}--\r\n"
        );
        assert_eq!(text, expected);
    }

    #[test]
    fn fields_first_dan_tipe_bawaan() {
        let m: Multipart = serde_yaml_ng::from_str(
            "fields_first: true\nfields: { method: frappe.handler.ping }\nfiles: [{ field: file, filename: a.bin, content_hex: '00ff 10' }]\n",
        )
        .unwrap();
        let e = build(&m, &vars()).unwrap();
        let bd = format!("--{BOUNDARY_BASE}");
        let mut want = format!(
            "{bd}\r\nContent-Disposition: form-data; name=\"method\"\r\n\r\nfrappe.handler.ping\r\n\
             {bd}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.bin\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n"
        )
        .into_bytes();
        want.extend_from_slice(&[0x00, 0xff, 0x10]);
        want.extend_from_slice(format!("\r\n{bd}--\r\n").as_bytes());
        assert_eq!(e.body, want);
    }

    #[test]
    fn escape_nama_berkas_seperti_browser() {
        assert_eq!(escape_name("a\"b\r\nc.txt"), "a%22b%0D%0Ac.txt");
        assert_eq!(escape_name("ü ñ;=.txt"), "ü ñ;=.txt");
        let e = encode(&[Part {
            name: "fi\"le".into(),
            filename: Some("x\ny\".txt".into()),
            content_type: Some("text/plain".into()),
            data: b"z".to_vec(),
        }]);
        let text = String::from_utf8(e.body).unwrap();
        assert!(
            text.contains("name=\"fi%22le\"; filename=\"x%0Ay%22.txt\""),
            "{text}"
        );
    }

    #[test]
    fn boundary_menghindari_isi() {
        let part = |data: &str| Part {
            name: "f".into(),
            filename: None,
            content_type: None,
            data: data.as_bytes().to_vec(),
        };
        let clash = format!("x--{BOUNDARY_BASE}y");
        let e = encode(&[part(&clash)]);
        assert_eq!(
            e.content_type,
            format!("multipart/form-data; boundary={BOUNDARY_BASE}1")
        );
        let both = format!("--{BOUNDARY_BASE}--{BOUNDARY_BASE}1");
        assert_eq!(boundary_for(&[part(&both)]), format!("{BOUNDARY_BASE}2"));
    }

    #[test]
    fn hex_dan_kesalahan() {
        assert_eq!(decode_hex("89 50 4e 47\n0d0A").unwrap(), b"\x89PNG\r\n");
        assert!(decode_hex("abc").is_err());
        assert!(decode_hex("zz").is_err());
        let m: Multipart = serde_yaml_ng::from_str(
            "files: [{ field: file, filename: a, content: x, content_hex: '00' }]",
        )
        .unwrap();
        assert_eq!(
            build(&m, &vars()).unwrap_err(),
            MultipartError::File {
                index: 0,
                msg: "pilih tepat satu dari content, content_hex".into()
            }
        );
        let m: Multipart = serde_yaml_ng::from_str("fields: { a: '${belum}' }").unwrap();
        assert!(matches!(
            build(&m, &vars()).unwrap_err(),
            MultipartError::Field { .. }
        ));
    }
}
