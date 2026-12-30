-- Checks the content of fixture v5 (docs/m5/plan.md stage S4, U1; procedure of window G1 in docs/m5/handoff-s04.md
-- section 4).
--
--   docker compose -p karat-oracle exec -T db mariadb -uroot -pkarat-oracle -N -B <site db> < fixtures/verify-v5.sql
--
-- Each row: check, expected, actual, ok|DIFF (compared as binary); the last row counts DIFF (must be 0). Parts "v1" to
-- "v4" (92 checks) are the same as in fixtures/verify-v4.sql with the same expected values: fixture v5 must not change
-- names, content, creation, or counters of the old seed. Four v2 checks that count a whole table (DocShare, __Auth,
-- File, Comment Attachment/Shared) now also leave out the v5 rows (names `kt5-`, users
-- `user_sysmgr`/`user_lockout`/`user_follow`/`user_nonotif`); the v5 seed has timestamps of 2 Dec 2026, so the runtime
-- limit 2026-12-09 does not catch it. Part "v5" checks the content of seed_v5
-- (oracle/apps/karat_fixtures/karat_fixtures/seed.py), the meta of the DocTypes in module `Karat Fixtures V5`, the
-- columns and indexes made by Custom Fields (information_schema, DATABASE() = site DB), and that the side effect rows
-- are deterministic. Literal expected values and fingerprints (MD5) come from the dry run of S4 (candidate image
-- karat-oracle:v16.63.1-fx5rc, `bench migrate` on snapshot v4) and were repeated in a second, independent run. Fixture
-- v5 adds no files on disk (the Communication attachment is a remote URL), so fixtures/files.tar and
-- fixtures/files-v4.sha256 stay the same (scripts/harness.sh:verify_files). Not affected by e2e/research documents in
-- the live oracle (title/name `e2e-…`/`research-…`), except for the tabSeries and Document Naming Rule counters, which
-- only `isolation: reset` scenarios may touch.
WITH v AS (
  -- v1 data that must not be touched (the same as in verify-v2.sql).
  SELECT 'v1 kt-simple-seed-1..3' AS label, '42874b8954a188a4bce76bf470e556f0' AS expected,
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, title, qty, rate, amount, IFNULL(status, 'NULL'),
      IFNULL(posting_date, 'NULL'), IFNULL(user, 'NULL'), IFNULL(notes, 'NULL'), IFNULL(secret_note, 'NULL'),
      creation, modified, owner, modified_by, docstatus, idx) ORDER BY name SEPARATOR '\n'))
     FROM `tabKT Simple` WHERE name LIKE 'kt-simple-seed-%') AS actual
  UNION ALL SELECT 'v1 UP user_perm seed-1', '3f1479159eed83ff2165a6a7cd8c070f',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, user, allow, for_value, IFNULL(applicable_for, 'NULL'),
      apply_to_all_doctypes, is_default, hide_descendants, creation, modified) ORDER BY name SEPARATOR '\n'))
     FROM `tabUser Permission` WHERE user = 'user_perm@example.com' AND for_value = 'kt-simple-seed-1')
  UNION ALL SELECT 'v1 password Administrator/test users', '04789d857d534d36dd35615f44268325',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, fieldname, password, encrypted) ORDER BY name SEPARATOR '\n'))
     FROM __Auth WHERE doctype = 'User' AND fieldname = 'password'
       AND name IN ('Administrator', 'user_limited@example.com', 'user_perm@example.com'))
  UNION ALL SELECT 'v1 User rows', '872f53d4fcbcd8ceb37989ba4c4a761e',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, enabled, user_type, first_name, creation, modified)
      ORDER BY name SEPARATOR '\n'))
     FROM tabUser WHERE name IN ('Administrator', 'Guest', 'user_limited@example.com', 'user_perm@example.com'))
  UNION ALL SELECT 'v1 Has Role user', '14765c2eef9c8b35957340facaa35ec4',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', parent, role) ORDER BY parent, role SEPARATOR '\n'))
     FROM `tabHas Role` WHERE parenttype = 'User'
       AND parent IN ('Administrator', 'Guest', 'user_limited@example.com', 'user_perm@example.com'))

  -- v2 seed data that must not be touched (fingerprints from the v2 snapshot).
  UNION ALL SELECT 'v2 KT Simple seed', '26711c2d60be344f695ae93dca2e9a2a',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, title, IFNULL(qty, 'NULL'), IFNULL(rate, 'NULL'), IFNULL(amount, 'NULL'),
      IFNULL(status, 'NULL'), IFNULL(posting_date, 'NULL'), IFNULL(user, 'NULL'), IFNULL(notes, 'NULL'),
      IFNULL(secret_note, 'NULL'), creation, modified, owner, modified_by, docstatus, idx) ORDER BY name SEPARATOR '\n'))
     FROM `tabKT Simple` WHERE name LIKE 'kt-simple-seed-%' OR name LIKE 'kt-m2-%')
  UNION ALL SELECT 'v2 KT Types ktt-0%', '4cb9a38f4eb53be8b908e84d280790ec',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, title, IFNULL(kind, 'NULL'), flag, IFNULL(count, 'NULL'),
      IFNULL(ratio, 'NULL'), IFNULL(pct, 'NULL'), IFNULL(amount, 'NULL'), IFNULL(duration, 'NULL'), IFNULL(rating, 'NULL'),
      IFNULL(posting_date, 'NULL'), IFNULL(posting_dt, 'NULL'), IFNULL(end_dt, 'NULL'), IFNULL(start_time, 'NULL'),
      IFNULL(ref_simple, 'NULL'), IFNULL(ref_doctype, 'NULL'), IFNULL(ref_name, 'NULL'), IFNULL(email, 'NULL'),
      IFNULL(masked_note, 'NULL'), IFNULL(hidden_amount, 'NULL'), IFNULL(password, 'NULL'), IFNULL(body, 'NULL'),
      IFNULL(text_editor, 'NULL'), creation, modified, owner, modified_by, docstatus, idx) ORDER BY name SEPARATOR '\n'))
     FROM `tabKT Types` WHERE name LIKE 'ktt-0%')
  UNION ALL SELECT 'v2 KT Types Tag', 'fb544c603f8eee032cfed8cd9c1a0525',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, parent, parentfield, parenttype, simple, idx, creation, modified)
      ORDER BY name SEPARATOR '\n')) FROM `tabKT Types Tag` WHERE parenttype = 'KT Types' AND parent LIKE 'ktt-0%')
  UNION ALL SELECT 'v2 KT Tree', '5c3532fa1c23f59d0f5af75731050ce9',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, node_name, is_group, IFNULL(parent_kt_tree, 'NULL'), lft, rgt,
      IFNULL(old_parent, 'NULL'), creation, modified) ORDER BY name SEPARATOR '\n')) FROM `tabKT Tree` WHERE name LIKE 'tree-%')
  UNION ALL SELECT 'v2 KT Parent', 'f156740f8d619579ce8503a50d9f62db',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, title, IFNULL(simple, 'NULL'), IFNULL(total, 'NULL'), creation, modified,
      owner, docstatus) ORDER BY name SEPARATOR '\n'))
     FROM `tabKT Parent` WHERE name LIKE 'KTP-000%' AND title LIKE 'KT Parent %')
  UNION ALL SELECT 'v2 KT Child', 'ad0259e4b2a96fc8c88706981512a041',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, parent, parentfield, item, IFNULL(qty, 'NULL'), IFNULL(rate, 'NULL'),
      IFNULL(amount, 'NULL'), idx, creation) ORDER BY name SEPARATOR '\n')) FROM `tabKT Child`
     WHERE parent IN (SELECT name FROM `tabKT Parent` WHERE title LIKE 'KT Parent %'))
  UNION ALL SELECT 'v2 KT Submittable', 'ef591978e9fc4e24fbd685ff38c43e7b',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, title, IFNULL(amount, 'NULL'), IFNULL(amended_from, 'NULL'), docstatus,
      creation, modified) ORDER BY name SEPARATOR '\n')) FROM `tabKT Submittable` WHERE title LIKE 'KTS %')
  UNION ALL SELECT 'v2 KT Series', 'fc2d7af29a5d9beaa27714a1f18e42a1',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, naming_series, title, creation, modified) ORDER BY name SEPARATOR '\n'))
     FROM `tabKT Series` WHERE title LIKE 'Series %')
  UNION ALL SELECT 'v2 KT Single', '3d8ca6d47f5dc59ab7d2eb97ac76bf6d',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', field, IFNULL(value, 'NULL')) ORDER BY field SEPARATOR '\n'))
     FROM tabSingles WHERE doctype = 'KT Single')
  UNION ALL SELECT 'v2 KT Owned', 'ba3ba71621092283dc327149558d24a5',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, title, qty, owner, creation, modified) ORDER BY name SEPARATOR '\n'))
     FROM `tabKT Owned` WHERE name REGEXP '^kto-(admin|limited|perm)-[1-3]$')
  UNION ALL SELECT 'v2 KT Public', '1236b1ebfca175add22becc5ae243a76',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, title, IFNULL(body, 'NULL'), creation) ORDER BY name SEPARATOR '\n'))
     FROM `tabKT Public` WHERE name LIKE 'ktpub-%')
  UNION ALL SELECT 'v2 User Permission', '971f281b649449545bc940bf13c4b644',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, user, allow, for_value, IFNULL(applicable_for, 'NULL'),
      apply_to_all_doctypes, is_default, hide_descendants, creation, modified) ORDER BY name SEPARATOR '\n'))
     FROM `tabUser Permission` WHERE user NOT IN ('user_perm2@example.com', 'user_nosettings@example.com'))
  UNION ALL SELECT 'v2 DocShare', '49b21d97f7db388f6a300eb3ef4c3703',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, IFNULL(user, 'NULL'), share_doctype, share_name, `read`, `write`, `share`,
      everyone, creation) ORDER BY name SEPARATOR '\n'))
     FROM tabDocShare WHERE share_name NOT IN ('kto-admin-4', 'ktt-shared-1') AND name NOT LIKE 'kt4-%' AND name NOT LIKE 'kt5-%'
       AND creation < '2026-12-09')
  UNION ALL SELECT 'v2 Custom DocPerm', 'ed2d8437dd8a02ec2af2b99943f53fdd',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, parent, role, permlevel, `read`, `write`, `create`, `delete`)
      ORDER BY name SEPARATOR '\n')) FROM `tabCustom DocPerm`)
  UNION ALL SELECT 'v2 __Auth (v3 without Password)', 'ddee9adc24448005f501596f3147bbe4',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', doctype, name, fieldname, password, encrypted)
      ORDER BY doctype, name, fieldname SEPARATOR '\n')) FROM __Auth
     WHERE (doctype <> 'KT Types' OR name LIKE 'ktt-0%') AND NOT (doctype = 'User' AND name IN ('user_perm2@example.com', 'user_nosettings@example.com',
       'user_sysmgr@example.com', 'user_lockout@example.com', 'user_follow@example.com', 'user_nonotif@example.com')))
  UNION ALL SELECT 'v2 File', '189dbcf6935073678631db0199d41154',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, IFNULL(file_url, 'NULL'), IFNULL(attached_to_doctype, 'NULL'),
      IFNULL(attached_to_name, 'NULL'), creation) ORDER BY name SEPARATOR '\n')) FROM tabFile
     WHERE name NOT LIKE 'kt4-%' AND name NOT LIKE 'kt5-%' AND name <> 'Home/kt4-folder' AND creation < '2026-12-09')
  UNION ALL SELECT 'v2 Comment Attachment/Shared', '630c02d558ab716f1a4f4394062c5b25',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, comment_type, IFNULL(reference_doctype, 'NULL'),
      IFNULL(reference_name, 'NULL'), IFNULL(content, 'NULL'), creation) ORDER BY name SEPARATOR '\n'))
     FROM tabComment WHERE IFNULL(reference_name, '') NOT IN ('kto-admin-4', 'ktt-shared-1')
       AND comment_type IN ('Attachment', 'Shared') AND name NOT LIKE 'kt4-%' AND name NOT LIKE 'kt5-%'
       AND creation < '2026-12-09')
  UNION ALL SELECT 'v2 tabSeries (default series counters)', ':12 KT-:2 KT-SER-2026-:3 KTS-:7',
    (SELECT GROUP_CONCAT(CONCAT(name, ':', current) ORDER BY name SEPARATOR ' ') FROM tabSeries)

  -- v3: meta of the new DocTypes (JSON in karat_fixtures, all controllers are `pass`).
  UNION ALL SELECT 'v3 DocType Karat Fixtures',
    'KT AutoInc,KT Child,KT Disable,KT Format,KT Owned,KT Parent,KT Public,KT Ref Doc,KT Ref Doc Item,KT Rule,KT Series,KT Simple,KT Single,KT Submittable,KT Titled,KT Tree,KT Types,KT Types Tag,KT UUID,KT Validate,KT Validate Row,KT Validate Tag',
    (SELECT GROUP_CONCAT(name ORDER BY name SEPARATOR ',') FROM tabDocType WHERE module = 'Karat Fixtures')
  UNION ALL SELECT 'v3 meta of the new DocTypes (autoname:istable:submittable:track_changes:show_title)',
    'KT AutoInc:autoincrement:0:0:0:0 KT Disable:hash:0:0:0:0 KT Format:format:KTF-{YYYY}-{category}-{code}:0:0:0:0 KT Ref Doc:hash:0:1:0:0 KT Ref Doc Item:hash:1:0:0:0 KT Rule:hash:0:0:0:0 KT Titled:hash:0:0:0:1 KT UUID:UUID:0:0:0:0 KT Validate:hash:0:1:1:0 KT Validate Row:hash:1:0:0:0 KT Validate Tag:hash:1:0:0:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, autoname, istable, is_submittable, track_changes, show_title_field_in_link)
      ORDER BY name SEPARATOR ' ') FROM tabDocType WHERE name IN ('KT AutoInc', 'KT Disable', 'KT Format', 'KT Ref Doc',
        'KT Ref Doc Item', 'KT Rule', 'KT Titled', 'KT UUID', 'KT Validate', 'KT Validate Row', 'KT Validate Tag'))
  UNION ALL SELECT 'v3 KT Validate special fields', 'fc10ea1916ca2c4fa177e3894c416e18',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS(':', parent, fieldname, fieldtype, IFNULL(options, ''), IFNULL(`default`, ''),
      IFNULL(fetch_from, ''), fetch_if_empty, set_only_once, non_negative, IFNULL(`precision`, ''), ignore_xss_filter,
      allow_on_submit, permlevel, mask, length, reqd) ORDER BY parent, idx SEPARATOR '\n'))
     FROM tabDocField WHERE parent IN ('KT Validate', 'KT Validate Row', 'KT Validate Tag'))
  UNION ALL SELECT 'v3 DocPerm KT Validate (role:permlevel:read:write:submit:mask)',
    'KT User:0:1:1:1:0 KT User:1:1:1:0:0 System Manager:0:1:1:1:1 System Manager:1:1:1:0:0 System Manager:2:1:1:0:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', role, permlevel, `read`, `write`, submit, mask) ORDER BY role, permlevel SEPARATOR ' ')
     FROM tabDocPerm WHERE parent = 'KT Validate')
  UNION ALL SELECT 'v3 special columns',
    'tabKT AutoInc.name:bigint(20) tabKT UUID.name:uuid tabKT Validate.big_count:bigint(20) tabKT Validate.ratio:decimal(21,2)',
    (SELECT GROUP_CONCAT(CONCAT(TABLE_NAME, '.', COLUMN_NAME, ':', COLUMN_TYPE) ORDER BY TABLE_NAME, COLUMN_NAME SEPARATOR ' ')
     FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE()
       AND ((TABLE_NAME IN ('tabKT AutoInc', 'tabKT UUID') AND COLUMN_NAME = 'name')
         OR (TABLE_NAME = 'tabKT Validate' AND COLUMN_NAME IN ('big_count', 'ratio'))))

  -- v3: seed (documents with fixed names; timestamps from 10:00 to 17:00 on 1 Dec 2026).
  UNION ALL SELECT 'v3 KT Titled', 'kt-titled-1:Titled One kt-titled-2:Titled Two kt-titled-3:Titled Three',
    (SELECT GROUP_CONCAT(CONCAT(name, ':', title) ORDER BY name SEPARATOR ' ') FROM `tabKT Titled` WHERE name LIKE 'kt-titled-%')
  UNION ALL SELECT 'v3 KT Disable', 'kt-disable-1:0 kt-disable-2:1',
    (SELECT GROUP_CONCAT(CONCAT(name, ':', disabled) ORDER BY name SEPARATOR ' ') FROM `tabKT Disable` WHERE name LIKE 'kt-disable-%')
  UNION ALL SELECT 'v3 KT Validate (docstatus:owner)', 'ktv-seed-1:0:Administrator ktv-seed-2:1:user_limited@example.com',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, docstatus, owner) ORDER BY name SEPARATOR ' ')
     FROM `tabKT Validate` WHERE name LIKE 'ktv-seed-%')
  UNION ALL SELECT 'v3 KT Validate fetch_from', 'ktv-seed-1:ALPHA::Catatan tebal & miring:Catatan tebal & miring ktv-seed-2:Beta:Open:NULL:NULL',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, IFNULL(simple_title, 'NULL'), IFNULL(simple_status, 'NULL'),
      IFNULL(simple_notes, 'NULL'), IFNULL(simple_notes_text, 'NULL')) ORDER BY name SEPARATOR ' ')
     FROM `tabKT Validate` WHERE name LIKE 'ktv-seed-%')
  UNION ALL SELECT 'v3 KT Validate content', '174212e1e86b76a50dfba8f2390d02f6',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, title, IFNULL(kt_simple, 'NULL'), IFNULL(posting_date, 'NULL'),
      IFNULL(posting_dt, 'NULL'), IFNULL(start_time, 'NULL'), IFNULL(duration, 'NULL'), IFNULL(requested_by, 'NULL'),
      IFNULL(rate, 'NULL'), IFNULL(priority, 'NULL'), IFNULL(code, 'NULL'), IFNULL(fixed_on, 'NULL'), IFNULL(qty, 'NULL'),
      IFNULL(ratio, 'NULL'), IFNULL(currency, 'NULL'), IFNULL(price, 'NULL'), IFNULL(big_count, 'NULL'),
      IFNULL(raw_html, 'NULL'), IFNULL(markdown, 'NULL'), IFNULL(email, 'NULL'), IFNULL(person_name, 'NULL'),
      IFNULL(phone, 'NULL'), IFNULL(website, 'NULL'), IFNULL(iban, 'NULL'), IFNULL(titled, 'NULL'), IFNULL(remarks, 'NULL'),
      IFNULL(level1_note, 'NULL'), IFNULL(level2_note, 'NULL'), IFNULL(masked_note, 'NULL'), IFNULL(amended_from, 'NULL'),
      creation, modified, owner, modified_by, docstatus, idx) ORDER BY name SEPARATOR '\n'))
     FROM `tabKT Validate` WHERE name LIKE 'ktv-seed-%')
  UNION ALL SELECT 'v3 KT Validate Row', 'ktv-seed-1:1:row-1:Alpha:4 ktv-seed-1:2:row-2:Gamma:0 ktv-seed-2:1:row-a:Beta:2',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', parent, idx, item, simple_title, qty) ORDER BY parent, idx SEPARATOR ' ')
     FROM `tabKT Validate Row` WHERE parent LIKE 'ktv-seed-%')
  UNION ALL SELECT 'v3 KT Validate Row creation/docstatus = parent', '0',
    (SELECT COUNT(*) FROM `tabKT Validate Row` c JOIN `tabKT Validate` p ON p.name = c.parent
     WHERE p.name LIKE 'ktv-seed-%' AND (c.creation <> p.creation OR c.docstatus <> p.docstatus))
  UNION ALL SELECT 'v3 KT Validate Tag', 'ktv-seed-1:fixed_tags:kt-simple-seed-1 ktv-seed-1:tags:kt-simple-seed-2',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', parent, parentfield, simple) ORDER BY parent, parentfield SEPARATOR ' ')
     FROM `tabKT Validate Tag` WHERE parenttype = 'KT Validate' AND parent LIKE 'ktv-seed-%')
  UNION ALL SELECT 'v3 KT Types Tag belongs only to KT Types', '0',
    (SELECT COUNT(*) FROM `tabKT Types Tag` WHERE parenttype <> 'KT Types')
  UNION ALL SELECT 'v3 KT AutoInc', '1:AutoInc 1 2:AutoInc 2',
    (SELECT GROUP_CONCAT(CONCAT(name, ':', title) ORDER BY name SEPARATOR ' ') FROM `tabKT AutoInc` WHERE title LIKE 'AutoInc %')
  UNION ALL SELECT 'v3 kt_autoinc_id_seq >= 3 (3 in the snapshot)', '1',
    (SELECT CAST(next_not_cached_value >= 3 AS CHAR) FROM kt_autoinc_id_seq)
  UNION ALL SELECT 'v3 KT UUID', '01a231e7-bee8-7000-8000-000000000001:UUID 1 01a231e7-c2d0-7000-8000-000000000002:UUID 2',
    (SELECT GROUP_CONCAT(CONCAT(name, ':', title) ORDER BY name SEPARATOR ' ') FROM `tabKT UUID` WHERE title LIKE 'UUID %')
  UNION ALL SELECT 'v3 no seed for KT Format/KT Rule/KT Ref Doc', '0/0/0/0',
    (SELECT CONCAT_WS('/',
      (SELECT COUNT(*) FROM `tabKT Format` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%'),
      (SELECT COUNT(*) FROM `tabKT Rule` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%'),
      (SELECT COUNT(*) FROM `tabKT Ref Doc` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%'),
      (SELECT COUNT(*) FROM `tabKT Ref Doc Item` WHERE parent NOT IN (SELECT name FROM `tabKT Ref Doc`))))
  UNION ALL SELECT 'v3 Document Naming Rule', 'kt-rule-naming:KT Rule:KTR-:4:1:0 category = Rule',
    (SELECT GROUP_CONCAT(CONCAT(CONCAT_WS(':', r.name, r.document_type, r.prefix, r.prefix_digits, r.priority, r.disabled), ' ',
      CONCAT_WS(' ', c.field, c.`condition`, c.value)) SEPARATOR ' | ')
     FROM `tabDocument Naming Rule` r JOIN `tabDocument Naming Rule Condition` c ON c.parent = r.name
       AND c.parenttype = 'Document Naming Rule' WHERE r.name = 'kt-rule-naming')
  UNION ALL SELECT 'v3 DefaultValue global kt_simple', '__default:__default:system_defaults:kt-simple-seed-2',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', parent, parenttype, parentfield, defvalue)) FROM tabDefaultValue WHERE defkey = 'kt_simple')
  UNION ALL SELECT 'v3 kto-admin-4/ktt-shared-1',
    'kto-admin-4:Administrator:Owned admin 4:10 ktt-shared-1:Administrator:rahasia bersama:4321.500000000',
    (SELECT CONCAT(
      (SELECT CONCAT_WS(':', name, owner, title, qty) FROM `tabKT Owned` WHERE name = 'kto-admin-4'), ' ',
      (SELECT CONCAT_WS(':', name, owner, masked_note, hidden_amount) FROM `tabKT Types` WHERE name = 'ktt-shared-1')))
  UNION ALL SELECT 'v3 DocShare write user_limited (read:write:share:submit:everyone)',
    'kto-admin-4:user_limited@example.com:1:1:0:0:0 ktt-shared-1:user_limited@example.com:1:1:0:0:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', share_name, user, `read`, `write`, `share`, submit, everyone)
      ORDER BY share_name SEPARATOR ' ') FROM tabDocShare WHERE share_name IN ('kto-admin-4', 'ktt-shared-1'))
  UNION ALL SELECT 'v3 Comment Shared',
    'kto-admin-4:Administrator shared this document with User Terbatas ktt-shared-1:Administrator shared this document with User Terbatas',
    (SELECT GROUP_CONCAT(CONCAT(reference_name, ':', content) ORDER BY reference_name SEPARATOR ' ')
     FROM tabComment WHERE reference_name IN ('kto-admin-4', 'ktt-shared-1') AND comment_type = 'Shared')
  UNION ALL SELECT 'v3 creation unique', '0',
    (SELECT (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Validate`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Titled`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Disable`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT AutoInc`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT UUID`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Owned`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Types`))
  UNION ALL SELECT 'v3 KT Types posting_dt unique', '0',
    (SELECT COUNT(*) - COUNT(DISTINCT posting_dt) FROM `tabKT Types` WHERE name LIKE 'ktt-0%' OR name = 'ktt-shared-1')
  UNION ALL SELECT 'v3 Version seed', '0',
    (SELECT COUNT(*) FROM tabVersion WHERE docname LIKE 'ktv-seed-%' OR docname IN ('kto-admin-4', 'ktt-shared-1'))

  -- v4: meta of the new DocTypes (module `Karat Fixtures V4`, JSON in karat_fixtures_v4, all controllers are `pass`).
  UNION ALL SELECT 'v4 DocType Karat Fixtures V4',
    'KT Attach,KT Attach Public,KT Attach Row,KT Json Name,KT Link V4,KT Link V4 Row,KT Owned Export,KT Read Only,KT Restricted,KT Rule Col,KT Rule Comma,KT Rule Err,KT Rule V4,KT Search Parent,KT Search Row,KT Single V4,KT Sub Hash,KT Sub NoSubmit,KT Time Parent,KT Time Row,KT V4 Misc',
    (SELECT GROUP_CONCAT(name ORDER BY name SEPARATOR ',') FROM tabDocType WHERE module = 'Karat Fixtures V4')
  UNION ALL SELECT 'v4 meta (autoname:istable:issingle:submittable:track_changes:show_title:max_att:protect:public:image:read_only)',
    'KT Attach:hash:0:0:1:1:0:3:1:0::0 KT Attach Public:hash:0:0:0:0:0:0:0:1::0 KT Attach Row:hash:1:0:0:0:0:0:0:0::0 KT Json Name:format:KTJ-{payload}:0:0:0:0:0:0:0:0::0 KT Link V4:hash:0:0:0:0:1:0:0:0:image:0 KT Link V4 Row:hash:1:0:0:0:0:0:0:0::0 KT Owned Export:hash:0:0:0:0:0:0:0:0::0 KT Read Only:hash:0:0:0:0:0:0:0:0::1 KT Restricted:hash:0:0:0:0:0:0:0:0::0 KT Rule Col:hash:0:0:0:0:0:0:0:0::0 KT Rule Comma:hash:0:0:0:0:0:0:0:0::0 KT Rule Err:hash:0:0:0:0:0:0:0:0::0 KT Rule V4:hash:0:0:0:0:0:0:0:0::0 KT Search Parent:hash:0:0:0:0:0:0:0:0::0 KT Search Row:hash:1:0:0:0:0:0:0:0::0 KT Single V4::0:1:0:0:0:0:0:0::0 KT Sub Hash:hash:0:0:1:1:0:0:0:0::0 KT Sub NoSubmit:hash:0:0:1:0:0:0:0:0::0 KT Time Parent:hash:0:0:0:0:0:0:0:0::0 KT Time Row:hash:1:0:0:0:0:0:0:0::0 KT V4 Misc:hash:0:0:0:0:0:0:0:0::0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, IFNULL(autoname, ''), istable, issingle, is_submittable, track_changes,
      show_title_field_in_link, max_attachments, protect_attached_files, make_attachments_public, IFNULL(image_field, ''),
      read_only) ORDER BY name SEPARATOR ' ') FROM tabDocType WHERE name IN ('KT Attach', 'KT Attach Public', 'KT Attach Row', 'KT Json Name', 'KT Link V4', 'KT Link V4 Row', 'KT Owned Export', 'KT Read Only', 'KT Restricted', 'KT Rule Col', 'KT Rule Comma', 'KT Rule Err', 'KT Rule V4', 'KT Search Parent', 'KT Search Row', 'KT Single V4', 'KT Sub Hash', 'KT Sub NoSubmit', 'KT Time Parent', 'KT Time Row', 'KT V4 Misc'))
  UNION ALL SELECT 'v4 DocField (fingerprint)',
    'bbbd4544d506fd6518cc1405f62b2a81',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS(':', parent, idx, fieldname, fieldtype, IFNULL(label, '<NULL>'),
      IFNULL(options, ''), IFNULL(`default`, ''), IFNULL(fetch_from, ''), ignore_user_permissions, IFNULL(link_filters, ''),
      allow_on_submit, mask, in_global_search, non_negative, read_only, hidden, reqd, in_list_view, permlevel)
      ORDER BY parent, idx SEPARATOR '\n')) FROM tabDocField WHERE parent IN ('KT Attach', 'KT Attach Public', 'KT Attach Row', 'KT Json Name', 'KT Link V4', 'KT Link V4 Row', 'KT Owned Export', 'KT Read Only', 'KT Restricted', 'KT Rule Col', 'KT Rule Comma', 'KT Rule Err', 'KT Rule V4', 'KT Search Parent', 'KT Search Row', 'KT Single V4', 'KT Sub Hash', 'KT Sub NoSubmit', 'KT Time Parent', 'KT Time Row', 'KT V4 Misc'))
  UNION ALL SELECT 'v4 DocPerm (fingerprint)',
    '4b5f8c9fcf75b5c5ccdda1f39c39bd3b',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS(':', parent, role, permlevel, `read`, `write`, `create`, `delete`, submit, cancel,
      amend, report, export, `import`, share, print, email, if_owner, mask) ORDER BY parent, role, permlevel SEPARATOR '\n'))
     FROM tabDocPerm WHERE parent IN ('KT Attach', 'KT Attach Public', 'KT Attach Row', 'KT Json Name', 'KT Link V4', 'KT Link V4 Row', 'KT Owned Export', 'KT Read Only', 'KT Restricted', 'KT Rule Col', 'KT Rule Comma', 'KT Rule Err', 'KT Rule V4', 'KT Search Parent', 'KT Search Row', 'KT Single V4', 'KT Sub Hash', 'KT Sub NoSubmit', 'KT Time Parent', 'KT Time Row', 'KT V4 Misc'))
  UNION ALL SELECT 'v4 DocPerm KT User (DocType:submit:cancel:if_owner:export)',
    'KT Attach:1:1:0:1 KT Attach Public:0:0:0:1 KT Json Name:0:0:0:1 KT Link V4:0:0:0:1 KT Owned Export:0:0:1:1 KT Read Only:0:0:0:0 KT Rule Col:0:0:0:1 KT Rule Comma:0:0:0:1 KT Rule Err:0:0:0:1 KT Rule V4:0:0:0:1 KT Search Parent:0:0:0:1 KT Single V4:0:0:0:0 KT Sub Hash:1:1:0:1 KT Sub NoSubmit:0:0:0:1 KT Time Parent:0:0:0:1 KT V4 Misc:0:0:0:1',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', parent, submit, cancel, if_owner, export) ORDER BY parent SEPARATOR ' ')
     FROM tabDocPerm WHERE role = 'KT User' AND parent IN ('KT Attach', 'KT Attach Public', 'KT Attach Row', 'KT Json Name', 'KT Link V4', 'KT Link V4 Row', 'KT Owned Export', 'KT Read Only', 'KT Restricted', 'KT Rule Col', 'KT Rule Comma', 'KT Rule Err', 'KT Rule V4', 'KT Search Parent', 'KT Search Row', 'KT Single V4', 'KT Sub Hash', 'KT Sub NoSubmit', 'KT Time Parent', 'KT Time Row', 'KT V4 Misc'))
  UNION ALL SELECT 'v4 KT Restricted only System Manager',
    'System Manager',
    (SELECT GROUP_CONCAT(role ORDER BY role) FROM tabDocPerm WHERE parent = 'KT Restricted')

  -- v4: new users (user_perm2: KT User, User Permission, block_modules, time_zone; user_nosettings without
  -- Notification Settings).
  UNION ALL SELECT 'v4 new Users (name:enabled:user_type:first_name:time_zone:creation)',
    'user_nosettings@example.com:1:System User:User NoSettings:Asia/Jakarta:2026-12-01 18:00:02.000002 user_perm2@example.com:1:System User:User Perm2:Asia/Makassar:2026-12-01 18:00:01.000001',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, enabled, user_type, first_name, IFNULL(time_zone, ''), creation)
      ORDER BY name SEPARATOR ' ') FROM tabUser WHERE name IN ('user_perm2@example.com', 'user_nosettings@example.com'))
  UNION ALL SELECT 'v4 Has Role/Block Module of the new users',
    'user_nosettings@example.com:Has Role:KT User user_perm2@example.com:Block Module:Website user_perm2@example.com:Has Role:KT User',
    (SELECT GROUP_CONCAT(x ORDER BY x SEPARATOR ' ') FROM (
       SELECT CONCAT_WS(':', parent, 'Has Role', role) x FROM `tabHas Role` WHERE parenttype = 'User' AND parent IN ('user_perm2@example.com', 'user_nosettings@example.com')
       UNION ALL SELECT CONCAT_WS(':', parent, 'Block Module', module) FROM `tabBlock Module`
         WHERE parenttype = 'User' AND parent IN ('user_perm2@example.com', 'user_nosettings@example.com')) t)
  UNION ALL SELECT 'v4 User Permission user_perm2',
    'KT Submittable:KTS-00004:1 KT Titled:kt-titled-1:1',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', allow, for_value, apply_to_all_doctypes) ORDER BY allow SEPARATOR ' ')
     FROM `tabUser Permission` WHERE user = 'user_perm2@example.com')
  UNION ALL SELECT 'v4 Notification Settings (user_perm2 exists, user_nosettings without parent and child)',
    '1:0:0',
    (SELECT CONCAT_WS(':',
      (SELECT COUNT(*) FROM `tabNotification Settings` WHERE name = 'user_perm2@example.com'),
      (SELECT COUNT(*) FROM `tabNotification Settings` WHERE name = 'user_nosettings@example.com'),
      (SELECT COUNT(*) FROM `tabNotification Type Preference` WHERE parent = 'user_nosettings@example.com')
        + (SELECT COUNT(*) FROM `tabNotification Subscribed Document` WHERE parent = 'user_nosettings@example.com')))
  UNION ALL SELECT 'v4 password of the new users',
    'user_nosettings@example.com:password:0 user_perm2@example.com:password:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, fieldname, encrypted) ORDER BY name SEPARATOR ' ')
     FROM __Auth WHERE doctype = 'User' AND name IN ('user_perm2@example.com', 'user_nosettings@example.com'))
  UNION ALL SELECT 'v4 Contact of the new users (job create_contact done before the snapshot)',
    'User NoSettings:user_nosettings@example.com User Perm2:user_perm2@example.com',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, user) ORDER BY name SEPARATOR ' ') FROM tabContact WHERE user IN ('user_perm2@example.com', 'user_nosettings@example.com'))
  UNION ALL SELECT 'v4 DefaultValue time_zone of the new users',
    'kt4-default-1:user_perm2@example.com:Asia/Makassar kt4-default-2:user_nosettings@example.com:Asia/Jakarta',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, parent, defvalue) ORDER BY name SEPARATOR ' ')
     FROM tabDefaultValue WHERE parent IN ('user_perm2@example.com', 'user_nosettings@example.com'))

  -- v4: seed documents (names `kt4-`, timestamps from 18:00 to 23:00 on 1 Dec 2026).
  UNION ALL SELECT 'v4 seed documents (doctype:name:title:owner:docstatus:creation)',
    'dc1861d8802b5d4ab501adebfbe46d1d',
    (SELECT MD5(GROUP_CONCAT(x ORDER BY x SEPARATOR '\n')) FROM (
       SELECT CONCAT_WS('|', 'KT Restricted', name, title, owner, docstatus, creation, modified) x FROM `tabKT Restricted`
       UNION ALL SELECT CONCAT_WS('|', 'KT Attach', name, title, owner, docstatus, IFNULL(attach, 'NULL'),
         IFNULL(simple, 'NULL'), IFNULL(restricted, 'NULL'), IFNULL(tree, 'NULL'), masked_amount, IFNULL(notes, 'NULL'),
         creation, modified) FROM `tabKT Attach`
       UNION ALL SELECT CONCAT_WS('|', 'KT Attach Row', parent, idx, IFNULL(file, 'NULL'), IFNULL(note, 'NULL'), creation)
         FROM `tabKT Attach Row`
       UNION ALL SELECT CONCAT_WS('|', 'KT Attach Public', name, title, owner, docstatus, creation) FROM `tabKT Attach Public`
       UNION ALL SELECT CONCAT_WS('|', 'KT Sub Hash', name, title, owner, amount, docstatus, creation) FROM `tabKT Sub Hash`
       UNION ALL SELECT CONCAT_WS('|', 'KT Sub NoSubmit', name, title, owner, amount, docstatus, creation)
         FROM `tabKT Sub NoSubmit`
       UNION ALL SELECT CONCAT_WS('|', 'KT Link V4', name, title, enabled, IFNULL(image, 'NULL'), IFNULL(any_simple, 'NULL'),
         IFNULL(titled, 'NULL'), IFNULL(submittable, 'NULL'), IFNULL(link_v4, 'NULL'), creation) FROM `tabKT Link V4`
       UNION ALL SELECT CONCAT_WS('|', 'KT Link V4 Row', parent, parentfield, idx, any_simple, IFNULL(note, 'NULL'), creation)
         FROM `tabKT Link V4 Row`
       UNION ALL SELECT CONCAT_WS('|', 'KT Owned Export', name, title, owner, qty, creation) FROM `tabKT Owned Export`
       UNION ALL SELECT CONCAT_WS('|', 'KT Read Only', name, title, creation) FROM `tabKT Read Only`
       UNION ALL SELECT CONCAT_WS('|', 'KT Validate', name, title, owner, docstatus, creation, modified) FROM `tabKT Validate`
         WHERE name LIKE 'kt4-%'
       UNION ALL SELECT CONCAT_WS('|', 'KT Simple', name, title, qty, owner, IFNULL(_user_tags, 'NULL'),
         IFNULL(_assign, 'NULL'), creation, modified) FROM `tabKT Simple` WHERE name LIKE 'kt4-%') t)
  UNION ALL SELECT 'v4 new DocTypes without seed (F5-F12 except Single)',
    '0',
    (SELECT (SELECT COUNT(*) FROM `tabKT Rule V4` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT Rule Err` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT Rule Col` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT Rule Comma` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT Time Parent` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT V4 Misc` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT Json Name` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT Search Parent` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%'))
  UNION ALL SELECT 'v4 KT Single V4 (tabSingles without name/modified rows)',
    'count:7 title:Single V4',
    (SELECT GROUP_CONCAT(CONCAT(field, ':', IFNULL(value, 'NULL')) ORDER BY field SEPARATOR ' ')
     FROM tabSingles WHERE doctype = 'KT Single V4')
  UNION ALL SELECT 'v4 creation unique',
    '0',
    (SELECT (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Attach`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Sub Hash`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Sub NoSubmit`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Link V4`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Owned Export`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Simple`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM tabFile WHERE name LIKE 'kt4-%'))
  UNION ALL SELECT 'v4 DocShare KT Validate (share_name:user:read:write:share)',
    'kt4-validate-1:user_limited@example.com:1:0:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', share_name, user, `read`, `write`, `share`)) FROM tabDocShare
     WHERE share_doctype = 'KT Validate' AND share_name LIKE 'kt4-%')
  UNION ALL SELECT 'v4 Tag/ToDo (tag:document; ToDo:allocated_to:reference)',
    'kt4-tag-a:kt4-simple-tag-1 kt4-tag-a:kt4-simple-tag-2 kt4-tag-b:kt4-simple-tag-1 | kt4-todo-1:Administrator:kt4-simple-tag-1 kt4-todo-2:user_website@example.com:kt4-simple-tag-2',
    (SELECT CONCAT(
      (SELECT GROUP_CONCAT(CONCAT(tag, ':', document_name) ORDER BY tag, document_name SEPARATOR ' ') FROM `tabTag Link`
       WHERE document_name LIKE 'kt4-%'), ' | ',
      (SELECT GROUP_CONCAT(CONCAT_WS(':', name, allocated_to, reference_name) ORDER BY name SEPARATOR ' ') FROM tabToDo
       WHERE name LIKE 'kt4-%')))

  -- v4: seed Files F4 and the files on disk (their content is checked by fixtures/files-v4.sha256,
  -- scripts/harness.sh:verify_files).
  UNION ALL SELECT 'v4 File (fingerprint)',
    'd1d5a061b544f3b5f037c4771e88c025',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, IFNULL(file_name, 'NULL'), IFNULL(file_url, 'NULL'), is_private, is_folder,
      IFNULL(attached_to_doctype, 'NULL'), IFNULL(attached_to_name, 'NULL'), IFNULL(attached_to_field, 'NULL'),
      IFNULL(folder, 'NULL'), owner, IFNULL(content_hash, 'NULL'), IFNULL(file_size, 'NULL'), creation)
      ORDER BY name SEPARATOR '\n')) FROM tabFile WHERE name LIKE 'kt4-%' OR name = 'Home/kt4-folder')
  UNION ALL SELECT 'v4 File (name:url:private)',
    'kt4-file-admin-only:/private/files/kt4-admin-only.txt:1 kt4-file-limited:/private/files/kt4-limited.txt:1 kt4-file-pixel:/files/kt4-pixel.png:0 kt4-file-private:/private/files/kt4-private.txt:1 kt4-file-public:/files/kt4-public.txt:0 kt4-file-remote-1:https://example.com/files/kt4-remote-1.pdf:0 kt4-file-remote-2:https://example.com/files/kt4-remote-2.pdf:0 kt4-file-restricted:/private/files/kt4-restricted.txt:1',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, file_url, is_private) ORDER BY name SEPARATOR ' ') FROM tabFile
     WHERE name LIKE 'kt4-%')
  UNION ALL SELECT 'v4 attachments of kt4-attach-1 = max_attachments',
    '3',
    (SELECT COUNT(*) FROM tabFile WHERE attached_to_doctype = 'KT Attach' AND attached_to_name = 'kt4-attach-1')
  UNION ALL SELECT 'v4 Comment side effects (fingerprint)',
    '6dcc26220867f4214296a04e408ce984',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, comment_type, IFNULL(reference_doctype, 'NULL'),
      IFNULL(reference_name, 'NULL'), IFNULL(content, 'NULL'), owner, creation) ORDER BY name SEPARATOR '\n'))
     FROM tabComment WHERE name LIKE 'kt4-%')

  -- v4: new Document Naming Rules (only new DocTypes; counter 0).
  UNION ALL SELECT 'v4 Document Naming Rule (name:doctype:prefix:digits:priority:counter)',
    'kt4-dnr-comma:KT Rule Comma:KT4K-:4:1:0 kt4-dnr-err:KT Rule Err:KT4E-:4:1:0 kt4-dnr-json:KT Rule V4:KT4J-:4:3:0 kt4-dnr-repr:KT Rule V4:KT4R-:4:2:0 kt4-dnr-table:KT Rule V4:KT4T-:4:4:0 kt4-dnr-upper:KT Rule Col:KT4U-:4:1:0 kt4-dnr-when:KT Rule V4:KT4W-:4:1:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, document_type, prefix, prefix_digits, priority, counter)
      ORDER BY name SEPARATOR ' ') FROM `tabDocument Naming Rule` WHERE name LIKE 'kt4-%')
  UNION ALL SELECT 'v4 Document Naming Rule Condition',
    'kt4-dnr-comma a,b = x | kt4-dnr-err docstatus > 0 | kt4-dnr-json category = Json | kt4-dnr-json payload = {"k": 1} | kt4-dnr-repr category = Json | kt4-dnr-repr code = {''k'': 1} | kt4-dnr-table category = Table | kt4-dnr-table rows != kt4-none | kt4-dnr-upper Category = Upper | kt4-dnr-when category = When | kt4-dnr-when when > 2026-01-01 00:00:00',
    (SELECT GROUP_CONCAT(CONCAT_WS(' ', parent, field, `condition`, value) ORDER BY parent, idx SEPARATOR ' | ')
     FROM `tabDocument Naming Rule Condition` WHERE parenttype = 'Document Naming Rule' AND parent LIKE 'kt4-%')
  UNION ALL SELECT 'v4 Document Naming Rule counters all 0',
    '0',
    (SELECT CAST(IFNULL(SUM(counter), 0) AS CHAR) FROM `tabDocument Naming Rule`)

  -- v4: Desk navigation (boot B1-B12).
  UNION ALL SELECT 'v4 Workspace KT (name:public:for_user:module:sequence)',
    'KT Private-user_limited@example.com:0:user_limited@example.com:Karat Fixtures:63.000000000:2026-12-01 22:00:04.000004 KT Role Workspace:1::Karat Fixtures:62.000000000:2026-12-01 22:00:03.000003 KT Workspace:1::Karat Fixtures:60.000000000:2026-12-01 22:00:01.000001 KT Workspace Charts:1::Karat Fixtures:61.000000000:2026-12-01 22:00:02.000002',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, public, IFNULL(for_user, ''), module, sequence_id, creation)
      ORDER BY name SEPARATOR ' ') FROM tabWorkspace WHERE name LIKE 'KT %')
  UNION ALL SELECT 'v4 Workspace KT children (fingerprint)',
    '9c4008be39e5425dd62c6ff06f0d7988',
    (SELECT MD5(GROUP_CONCAT(x ORDER BY x SEPARATOR '\n')) FROM (
       SELECT CONCAT_WS('|', 'shortcut', parent, idx, type, link_to, label, IFNULL(stats_filter, ''), IFNULL(format, '')) x
         FROM `tabWorkspace Shortcut` WHERE parent LIKE 'KT %'
       UNION ALL SELECT CONCAT_WS('|', 'link', parent, idx, type, label, IFNULL(link_type, ''), IFNULL(link_to, ''),
         IFNULL(dependencies, ''), onboard) FROM `tabWorkspace Link` WHERE parent LIKE 'KT %'
       UNION ALL SELECT CONCAT_WS('|', 'quick_list', parent, idx, document_type, label, IFNULL(quick_list_filter, ''))
         FROM `tabWorkspace Quick List` WHERE parent LIKE 'KT %'
       UNION ALL SELECT CONCAT_WS('|', 'number_card', parent, idx, number_card_name, label)
         FROM `tabWorkspace Number Card` WHERE parent LIKE 'KT %'
       UNION ALL SELECT CONCAT_WS('|', 'chart', parent, idx, chart_name, label) FROM `tabWorkspace Chart`
         WHERE parent LIKE 'KT %'
       UNION ALL SELECT CONCAT_WS('|', 'custom_block', parent, idx, custom_block_name, label)
         FROM `tabWorkspace Custom Block` WHERE parent LIKE 'KT %'
       UNION ALL SELECT CONCAT_WS('|', 'role', parent, role) FROM `tabHas Role`
         WHERE parenttype = 'Workspace' AND parent LIKE 'KT %'
       UNION ALL SELECT CONCAT_WS('|', 'content', name, MD5(content)) FROM tabWorkspace WHERE name LIKE 'KT %') t)
  UNION ALL SELECT 'v4 Sidebar KT Sidebar (standard:module:app:item)',
    'KT Sidebar:1:Karat Fixtures:karat_fixtures:16',
    (SELECT CONCAT_WS(':', name, standard, module, IFNULL(app, ''),
      (SELECT COUNT(*) FROM `tabSidebar Item` WHERE parenttype = 'Sidebar' AND parent = 'KT Sidebar'))
     FROM tabSidebar WHERE name = 'KT Sidebar')
  UNION ALL SELECT 'v4 Sidebar Item KT Sidebar (fingerprint)',
    '12352bca9babb126f967fcd3fa6ad48d',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', idx, type, IFNULL(label, ''), IFNULL(link_type, ''), IFNULL(link_to, ''),
      IFNULL(url, ''), IFNULL(filters, ''), hidden, child, collapsible, indent, is_default_module, keep_closed,
      open_in_new_tab, IFNULL(icon, '')) ORDER BY idx SEPARATOR '\n'))
     FROM `tabSidebar Item` WHERE parenttype = 'Sidebar' AND parent = 'KT Sidebar')
  UNION ALL SELECT 'v4 Custom Sidebar (name:sidebar:user:item)',
    'kt4-layer-1::user_limited@example.com:1 kt4-layer-2:KT Sidebar:user_limited@example.com:1 kt4-layer-3:KT Sidebar::2 kt4-layer-4:KT Sidebar:user_perm2@example.com:4',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', c.name, IFNULL(c.sidebar, ''), IFNULL(c.user, ''),
      (SELECT COUNT(*) FROM `tabSidebar Item` i WHERE i.parenttype = 'Custom Sidebar' AND i.parent = c.name))
      ORDER BY c.name SEPARATOR ' ') FROM `tabCustom Sidebar` c)
  UNION ALL SELECT 'v4 Custom Sidebar items (fingerprint)',
    '485577cac6d79f8e923b81a0a5b877c1',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', parent, parentfield, idx, IFNULL(type, ''), IFNULL(label, ''),
      IFNULL(link_type, ''), IFNULL(link_to, ''), hidden, added, IFNULL(`key`, ''), IFNULL(overrides, ''),
      IFNULL(anchors, ''), creation)
      ORDER BY parent, parentfield, idx SEPARATOR '\n')) FROM `tabSidebar Item` WHERE parenttype = 'Custom Sidebar')
  UNION ALL SELECT 'v4 Dock (name:app:user:standard:item:hidden)',
    'kt4-dock-1:frappe::0:14:1 kt4-dock-2:frappe:user_perm2@example.com:0:13:1',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', d.name, d.app, IFNULL(d.user, ''), d.standard,
      (SELECT COUNT(*) FROM `tabDock Item` i WHERE i.parent = d.name),
      (SELECT COUNT(*) FROM `tabDock Item` i WHERE i.parent = d.name AND i.hidden = 1)) ORDER BY d.name SEPARATOR ' ')
     FROM tabDock d WHERE d.standard = 0)
  UNION ALL SELECT 'v4 Dock items (fingerprint)',
    '62881e86a1440c4026b9a3729c259dcc',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', i.parent, i.idx, IFNULL(i.link_to, ''), IFNULL(i.link_type, ''), i.hidden,
      i.creation) ORDER BY i.parent, i.idx SEPARATOR '\n')) FROM `tabDock Item` i JOIN tabDock d ON d.name = i.parent
     WHERE d.standard = 0)
  UNION ALL SELECT 'v4 Custom Workspace (name:visibility:icon:override_sequence:sequence)',
    'Email:Inherit:mail-open:1:2.000000000 Printing:Hidden::0:0.000000000',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, visibility, IFNULL(icon, ''), override_sequence, sequence_id)
      ORDER BY name SEPARATOR ' ') FROM `tabCustom Workspace`)
  UNION ALL SELECT 'v4 new Module Def',
    'Karat Fixtures V4:karat_fixtures:2026-12-01 23:11:41.000701 Private::2026-12-01 23:11:42.000702',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, IFNULL(app_name, ''), creation) ORDER BY name SEPARATOR ' ')
     FROM `tabModule Def` WHERE name IN ('Karat Fixtures V4', 'Private'))
  UNION ALL SELECT 'v4 Report (name:ref:type:standard:owner:role)',
    'kt4-report-admin:KT Simple:Report Builder:No:Administrator:KT User kt4-report-limited:KT Simple:Report Builder:No:user_limited@example.com:KT User,System Manager kt4-report-norole:KT Simple:Report Builder:No:Administrator:',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', r.name, r.ref_doctype, r.report_type, r.is_standard, r.owner,
      IFNULL((SELECT GROUP_CONCAT(h.role ORDER BY h.role) FROM `tabHas Role` h WHERE h.parenttype = 'Report'
        AND h.parent = r.name), '')) ORDER BY r.name SEPARATOR ' ') FROM tabReport r WHERE r.name LIKE 'kt4-%')
  UNION ALL SELECT 'v4 Custom Role',
    'kt4-custom-role:kt4-report-norole:KT User',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', c.name, IFNULL(c.report, ''), (SELECT GROUP_CONCAT(h.role ORDER BY h.role)
      FROM `tabHas Role` h WHERE h.parenttype = 'Custom Role' AND h.parent = c.name))) FROM `tabCustom Role` c
     WHERE c.name LIKE 'kt4-%')
  UNION ALL SELECT 'v4 Number Card/Dashboard Chart/Dashboard',
    'kt4-card-errorlog:Error Log:1 kt4-card-simple:KT Simple:1 | kt4-chart-errorlog:Error Log:Count:1 kt4-chart-simple:KT Simple:Group By:1 | kt4-dashboard:Karat Fixtures',
    (SELECT CONCAT_WS(' | ',
      (SELECT GROUP_CONCAT(CONCAT_WS(':', name, document_type, is_public) ORDER BY name SEPARATOR ' ') FROM `tabNumber Card`
       WHERE name LIKE 'kt4-%'),
      (SELECT GROUP_CONCAT(CONCAT_WS(':', name, document_type, chart_type, is_public) ORDER BY name SEPARATOR ' ')
       FROM `tabDashboard Chart` WHERE name LIKE 'kt4-%'),
      (SELECT GROUP_CONCAT(CONCAT_WS(':', name, module) ORDER BY name SEPARATOR ' ') FROM tabDashboard WHERE name LIKE 'kt4-%')))
  UNION ALL SELECT 'v4 Custom HTML Block/Custom Icon (name:role/md5 svg)',
    'kt4-html-admin:System Manager:f20dfc9f6c143cf5e68ad0dca9e1b731 kt4-html-user:KT User:5c8ccc26d61d4abf4be9c3514732e425 | kt4-icon-plain:be82bc2c96cc8cc4dd05ede79735b3af kt4-icon-stroke:5935d17e1fdbbabce18e538b93447379',
    (SELECT CONCAT_WS(' | ',
      (SELECT GROUP_CONCAT(CONCAT_WS(':', b.name, (SELECT GROUP_CONCAT(h.role) FROM `tabHas Role` h
        WHERE h.parenttype = 'Custom HTML Block' AND h.parent = b.name), MD5(b.html)) ORDER BY b.name SEPARATOR ' ')
       FROM `tabCustom HTML Block` b WHERE b.name LIKE 'kt4-%'),
      (SELECT GROUP_CONCAT(CONCAT_WS(':', name, MD5(svg)) ORDER BY name SEPARATOR ' ') FROM `tabCustom Icon`
       WHERE name LIKE 'kt4-%')))
  UNION ALL SELECT 'v4 Letter Head/Web Form/List View Settings/Website Route Meta',
    'kt4-letter-head:0:HTML | kt4-web-form:kt4-web-form:KT Simple:1:1:1:0 | KT Link V4:1:1 | me:description:Halaman akun fixture KT4',
    (SELECT CONCAT_WS(' | ',
      (SELECT GROUP_CONCAT(CONCAT_WS(':', name, is_default, source) SEPARATOR ' ') FROM `tabLetter Head` WHERE name LIKE 'kt4-%'),
      (SELECT GROUP_CONCAT(CONCAT_WS(':', name, route, doc_type, published, key_required, allow_edit, is_standard)
        SEPARATOR ' ') FROM `tabWeb Form` WHERE name LIKE 'kt4-%'),
      (SELECT GROUP_CONCAT(CONCAT_WS(':', name, disable_count, disable_comment_count) SEPARATOR ' ')
        FROM `tabList View Settings` WHERE name = 'KT Link V4'),
      (SELECT GROUP_CONCAT(CONCAT_WS(':', m.name, t.`key`, t.value) SEPARATOR ' ') FROM `tabWebsite Route Meta` m
        JOIN `tabWebsite Meta Tag` t ON t.parent = m.name AND t.parenttype = 'Website Route Meta' WHERE m.name = 'me')))
  UNION ALL SELECT 'v4 child creation = parent (User, Notification Settings, Report, Custom Sidebar, Dock)',
    '0',
    (SELECT (SELECT COUNT(*) FROM `tabHas Role` c JOIN tabUser p ON p.name = c.parent
        WHERE c.parenttype = 'User' AND p.name IN ('user_perm2@example.com', 'user_nosettings@example.com') AND c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabUser Social Login` c JOIN tabUser p ON p.name = c.parent
        WHERE p.name IN ('user_perm2@example.com', 'user_nosettings@example.com') AND c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabBlock Module` c JOIN tabUser p ON p.name = c.parent
        WHERE p.name IN ('user_perm2@example.com', 'user_nosettings@example.com') AND c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabNotification Type Preference` c JOIN `tabNotification Settings` p ON p.name = c.parent
        WHERE p.name IN ('user_perm2@example.com', 'user_nosettings@example.com') AND c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabHas Role` c JOIN tabReport p ON p.name = c.parent
        WHERE c.parenttype = 'Report' AND p.name LIKE 'kt4-%' AND c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabSidebar Item` c JOIN `tabCustom Sidebar` p ON p.name = c.parent
        WHERE c.parenttype = 'Custom Sidebar' AND c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabDock Item` c JOIN tabDock p ON p.name = c.parent
        WHERE p.standard = 0 AND c.creation <> p.creation))
  UNION ALL SELECT 'v4 fixed timestamps of side effects (DocShare/Comment/Tag Link/Custom Sidebar/Dock/DefaultValue kt4-)',
    '0',
    (SELECT (SELECT COUNT(*) FROM tabDocShare WHERE name LIKE 'kt4-%' AND creation >= '2026-12-02')
      + (SELECT COUNT(*) FROM tabComment WHERE name LIKE 'kt4-%' AND creation >= '2026-12-02')
      + (SELECT COUNT(*) FROM `tabTag Link` WHERE name LIKE 'kt4-%' AND creation >= '2026-12-02')
      + (SELECT COUNT(*) FROM `tabCustom Sidebar` WHERE creation >= '2026-12-02')
      + (SELECT COUNT(*) FROM tabDock WHERE standard = 0 AND creation >= '2026-12-02')
      + (SELECT COUNT(*) FROM tabDefaultValue WHERE name LIKE 'kt4-%' AND creation >= '2026-12-02'))

  -- v5: meta of the new DocTypes (module `Karat Fixtures V5`, JSON in karat_fixtures_v5, all controllers are `pass`).
  UNION ALL SELECT 'v5 DocType Karat Fixtures V5',
    'KT Customize,KT Customize Row,KT Customized,KT Customized Row,KT Perm Target,KT Queued Submit,KT Timeline',
    (SELECT GROUP_CONCAT(name ORDER BY name SEPARATOR ',') FROM tabDocType WHERE module = 'Karat Fixtures V5')
  UNION ALL SELECT 'v5 meta (autoname:istable:submittable:track_changes:queue:title:search:sort:custom:engine)',
    'KT Customize:hash:0:0:1:0:title::creation DESC:0:InnoDB KT Customize Row:hash:1:0:0:0:::creation DESC:0:InnoDB KT Customized:hash:0:0:1:0:title:title:creation DESC:0:InnoDB KT Customized Row:hash:1:0:0:0:::creation DESC:0:InnoDB KT Perm Target:hash:0:0:0:0:title::creation DESC:0:InnoDB KT Queued Submit:hash:0:1:0:1:title::creation DESC:0:InnoDB KT Timeline:hash:0:0:1:0:title::creation DESC:0:InnoDB',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, IFNULL(autoname, ''), istable, is_submittable, track_changes,
      queue_in_background, IFNULL(title_field, ''), IFNULL(search_fields, ''), CONCAT(sort_field, ' ', sort_order), custom,
      engine) ORDER BY name SEPARATOR ' ') FROM tabDocType WHERE module = 'Karat Fixtures V5')
  UNION ALL SELECT 'v5 DocField (fingerprint)',
    '4a760850e9ee96f3c69f91fc5de50ede',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', parent, idx, fieldname, fieldtype, IFNULL(label, 'NULL'), IFNULL(options, 'NULL'),
      reqd, permlevel, in_list_view, search_index, IFNULL(`precision`, 'NULL'), IFNULL(`default`, 'NULL'), hidden, no_copy,
      read_only) ORDER BY parent, idx SEPARATOR '\n'))
     FROM tabDocField WHERE parenttype = 'DocType' AND parent IN (SELECT name FROM tabDocType WHERE module = 'Karat Fixtures V5'))
  UNION ALL SELECT 'v5 DocPerm (role:permlevel:read:write:create:delete:submit:cancel:amend:share)',
    'KT Customize:System Manager:0:1:1:1:1:0:0:0:1 KT Customize:KT User:0:1:1:1:0:0:0:0:0 KT Customized:System Manager:0:1:1:1:1:0:0:0:1 KT Customized:KT User:0:1:1:1:0:0:0:0:0 KT Perm Target:System Manager:0:1:1:1:1:0:0:0:1 KT Perm Target:System Manager:1:1:1:0:0:0:0:0:0 KT Queued Submit:System Manager:0:1:1:1:1:1:1:1:1 KT Queued Submit:KT User:0:1:1:1:1:1:1:1:1 KT Timeline:System Manager:0:1:1:1:1:0:0:0:1 KT Timeline:KT User:0:1:1:1:0:0:0:0:1',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', parent, role, permlevel, `read`, `write`, `create`, `delete`, submit, cancel, amend,
      `share`) ORDER BY parent, idx SEPARATOR ' ')
     FROM tabDocPerm WHERE parent IN (SELECT name FROM tabDocType WHERE module = 'Karat Fixtures V5'))
  UNION ALL SELECT 'v5 no Custom DocPerm and DNR on the v5 DocTypes', '0',
    (SELECT (SELECT COUNT(*) FROM `tabCustom DocPerm` WHERE parent IN (SELECT name FROM tabDocType WHERE module = 'Karat Fixtures V5'))
      + (SELECT COUNT(*) FROM `tabDocument Naming Rule` WHERE document_type IN (SELECT name FROM tabDocType WHERE module = 'Karat Fixtures V5')))
  UNION ALL SELECT 'v5 sequence (no new sequence)',
    'flow_knowledge_chunk_id_seq,kt_autoinc_id_seq,web_form_list_column_id_seq',
    (SELECT GROUP_CONCAT(TABLE_NAME ORDER BY TABLE_NAME) FROM information_schema.TABLES
     WHERE TABLE_SCHEMA = DATABASE() AND TABLE_TYPE = 'SEQUENCE')
  UNION ALL SELECT 'v5 new Module Def',
    'Karat Fixtures V5:karat_fixtures:2026-12-02 23:03:21.000201',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, IFNULL(app_name, ''), creation) ORDER BY name SEPARATOR ' ')
     FROM `tabModule Def` WHERE name = 'Karat Fixtures V5')

  -- v5 F2: standard customizations of KT Customized (Custom Field, Property Setter, columns and indexes made by
  -- updatedb).
  UNION ALL SELECT 'v5 Custom Field (name:fieldtype:label:insert_after:in_list_view:search_index:options:idx:system:creation)',
    'KT Customized Row-custom_row_note:Data:Row Note:item:0:0::1:0:2026-12-02 04:00:13.000013 KT Customized-custom_grade:Select:Grade:custom_score:0:0:A/B/C:6:0:2026-12-02 04:00:12.000012 KT Customized-custom_note:Data:Note:title:1:0::1:0:2026-12-02 04:00:10.000010 KT Customized-custom_score:Int:Score:amount:0:1::5:0:2026-12-02 04:00:11.000011',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, fieldtype, label, IFNULL(insert_after, ''), in_list_view, search_index,
      REPLACE(IFNULL(options, ''), '\n', '/'), idx, is_system_generated, creation) ORDER BY name SEPARATOR ' ')
     FROM `tabCustom Field` WHERE dt LIKE 'KT %')
  UNION ALL SELECT 'v5 Property Setter (fingerprint)',
    'c2cbe0a5d86c2bc4d3eec0b8a8509f25',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, doctype_or_field, doc_type, IFNULL(field_name, 'NULL'), property,
      property_type, value, is_system_generated, IFNULL(module, 'NULL'), creation) ORDER BY name SEPARATOR '\n'))
     FROM `tabProperty Setter` WHERE doc_type LIKE 'KT %')
  UNION ALL SELECT 'v5 Property Setter (name)',
    'KT Customized-category-reqd,KT Customized-description-hidden,KT Customized-main-field_order,KT Customized-main-search_fields,KT Customized-main-sort_field,KT Customized-main-sort_order,KT Customized-main-title_field,KT Customized-status-default,KT Customized-status-options,KT Customized-title-label',
    (SELECT GROUP_CONCAT(name ORDER BY name SEPARATOR ',') FROM `tabProperty Setter` WHERE doc_type LIKE 'KT %')
  UNION ALL SELECT 'v5 columns of KT Customized/Row (column:type:null:default:key)',
    'tabKT Customized:title:varchar(140):YES:NULL: tabKT Customized:category:varchar(140):YES:NULL: tabKT Customized:status:varchar(140):YES:''Active'': tabKT Customized:amount:decimal(21,9):NO:0.000000000: tabKT Customized:description:text:YES:NULL: tabKT Customized:custom_note:varchar(140):YES:NULL: tabKT Customized:custom_score:int(11):NO:0:MUL tabKT Customized:custom_grade:varchar(140):YES:NULL: tabKT Customized Row:custom_row_note:varchar(140):YES:NULL:',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', TABLE_NAME, COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, IFNULL(COLUMN_DEFAULT, '<NULL>'),
      COLUMN_KEY) ORDER BY TABLE_NAME, ORDINAL_POSITION SEPARATOR ' ')
     FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME IN ('tabKT Customized', 'tabKT Customized Row')
       AND (COLUMN_NAME LIKE 'custom\_%' OR COLUMN_NAME IN ('title', 'category', 'status', 'amount', 'description')))
  UNION ALL SELECT 'v5 indexes of the v5 tables (table:index:column:non_unique)',
    'tabKT Customize:creation:creation:1 tabKT Customize:PRIMARY:name:0 tabKT Customize Row:parent:parent:1 tabKT Customize Row:PRIMARY:name:0 tabKT Customized:creation:creation:1 tabKT Customized:custom_score_index:custom_score:1 tabKT Customized:PRIMARY:name:0 tabKT Customized Row:parent:parent:1 tabKT Customized Row:PRIMARY:name:0 tabKT Perm Target:creation:creation:1 tabKT Perm Target:PRIMARY:name:0 tabKT Queued Submit:amended_from:amended_from:1 tabKT Queued Submit:creation:creation:1 tabKT Queued Submit:PRIMARY:name:0 tabKT Timeline:creation:creation:1 tabKT Timeline:PRIMARY:name:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', TABLE_NAME, INDEX_NAME, COLUMN_NAME, NON_UNIQUE) ORDER BY TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX
      SEPARATOR ' ') FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = DATABASE()
       AND TABLE_NAME IN ('tabKT Customize', 'tabKT Customize Row', 'tabKT Customized', 'tabKT Customized Row',
         'tabKT Perm Target', 'tabKT Timeline', 'tabKT Queued Submit'))

  -- v5 F3/F4/F6/F9/F11: users, roles, profile, group, Session Default.
  UNION ALL SELECT 'v5 new Roles (name:desk_access:is_custom:creation)',
    'KT Custom Role:1:1:2026-12-02 00:00:02.000002 KT Manager:1:0:2026-12-02 00:00:01.000001',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, desk_access, is_custom, creation) ORDER BY name SEPARATOR ' ')
     FROM tabRole WHERE name IN ('KT Manager', 'KT Custom Role'))
  UNION ALL SELECT 'v5 new Users (name:enabled:user_type:first_name:time_zone:api_key:creation)',
    'user_follow@example.com:1:System User:User Follow:Asia/Jakarta::2026-12-02 01:00:03.000003 user_lockout@example.com:1:System User:User Lockout:Asia/Jakarta::2026-12-02 01:00:02.000002 user_nonotif@example.com:1:System User:User NoNotif:Asia/Jakarta::2026-12-02 01:00:04.000004 user_sysmgr@example.com:1:System User:User SysMgr:Asia/Jakarta:ktsysmgrkey0001:2026-12-02 01:00:01.000001',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, enabled, user_type, first_name, IFNULL(time_zone, ''), IFNULL(api_key, ''), creation)
      ORDER BY name SEPARATOR ' ') FROM tabUser WHERE name IN ('user_sysmgr@example.com', 'user_lockout@example.com',
        'user_follow@example.com', 'user_nonotif@example.com'))
  UNION ALL SELECT 'v5 Has Role of the new users',
    'user_follow@example.com:KT User user_lockout@example.com:KT User user_nonotif@example.com:KT User user_sysmgr@example.com:KT User user_sysmgr@example.com:System Manager',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', parent, role) ORDER BY parent, role SEPARATOR ' ') FROM `tabHas Role`
     WHERE parenttype = 'User' AND parent IN ('user_sysmgr@example.com', 'user_lockout@example.com',
       'user_follow@example.com', 'user_nonotif@example.com'))
  UNION ALL SELECT 'v5 follow settings of the new users (notify:frequency:created:commented:liked:shared:assigned)',
    'user_follow@example.com:1:Daily:1:1:1:1:1 user_lockout@example.com:0:Daily:0:0:0:0:0 user_nonotif@example.com:0:Daily:0:0:0:0:0 user_sysmgr@example.com:0:Daily:0:0:0:0:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, document_follow_notify, IFNULL(document_follow_frequency, ''),
      follow_created_documents, follow_commented_documents, follow_liked_documents, follow_shared_documents,
      follow_assigned_documents) ORDER BY name SEPARATOR ' ') FROM tabUser WHERE name IN ('user_sysmgr@example.com',
        'user_lockout@example.com', 'user_follow@example.com', 'user_nonotif@example.com'))
  UNION ALL SELECT 'v5 Notification Settings of the new users (name:enabled:creation=modified:child)',
    'user_follow@example.com:1:1:4 user_lockout@example.com:1:1:4 user_nonotif@example.com:0:1:4 user_sysmgr@example.com:1:1:4',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', p.name, p.enabled, p.creation = p.modified,
      (SELECT COUNT(*) FROM `tabNotification Type Preference` c WHERE c.parent = p.name AND c.parenttype = 'Notification Settings'))
      ORDER BY p.name SEPARATOR ' ') FROM `tabNotification Settings` p WHERE p.name IN ('user_sysmgr@example.com',
        'user_lockout@example.com', 'user_follow@example.com', 'user_nonotif@example.com'))
  UNION ALL SELECT 'v5 Notification Settings creation = User creation', '0',
    (SELECT COUNT(*) FROM `tabNotification Settings` n JOIN tabUser u ON u.name = n.name
     WHERE n.name IN ('user_sysmgr@example.com', 'user_lockout@example.com', 'user_follow@example.com',
       'user_nonotif@example.com') AND (n.creation <> u.creation OR n.modified <> u.creation))
  UNION ALL SELECT 'v5 __Auth of the new users (name:fieldname:encrypted)',
    'user_follow@example.com:password:0 user_lockout@example.com:password:0 user_nonotif@example.com:password:0 user_sysmgr@example.com:api_secret:1 user_sysmgr@example.com:password:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, fieldname, encrypted) ORDER BY name, fieldname SEPARATOR ' ') FROM __Auth
     WHERE doctype = 'User' AND name IN ('user_sysmgr@example.com', 'user_lockout@example.com', 'user_follow@example.com',
       'user_nonotif@example.com'))
  UNION ALL SELECT 'v5 Contact of the new users (job create_contact done before the snapshot)',
    'User Follow:user_follow@example.com User Lockout:user_lockout@example.com User NoNotif:user_nonotif@example.com User SysMgr:user_sysmgr@example.com',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, user) ORDER BY name SEPARATOR ' ') FROM tabContact
     WHERE user IN ('user_sysmgr@example.com', 'user_lockout@example.com', 'user_follow@example.com', 'user_nonotif@example.com'))
  UNION ALL SELECT 'v5 DefaultValue time_zone of the new users',
    'kt5-default-1:user_sysmgr@example.com:Asia/Jakarta kt5-default-2:user_lockout@example.com:Asia/Jakarta kt5-default-3:user_follow@example.com:Asia/Jakarta kt5-default-4:user_nonotif@example.com:Asia/Jakarta',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, parent, defvalue) ORDER BY name SEPARATOR ' ') FROM tabDefaultValue
     WHERE parent IN ('user_sysmgr@example.com', 'user_lockout@example.com', 'user_follow@example.com',
       'user_nonotif@example.com'))
  UNION ALL SELECT 'v5 Role Profile/User Group/Session Default',
    'KT Profile:KT User:2026-12-02 02:00:01.000001 | kt5-group:user_limited@example.com:1 kt5-group:user_follow@example.com:2 | kt5-session-default-1:Session Default Settings:session_defaults:KT Simple:1:2026-12-02 02:00:03.000003',
    (SELECT CONCAT_WS(' | ',
      (SELECT GROUP_CONCAT(CONCAT_WS(':', p.name, h.role, p.creation) ORDER BY h.idx SEPARATOR ' ') FROM `tabRole Profile` p
        JOIN `tabHas Role` h ON h.parent = p.name AND h.parenttype = 'Role Profile'),
      (SELECT GROUP_CONCAT(CONCAT_WS(':', g.name, m.user, m.idx) ORDER BY m.idx SEPARATOR ' ') FROM `tabUser Group` g
        JOIN `tabUser Group Member` m ON m.parent = g.name AND m.parenttype = 'User Group'),
      (SELECT GROUP_CONCAT(CONCAT_WS(':', name, parent, parentfield, ref_doctype, idx, creation) ORDER BY idx SEPARATOR ' ')
        FROM `tabSession Default`)))

  -- v5 F1/F2/F5/F7/F12: seed documents.
  UNION ALL SELECT 'v5 KT Customize (fingerprint, including child rows)',
    'c6e897dfd5dcd6f2fdbc92929267ac62',
    (SELECT MD5(CONCAT(
      (SELECT GROUP_CONCAT(CONCAT_WS('|', name, title, IFNULL(code, 'NULL'), qty, rate, IFNULL(status, 'NULL'),
        IFNULL(simple, 'NULL'), flag, IFNULL(posting_date, 'NULL'), IFNULL(description, 'NULL'), IFNULL(notes, 'NULL'),
        owner, modified_by, creation, modified, docstatus) ORDER BY name SEPARATOR '\n') FROM `tabKT Customize` WHERE name LIKE 'kt5-%'),
      '\n--\n',
      (SELECT GROUP_CONCAT(CONCAT_WS('|', parent, parentfield, parenttype, idx, IFNULL(item, 'NULL'), qty, creation, owner)
        ORDER BY parent, idx SEPARATOR '\n') FROM `tabKT Customize Row` WHERE parent LIKE 'kt5-%'))))
  UNION ALL SELECT 'v5 KT Customized (fingerprint, including custom columns and children)',
    'e3f75fac91f5a9bfcb4e8a5ab55b38e0',
    (SELECT MD5(CONCAT(
      (SELECT GROUP_CONCAT(CONCAT_WS('|', name, title, IFNULL(category, 'NULL'), IFNULL(status, 'NULL'), amount,
        IFNULL(simple, 'NULL'), IFNULL(description, 'NULL'), IFNULL(custom_note, 'NULL'), custom_score,
        IFNULL(custom_grade, 'NULL'), owner, creation, modified) ORDER BY name SEPARATOR '\n')
        FROM `tabKT Customized` WHERE name LIKE 'kt5-%'),
      '\n--\n',
      (SELECT GROUP_CONCAT(CONCAT_WS('|', parent, idx, IFNULL(item, 'NULL'), qty, IFNULL(custom_row_note, 'NULL'), creation)
        ORDER BY parent, idx SEPARATOR '\n') FROM `tabKT Customized Row` WHERE parent LIKE 'kt5-%'))))
  UNION ALL SELECT 'v5 KT Perm Target/KT Queued Submit (doctype:name:title:owner:docstatus:creation)',
    'KT Perm Target:kt5-permtarget-1:Target satu:kt-simple-seed-1:rahasia satu:Administrator:0:2026-12-02 06:00:01.000001 KT Perm Target:kt5-permtarget-2:Target dua::rahasia dua:Administrator:0:2026-12-02 06:00:02.000002 KT Queued Submit:kt5-queued-1:Queued draft 1:5.000000000:Administrator:0:2026-12-02 06:00:03.000003',
    (SELECT CONCAT_WS(' ',
      (SELECT GROUP_CONCAT(CONCAT_WS(':', 'KT Perm Target', name, title, IFNULL(simple, ''), IFNULL(secret, ''), owner, docstatus,
        creation) ORDER BY name SEPARATOR ' ') FROM `tabKT Perm Target` WHERE name LIKE 'kt5-%'),
      (SELECT GROUP_CONCAT(CONCAT_WS(':', 'KT Queued Submit', name, title, amount, owner, docstatus, creation)
        ORDER BY name SEPARATOR ' ') FROM `tabKT Queued Submit` WHERE name LIKE 'kt5-%')))
  UNION ALL SELECT 'v5 kt5-badtoken (password column:creation:__Auth encrypted:md5 token)',
    '*****:2026-12-02 07:00:01.000001:1:02fa3ae40754eefc4398b96c5deffc6a',
    (SELECT CONCAT_WS(':', t.password, t.creation, a.encrypted, MD5(a.password)) FROM `tabKT Types` t
     JOIN __Auth a ON a.doctype = 'KT Types' AND a.name = t.name AND a.fieldname = 'password' WHERE t.name = 'kt5-badtoken')

  -- v5 F8/F9/F10: seed timeline on KT Timeline.
  UNION ALL SELECT 'v5 KT Timeline (fingerprint, including _liked_by/_assign/_comments)',
    'f39c1659a2467072c212942a0de32fde',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, title, IFNULL(stage, 'NULL'), IFNULL(assigned_to, 'NULL'),
      IFNULL(description, 'NULL'), IFNULL(_liked_by, 'NULL'), IFNULL(_assign, 'NULL'), IFNULL(_comments, 'NULL'),
      IFNULL(_user_tags, 'NULL'), owner, modified_by, creation, modified) ORDER BY name SEPARATOR '\n'))
     FROM `tabKT Timeline` WHERE name LIKE 'kt5-%')
  UNION ALL SELECT 'v5 KT Timeline short (name:stage:assigned_to:_liked_by:_assign)',
    'kt5-timeline-1:Review:user_limited@example.com:["user_limited@example.com"]:["user_limited@example.com"] kt5-timeline-2:Draft:::',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, IFNULL(stage, ''), IFNULL(assigned_to, ''), IFNULL(_liked_by, ''),
      IFNULL(_assign, '')) ORDER BY name SEPARATOR ' ') FROM `tabKT Timeline` WHERE name LIKE 'kt5-%')
  UNION ALL SELECT 'v5 Comment kt5 (fingerprint)',
    'f00223b8569500280f73d86e996b1c48',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, comment_type, IFNULL(reference_doctype, 'NULL'), IFNULL(reference_name, 'NULL'),
      IFNULL(comment_email, 'NULL'), IFNULL(comment_by, 'NULL'), published, IFNULL(content, 'NULL'), owner, creation, modified)
      ORDER BY name SEPARATOR '\n')) FROM tabComment WHERE name LIKE 'kt5-%')
  UNION ALL SELECT 'v5 Comment kt5 (name:type:reference)',
    'kt5-cmt-html:Comment:kt5-timeline-1 kt5-cmt-like:Like:kt5-timeline-1 kt5-cmt-markdown:Comment:kt5-timeline-1 kt5-cmt-published:Comment:kt5-timeline-1 kt5-comment-1:Shared:user_sysmgr@example.com kt5-comment-10:Shared:kt5-timeline-1 kt5-comment-11:Attachment:kt5-comm-1 kt5-comment-2:Shared:user_lockout@example.com kt5-comment-3:Shared:user_follow@example.com kt5-comment-4:Shared:user_nonotif@example.com kt5-comment-5:Assigned:kt5-timeline-1 kt5-comment-6:Assigned:kt5-timeline-1 kt5-comment-7:Assignment Completed:kt5-timeline-1 kt5-comment-8:Assigned:kt5-timeline-1 kt5-comment-9:Assignment Completed:kt5-timeline-1',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, comment_type, IFNULL(reference_name, '')) ORDER BY name SEPARATOR ' ')
     FROM tabComment WHERE name LIKE 'kt5-%')
  UNION ALL SELECT 'v5 ToDo (name:allocated_to:status:reference:creation:modified)',
    'kt5-todo-1:user_limited@example.com:Open:KT Timeline:kt5-timeline-1:2026-12-02 10:00:01.000001:2026-12-02 10:00:01.000001 kt5-todo-2:user_perm@example.com:Closed:KT Timeline:kt5-timeline-1:2026-12-02 10:00:02.000002:2026-12-02 10:00:12.000012 kt5-todo-3:Administrator:Cancelled:KT Timeline:kt5-timeline-1:2026-12-02 10:00:03.000003:2026-12-02 10:00:13.000013',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, allocated_to, status, reference_type, reference_name, creation, modified)
      ORDER BY name SEPARATOR ' ') FROM tabToDo WHERE name LIKE 'kt5-%')
  UNION ALL SELECT 'v5 DocShare (name:user:doctype:name:read:write:share:everyone)',
    'kt5-share-1:user_sysmgr@example.com:User:user_sysmgr@example.com:1:1:1:0 kt5-share-2:user_lockout@example.com:User:user_lockout@example.com:1:1:1:0 kt5-share-3:user_follow@example.com:User:user_follow@example.com:1:1:1:0 kt5-share-4:user_nonotif@example.com:User:user_nonotif@example.com:1:1:1:0 kt5-share-5::KT Timeline:kt5-timeline-1:1:0:0:1',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, IFNULL(user, ''), share_doctype, share_name, `read`, `write`, `share`, everyone)
      ORDER BY name SEPARATOR ' ') FROM tabDocShare WHERE name LIKE 'kt5-%')
  UNION ALL SELECT 'v5 Version (fingerprint) and no Version of ToDo/other seed documents',
    'dfcff202e4352c55997d35d33ab76c6d:0',
    (SELECT CONCAT_WS(':',
      (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, ref_doctype, docname, data, owner, creation) ORDER BY name SEPARATOR '\n'))
        FROM tabVersion WHERE name LIKE 'kt5-%'),
      (SELECT COUNT(*) FROM tabVersion WHERE docname LIKE 'kt5-%' AND name NOT LIKE 'kt5-%')))
  UNION ALL SELECT 'v5 Communication (fingerprint)',
    'd974d022732010422a5b71a8c8ee48e7',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, communication_type, communication_medium, sent_or_received, sender,
      IFNULL(sender_full_name, 'NULL'), recipients, subject, content, status, IFNULL(reference_doctype, 'NULL'),
      IFNULL(reference_name, 'NULL'), IFNULL(reference_owner, 'NULL'), IFNULL(in_reply_to, 'NULL'), has_attachment, seen,
      communication_date, owner, creation, modified) ORDER BY name SEPARATOR '\n')) FROM tabCommunication WHERE name LIKE 'kt5-%')
  UNION ALL SELECT 'v5 Communication Link (parent:doctype:name:title)',
    'kt5-comm-1:KT Timeline:kt5-timeline-1:Timeline satu (revisi)',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', parent, link_doctype, link_name, IFNULL(link_title, '')) ORDER BY parent, idx SEPARATOR ' ')
     FROM `tabCommunication Link` WHERE parent LIKE 'kt5-%')
  UNION ALL SELECT 'v5 File (name:file_name:url:private:attachment:folder:creation)',
    'kt5-file-comm-1:kt5-surat.txt:https://example.com/files/kt5-surat.txt:0:Communication:kt5-comm-1:Home/Attachments:2026-12-02 13:00:10.000010',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, file_name, file_url, is_private, attached_to_doctype, attached_to_name, folder,
      creation) ORDER BY name SEPARATOR ' ') FROM tabFile WHERE name LIKE 'kt5-%')
  UNION ALL SELECT 'v5 Document Follow (name:doctype:docname:user)',
    'kt5-follow-1:KT Timeline:kt5-timeline-1:user_follow@example.com',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, ref_doctype, ref_docname, user) ORDER BY name SEPARATOR ' ')
     FROM `tabDocument Follow` WHERE name LIKE 'kt5-%')

  -- v5: determinism (unique creation, child = parent, side effects with fixed timestamps).
  UNION ALL SELECT 'v5 creation unique', '0',
    (SELECT (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Customize`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Customized`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Perm Target`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Queued Submit`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Timeline`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM tabComment WHERE name LIKE 'kt5-%')
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM tabCommunication WHERE name LIKE 'kt5-%'))
  UNION ALL SELECT 'v5 child creation = parent (User, Notification Settings, Role Profile, User Group, Communication, KT)', '0',
    (SELECT (SELECT COUNT(*) FROM `tabHas Role` c JOIN tabUser p ON p.name = c.parent WHERE c.parenttype = 'User'
        AND p.name IN ('user_sysmgr@example.com', 'user_lockout@example.com', 'user_follow@example.com', 'user_nonotif@example.com')
        AND c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabUser Social Login` c JOIN tabUser p ON p.name = c.parent
        WHERE p.name IN ('user_sysmgr@example.com', 'user_lockout@example.com', 'user_follow@example.com', 'user_nonotif@example.com')
        AND c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabNotification Type Preference` c JOIN `tabNotification Settings` p ON p.name = c.parent
        WHERE p.name IN ('user_sysmgr@example.com', 'user_lockout@example.com', 'user_follow@example.com', 'user_nonotif@example.com')
        AND c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabHas Role` c JOIN `tabRole Profile` p ON p.name = c.parent WHERE c.parenttype = 'Role Profile'
        AND c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabUser Group Member` c JOIN `tabUser Group` p ON p.name = c.parent WHERE c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabCommunication Link` c JOIN tabCommunication p ON p.name = c.parent
        WHERE p.name LIKE 'kt5-%' AND c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabKT Customize Row` c JOIN `tabKT Customize` p ON p.name = c.parent WHERE c.creation <> p.creation)
      + (SELECT COUNT(*) FROM `tabKT Customized Row` c JOIN `tabKT Customized` p ON p.name = c.parent WHERE c.creation <> p.creation))
  UNION ALL SELECT 'v5 fixed timestamps (kt5- rows, Custom Field/Property Setter KT, v5 users/roles before 2026-12-03)', '0',
    (SELECT (SELECT COUNT(*) FROM tabComment WHERE name LIKE 'kt5-%' AND creation >= '2026-12-03')
      + (SELECT COUNT(*) FROM tabDocShare WHERE name LIKE 'kt5-%' AND creation >= '2026-12-03')
      + (SELECT COUNT(*) FROM tabDefaultValue WHERE name LIKE 'kt5-%' AND creation >= '2026-12-03')
      + (SELECT COUNT(*) FROM tabToDo WHERE name LIKE 'kt5-%' AND (creation >= '2026-12-03' OR modified >= '2026-12-03'))
      + (SELECT COUNT(*) FROM `tabCustom Field` WHERE dt LIKE 'KT %' AND (creation >= '2026-12-03' OR modified >= '2026-12-03'))
      + (SELECT COUNT(*) FROM `tabProperty Setter` WHERE doc_type LIKE 'KT %' AND (creation >= '2026-12-03' OR modified >= '2026-12-03'))
      + (SELECT COUNT(*) FROM tabUser WHERE name IN ('user_sysmgr@example.com', 'user_lockout@example.com',
          'user_follow@example.com', 'user_nonotif@example.com') AND modified >= '2026-12-03')
      + (SELECT COUNT(*) FROM tabRole WHERE name IN ('KT Manager', 'KT Custom Role') AND modified >= '2026-12-03')
      + (SELECT COUNT(*) FROM `tabModule Def` WHERE name = 'Karat Fixtures V5' AND creation >= '2026-12-03'))
)
SELECT label, expected, actual, IF(CAST(expected AS BINARY) <=> CAST(actual AS BINARY), 'ok', 'DIFF') AS status FROM v
UNION ALL
SELECT 'TOTAL DIFF', '0', CAST(SUM(NOT (CAST(expected AS BINARY) <=> CAST(actual AS BINARY))) AS CHAR),
  IF(SUM(NOT (CAST(expected AS BINARY) <=> CAST(actual AS BINARY))) = 0, 'ok', 'DIFF') FROM v;
