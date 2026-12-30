-- Checks the content of fixture v3 (docs/m3/plan.md M3-D16, procedure docs/m2/infra.md 5.3 step 5).
--
--   docker compose -p karat-oracle exec -T db mariadb -uroot -pkarat-oracle -N -B <site db> < fixtures/verify-v3.sql
--
-- Each row: check, expected, actual, ok|DIFF (compared as binary); the last row counts DIFF (must be 0). Part "v1" is
-- the same as in fixtures/verify-v2.sql. Part "v2" holds MD5 fingerprints of the v2 seed data computed from snapshot
-- v2 (fixtures/snapshot.sql.gz before v3): fixture v3 must not change names, content, creation, or the tabSeries
-- counters of the old seed. Part "v3" checks the content of seed_v3
-- (oracle/apps/karat_fixtures/karat_fixtures/seed.py) and the meta of the new DocTypes. Not affected by logins and
-- e2e/research data of the M3 stages in the live oracle (documents with a title/name `e2e-…` or `research-…`), except
-- for the tabSeries counters, which only `isolation: reset` scenarios touch, in runs that restore the DB.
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
     FROM `tabUser Permission`)
  UNION ALL SELECT 'v2 DocShare', '49b21d97f7db388f6a300eb3ef4c3703',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, IFNULL(user, 'NULL'), share_doctype, share_name, `read`, `write`, `share`,
      everyone, creation) ORDER BY name SEPARATOR '\n'))
     FROM tabDocShare WHERE share_name NOT IN ('kto-admin-4', 'ktt-shared-1'))
  UNION ALL SELECT 'v2 Custom DocPerm', 'ed2d8437dd8a02ec2af2b99943f53fdd',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, parent, role, permlevel, `read`, `write`, `create`, `delete`)
      ORDER BY name SEPARATOR '\n')) FROM `tabCustom DocPerm`)
  UNION ALL SELECT 'v2 __Auth (v3 without Password)', 'ddee9adc24448005f501596f3147bbe4',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', doctype, name, fieldname, password, encrypted)
      ORDER BY doctype, name, fieldname SEPARATOR '\n')) FROM __Auth WHERE doctype <> 'KT Types' OR name LIKE 'ktt-0%')
  UNION ALL SELECT 'v2 File', '189dbcf6935073678631db0199d41154',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, IFNULL(file_url, 'NULL'), IFNULL(attached_to_doctype, 'NULL'),
      IFNULL(attached_to_name, 'NULL'), creation) ORDER BY name SEPARATOR '\n')) FROM tabFile)
  UNION ALL SELECT 'v2 Comment Attachment/Shared', '630c02d558ab716f1a4f4394062c5b25',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, comment_type, IFNULL(reference_doctype, 'NULL'),
      IFNULL(reference_name, 'NULL'), IFNULL(content, 'NULL'), creation) ORDER BY name SEPARATOR '\n'))
     FROM tabComment WHERE IFNULL(reference_name, '') NOT IN ('kto-admin-4', 'ktt-shared-1')
       AND comment_type IN ('Attachment', 'Shared'))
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
       AND c.parenttype = 'Document Naming Rule')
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
)
SELECT label, expected, actual, IF(CAST(expected AS BINARY) <=> CAST(actual AS BINARY), 'ok', 'DIFF') AS status FROM v
UNION ALL
SELECT 'TOTAL DIFF', '0', CAST(SUM(NOT (CAST(expected AS BINARY) <=> CAST(actual AS BINARY))) AS CHAR),
  IF(SUM(NOT (CAST(expected AS BINARY) <=> CAST(actual AS BINARY))) = 0, 'ok', 'DIFF') FROM v;
