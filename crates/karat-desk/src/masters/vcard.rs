//! `Contact.get_vcard().serialize()` (`contacts/doctype/contact/contact.py`): a vCard 3.0 as `vobject` 0.9.9 writes
//! it, with the lines sorted by property name.

use karat_core::Document;
use karat_doc::pyval::{cstr, truthy};

/// The line folding limit, in bytes.
const LINE_LENGTH: usize = 75;

pub fn serialize(contact: &Document) -> String {
    let text = |field: &str| contact.get(field).map(cstr).unwrap_or_default();
    let rows = |table: &str| contact.children.get(table).into_iter().flatten();
    let cell = |row: &Document, field: &str| row.get(field).map(cstr).unwrap_or_default();
    let on = |row: &Document, field: &str| row.get(field).is_some_and(truthy);

    let mut lines = vec!["BEGIN:VCARD".to_owned(), "VERSION:3.0".to_owned()];
    for row in rows("email_ids") {
        let kind = if on(row, "is_primary") {
            ";TYPE=pref"
        } else {
            ""
        };
        lines.push(format!("EMAIL{kind}:{}", escape(&cell(row, "email_id"))));
    }
    lines.push(format!("FN:{}", escape(&text("full_name"))));
    // Family name, given name, middle name; honorific prefix and suffix are not set.
    let name = ["last_name", "first_name", "middle_name"].map(|f| escape(&text(f)));
    lines.push(format!("N:{};;", name.join(";")));
    let org = ["company_name", "department"].map(|f| escape(&text(f)));
    let org: Vec<String> = org.into_iter().filter(|o| !o.is_empty()).collect();
    if !org.is_empty() {
        lines.push(format!("ORG:{}", org.join(";")));
    }
    for row in rows("phone_nos") {
        let kind = if on(row, "is_primary_mobile_no") {
            ";TYPE=cell"
        } else if on(row, "is_primary_phone") {
            ";TYPE=home"
        } else {
            ""
        };
        lines.push(format!("TEL{kind}:{}", escape(&cell(row, "phone"))));
    }
    let title = text("designation");
    if !title.is_empty() {
        lines.push(format!("TITLE:{}", escape(&title)));
    }
    lines.push("END:VCARD".to_owned());

    let mut out = String::new();
    for line in lines {
        fold(&mut out, &line);
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\\n")
        .replace(['\n', '\r'], "\\n")
}

/// `foldOneLine`: a line under 75 characters is written whole; otherwise it is folded per 75 bytes without
/// splitting a character.
fn fold(out: &mut String, line: &str) {
    if line.chars().count() < LINE_LENGTH {
        out.push_str(line);
    } else {
        let mut width = 0;
        for c in line.chars() {
            if width + c.len_utf8() > LINE_LENGTH {
                out.push_str("\r\n ");
                width = 1;
            }
            out.push(c);
            width += c.len_utf8();
        }
    }
    out.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::Value;

    fn row(values: &[(&str, &str)]) -> Document {
        let mut doc = Document::new("");
        for (field, value) in values {
            doc.set(*field, Value::from(*value));
        }
        doc
    }

    /// Output of `vobject` on the v16.63.1 oracle for the same content.
    #[test]
    fn matches_vobject() {
        let mut contact = row(&[
            ("full_name", "A; B, C\\D\nE"),
            ("first_name", "A; B, C\\D"),
            ("middle_name", "x,y;z"),
            ("last_name", "D\nE"),
            ("designation", "Kepala, Bagian; \\ Gudang\r\nDua"),
            ("company_name", "PT A, B; C"),
            ("department", "IT\\Ops\nX"),
        ]);
        let emails = vec![
            row(&[("email_id", "a@x.id"), ("is_primary", "1")]),
            row(&[("email_id", "b@x.id")]),
        ];
        let phones = vec![
            row(&[("phone", "+62 1"), ("is_primary_phone", "1")]),
            row(&[("phone", "+62 2"), ("is_primary_mobile_no", "1")]),
            row(&[
                ("phone", "+62 3"),
                ("is_primary_phone", "1"),
                ("is_primary_mobile_no", "1"),
            ]),
            row(&[("phone", "+62 4")]),
        ];
        contact.children.insert("email_ids".into(), emails);
        contact.children.insert("phone_nos".into(), phones);
        let want = "BEGIN:VCARD\r\nVERSION:3.0\r\nEMAIL;TYPE=pref:a@x.id\r\nEMAIL:b@x.id\r\n\
                    FN:A\\; B\\, C\\\\D\\nE\r\nN:D\\nE;A\\; B\\, C\\\\D;x\\,y\\;z;;\r\n\
                    ORG:PT A\\, B\\; C;IT\\\\Ops\\nX\r\nTEL;TYPE=home:+62 1\r\nTEL;TYPE=cell:+62 2\r\n\
                    TEL;TYPE=cell:+62 3\r\nTEL:+62 4\r\nTITLE:Kepala\\, Bagian\\; \\\\ Gudang\\nDua\r\nEND:VCARD\r\n";
        assert_eq!(serialize(&contact), want);
    }

    #[test]
    fn long_lines_are_folded() {
        let (x, y) = ("x".repeat(72), "y".repeat(80));
        let name = format!("{x}\u{e9}{y}");
        let folded = serialize(&row(&[("full_name", &name), ("first_name", " ")]));
        let (a, b) = ("y".repeat(72), "y".repeat(8));
        let want = format!(
            "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:{x}\r\n \u{e9}{a}\r\n {b}\r\nN:; ;;;\r\nEND:VCARD\r\n"
        );
        assert_eq!(folded, want);

        // 63 characters, but 183 bytes.
        let name = "\u{65e5}\u{672c}".repeat(30);
        let whole = serialize(&row(&[("full_name", &name)]));
        assert!(whole.contains(&format!("FN:{name}\r\n")));
    }
}
