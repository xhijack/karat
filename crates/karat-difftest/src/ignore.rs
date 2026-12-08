//! `ignore` per langkah: key body yang dibuang dari KEDUA sisi sebelum perbandingan, juga pada self-check.
//!
//! Dipakai hanya untuk ketidakdeterministikan oracle yang terbukti dan terdaftar di docs/deviations.md (mis.
//! DEV-22: `links[*].added` di v2 meta hanya dari worker yang baru membangun FormMeta). Berbeda dengan `deviation`
//! yang memaafkan seluruh selisih langkah, `ignore` hanya menghapus path yang disebut; sisa `body` dan `raw`
//! tetap dibandingkan ketat (temuan review M2 RULE2-0, RULE2-2).
//!
//! Path wajib berakar `body` dan berakhir di key objek (`[*]` boleh di tengah). `raw` ikut dibersihkan: member
//! JSON yang cocok dipotong dari teks asli beserta pemisah komanya, sehingga format byte lain (spasi, escape,
//! urutan key) tetap dibandingkan apa adanya.

use crate::path::{ExpectPath, Root, Seg};
use serde_json::Value;

/// Path `ignore` yang sah: akar `body`, segmen terakhir key objek, tanpa `$keys`/`$len`.
pub fn valid_path(p: &ExpectPath) -> bool {
    p.root == Root::Body && !p.is_derived() && matches!(p.segs.last(), Some(Seg::Key(_)))
}

/// Hapus semua `paths` (berakar `body`, berakhir `Seg::Key`) dari `doc["body"]` dan `doc["raw"]`.
pub fn apply(doc: &mut Value, paths: &[ExpectPath]) {
    if paths.is_empty() {
        return;
    }
    for p in paths {
        let Some((Seg::Key(last), parent)) = p.segs.split_last() else {
            continue;
        };
        let parent = ExpectPath {
            text: String::new(),
            root: Root::Body,
            segs: parent.to_vec(),
        };
        for v in parent.get_all_mut(doc) {
            if let Value::Object(o) = v {
                o.shift_remove(last.as_str());
            }
        }
    }
    let pats: Vec<&[Seg]> = paths.iter().map(|p| p.segs.as_slice()).collect();
    if let Some(Value::String(raw)) = doc.get_mut("raw")
        && let Some(stripped) = strip_raw(raw, &pats)
    {
        *raw = stripped;
    }
}

/// Segmen lokasi di teks JSON.
#[derive(Debug, Clone)]
enum Loc {
    Key(String),
    Index(usize),
}

fn matches(pat: &[Seg], loc: &[Loc]) -> bool {
    pat.len() == loc.len()
        && pat.iter().zip(loc).all(|(s, l)| match (s, l) {
            (Seg::All, _) => true,
            (Seg::Key(k), Loc::Key(n)) => k == n,
            (Seg::Index(i), Loc::Index(j)) => i == j,
            _ => false,
        })
}

/// Potong member objek yang cocok dengan salah satu `pats` dari teks JSON `raw`. `None` bila `raw` bukan satu
/// nilai JSON utuh (body HTML, teks terpotong): teksnya dibiarkan.
pub fn strip_raw(raw: &str, pats: &[&[Seg]]) -> Option<String> {
    let mut sc = Scan {
        b: raw.as_bytes(),
        i: 0,
        pats,
        cuts: Vec::new(),
        loc: Vec::new(),
    };
    sc.value()?;
    sc.ws();
    if sc.i != sc.b.len() {
        return None;
    }
    if sc.cuts.is_empty() {
        return Some(raw.to_owned());
    }
    sc.cuts.sort_unstable();
    let mut out = String::with_capacity(raw.len());
    let mut at = 0;
    for (start, end) in sc.cuts {
        if end <= at {
            continue;
        }
        let start = start.max(at);
        out.push_str(raw.get(at..start)?);
        at = end;
    }
    out.push_str(raw.get(at..)?);
    Some(out)
}

struct Scan<'a, 'p> {
    b: &'a [u8],
    i: usize,
    pats: &'p [&'p [Seg]],
    /// Rentang byte `[start, end)` yang dibuang.
    cuts: Vec<(usize, usize)>,
    loc: Vec<Loc>,
}

impl Scan<'_, '_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> Option<()> {
        self.ws();
        (self.peek()? == c).then(|| self.i += 1)
    }

    fn value(&mut self) -> Option<()> {
        self.ws();
        match self.peek()? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(|_| ()),
            _ => {
                let start = self.i;
                while let Some(c) = self.peek() {
                    if matches!(c, b',' | b']' | b'}' | b' ' | b'\t' | b'\n' | b'\r') {
                        break;
                    }
                    self.i += 1;
                }
                // Hanya literal JSON (angka, true, false, null).
                let tok = std::str::from_utf8(self.b.get(start..self.i)?).ok()?;
                serde_json::from_str::<Value>(tok)
                    .ok()
                    .filter(|v| !v.is_string() && !v.is_array() && !v.is_object())
                    .map(|_| ())
            }
        }
    }

    /// String JSON mulai `"`; kembalikan teks mentah termasuk tanda kutip.
    fn string(&mut self) -> Option<&str> {
        let start = self.i;
        self.i += 1;
        loop {
            match self.peek()? {
                b'\\' => self.i += 2,
                b'"' => {
                    self.i += 1;
                    break;
                }
                _ => self.i += 1,
            }
        }
        std::str::from_utf8(self.b.get(start..self.i)?).ok()
    }

    fn object(&mut self) -> Option<()> {
        self.i += 1;
        self.ws();
        if self.peek()? == b'}' {
            self.i += 1;
            return Some(());
        }
        // (awal key, akhir nilai, dibuang)
        let mut members: Vec<(usize, usize, bool)> = Vec::new();
        loop {
            self.ws();
            let key_start = self.i;
            if self.peek()? != b'"' {
                return None;
            }
            let key: String = serde_json::from_str(self.string()?).ok()?;
            self.eat(b':')?;
            self.loc.push(Loc::Key(key));
            let drop = self.pats.iter().any(|p| matches(p, &self.loc));
            self.value()?;
            self.loc.pop();
            members.push((key_start, self.i, drop));
            self.ws();
            match self.peek()? {
                b',' => self.i += 1,
                b'}' => {
                    self.i += 1;
                    break;
                }
                _ => return None,
            }
        }
        match members.iter().position(|m| !m.2) {
            None => {
                let (first, last) = (members.first()?, members.last()?);
                self.cuts.push((first.0, last.1));
            }
            Some(k) => {
                // Member terbuang sebelum member pertama yang dipertahankan: potong sampai key-nya.
                if k > 0 {
                    self.cuts.push((members[0].0, members[k].0));
                }
                // Sesudahnya: potong dari akhir nilai sebelumnya (koma ikut terbuang).
                for j in k + 1..members.len() {
                    if members[j].2 {
                        self.cuts.push((members[j - 1].1, members[j].1));
                    }
                }
            }
        }
        Some(())
    }

    fn array(&mut self) -> Option<()> {
        self.i += 1;
        self.ws();
        if self.peek()? == b']' {
            self.i += 1;
            return Some(());
        }
        let mut idx = 0;
        loop {
            self.loc.push(Loc::Index(idx));
            self.value()?;
            self.loc.pop();
            idx += 1;
            self.ws();
            match self.peek()? {
                b',' => self.i += 1,
                b']' => {
                    self.i += 1;
                    return Some(());
                }
                _ => return None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn segs(p: &str) -> Vec<Seg> {
        ExpectPath::parse(p).unwrap().segs
    }

    fn strip(raw: &str, paths: &[&str]) -> Option<String> {
        let owned: Vec<Vec<Seg>> = paths.iter().map(|p| segs(p)).collect();
        let pats: Vec<&[Seg]> = owned.iter().map(Vec::as_slice).collect();
        strip_raw(raw, &pats)
    }

    #[test]
    fn strips_member_with_separators() {
        let p = ["body.data.links[*].added"];
        // Di tengah, di awal, di akhir, satu-satunya; spasi Python (`", "`, `": "`) ikut.
        assert_eq!(
            strip(
                r#"{"data":{"links":[{"a":1,"added":false,"b":2},{"added":true,"b":3},{"b":4,"added":0},{"added":1}]}}"#,
                &p
            )
            .unwrap(),
            r#"{"data":{"links":[{"a":1,"b":2},{"b":3},{"b":4},{}]}}"#
        );
        assert_eq!(
            strip(
                "{\"data\": {\"links\": [{\"added\": false, \"b\": \"x\\\"}\"}]}}",
                &p
            )
            .unwrap(),
            "{\"data\": {\"links\": [{\"b\": \"x\\\"}\"}]}}"
        );
        // Key lain bernama sama di luar path tidak tersentuh; escape di key dikenali.
        assert_eq!(
            strip(
                r#"{"added":1,"data":{"links":[{"added":[1,{"x":2}],"z":null}],"added":2}}"#,
                &p
            )
            .unwrap(),
            r#"{"added":1,"data":{"links":[{"z":null}],"added":2}}"#
        );
    }

    #[test]
    fn consecutive_and_all_members() {
        let p = ["body.x", "body.y"];
        assert_eq!(strip(r#"{"x":1,"y":2,"z":3}"#, &p).unwrap(), r#"{"z":3}"#);
        assert_eq!(strip(r#"{"z":3,"x":1,"y":2}"#, &p).unwrap(), r#"{"z":3}"#);
        assert_eq!(
            strip(r#"{"x":1,"z":3,"y":2,"w":4}"#, &p).unwrap(),
            r#"{"z":3,"w":4}"#
        );
        assert_eq!(strip(r#"{ "x":1 , "y":2 }"#, &p).unwrap(), r#"{  }"#);
        // Bukan JSON utuh: dibiarkan.
        assert_eq!(strip("<html>", &p), None);
        assert_eq!(strip(r#"{"x":1"#, &p), None);
        assert_eq!(strip(r#"{"x":1} x"#, &p), None);
    }

    #[test]
    fn apply_strips_body_and_raw_keeping_order() {
        let raw = r#"{"data":{"name":"User","links":[{"link_doctype":"Contact","added":false,"group":"P"}]}}"#;
        let mut doc = json!({
            "body": serde_json::from_str::<Value>(raw).unwrap(),
            "raw": raw,
            "status": 200,
        });
        apply(
            &mut doc,
            &[ExpectPath::parse("body.data.links[*].added").unwrap()],
        );
        assert_eq!(
            doc["body"],
            json!({"data":{"name":"User","links":[{"link_doctype":"Contact","group":"P"}]}})
        );
        let keys: Vec<_> = doc["body"]["data"]["links"][0]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(keys, ["link_doctype", "group"]);
        assert_eq!(
            doc["raw"],
            r#"{"data":{"name":"User","links":[{"link_doctype":"Contact","group":"P"}]}}"#
        );
    }
}
