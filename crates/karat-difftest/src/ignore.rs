//! `ignore` per step: body keys that are dropped from BOTH sides before the comparison, also in a self-check.
//!
//! Used only for proven non-determinism of the oracle that is registered in docs/deviations.md (e.g. DEV-22:
//! `links[*].added` in the v2 meta, only from a worker that has just built the FormMeta). Unlike `deviation`, which
//! forgives all differences of a step, `ignore` only removes the paths that are named; the rest of `body` and `raw`
//! is still compared strictly (M2 review findings RULE2-0, RULE2-2).
//!
//! A path must be rooted at `body` and end in an object key (`[*]` is allowed in the middle). `raw` is cleaned too:
//! the matching JSON members are cut from the original text together with their comma separator, so that the rest
//! of the byte format (spaces, escapes, key order) is still compared as is.

use crate::path::{ExpectPath, Root, Seg};
use serde_json::Value;

/// Valid `ignore` path: rooted at `body`, last segment an object key, without `$keys`/`$len`.
pub fn valid_path(p: &ExpectPath) -> bool {
    p.root == Root::Body && !p.is_derived() && matches!(p.segs.last(), Some(Seg::Key(_)))
}

/// Remove all `paths` (rooted at `body`, ending in `Seg::Key`) from `doc["body"]` and `doc["raw"]`.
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

/// Segment of a location in JSON text.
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

/// Cut the object members that match one of `pats` from the JSON text `raw`. `None` when `raw` is not one
/// complete JSON value (an HTML body, truncated text): the text is left alone.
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
    /// Byte ranges `[start, end)` that are removed.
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
                // JSON literals only (numbers, true, false, null).
                let tok = std::str::from_utf8(self.b.get(start..self.i)?).ok()?;
                serde_json::from_str::<Value>(tok)
                    .ok()
                    .filter(|v| !v.is_string() && !v.is_array() && !v.is_object())
                    .map(|_| ())
            }
        }
    }

    /// JSON string that starts at `"`; returns the raw text including the quotes.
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
        // (key start, value end, removed)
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
                // Removed members before the first member that is kept: cut up to its key.
                if k > 0 {
                    self.cuts.push((members[0].0, members[k].0));
                }
                // After that: cut from the end of the previous value (the comma goes too).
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
        // In the middle, at the start, at the end, the only one; Python spaces (`", "`, `": "`) go with it.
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
        // Other keys of the same name outside the path are not touched; escapes in keys are recognized.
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
        // Not complete JSON: left alone.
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
