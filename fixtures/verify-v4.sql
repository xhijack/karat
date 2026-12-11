-- Verifikasi isi fixture v4 (docs/m4/plan.md tahap S2, U1; prosedur jendela G1 di docs/m4/handoff-s02.md).
--
--   docker compose -p karat-oracle exec -T db mariadb -uroot -pkarat-oracle -N -B <db site> < fixtures/verify-v4.sql
--
-- Setiap baris: cek, harapan, hasil, ok|BEDA (dibandingkan biner); baris terakhir menghitung BEDA (harus 0).
-- Bagian "v1", "v2", dan "v3" sama dengan fixtures/verify-v3.sql dengan harapan yang sama: fixture v4 tidak boleh
-- mengubah nama, isi, creation, maupun counter seed lama. Cek v2/v3 yang dulu menghitung seluruh tabel (User
-- Permission, DocShare, __Auth, File, Comment Attachment/Shared, Document Naming Rule) kini mengecualikan baris v4
-- (nama `kt4-`, user `user_perm2`/`user_nosettings`, folder `Home/kt4-folder`) dan baris runtime ber-creation sesudah
-- 2026-12-09 (login, e2e, riset; seed v1-v4 semuanya lebih awal). Bagian "v4" memeriksa isi seed_v4
-- (oracle/apps/karat_fixtures/karat_fixtures/seed.py) dan meta DocType modul `Karat Fixtures V4`; harapan bertanda
-- sidik (MD5) diambil dari uji kering S2 (image kandidat karat-oracle:v16.63.1-fx4rc, `bench migrate` atas snapshot v3)
-- dan diulang pada run kedua yang independen. Isi berkas di disk dicek terpisah: fixtures/files-v4.sha256
-- (scripts/harness.sh:verify_files). Tahan terhadap dokumen e2e/riset di oracle hidup (judul/nama `e2e-…`/`research-…`),
-- kecuali counter tabSeries dan Document Naming Rule yang hanya boleh disentuh skenario `isolation: reset`.
WITH v AS (
  -- Data v1 yang tidak boleh disentuh (sama dengan verify-v2.sql).
  SELECT 'v1 kt-simple-seed-1..3' AS cek, '42874b8954a188a4bce76bf470e556f0' AS harapan,
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, title, qty, rate, amount, IFNULL(status, 'NULL'),
      IFNULL(posting_date, 'NULL'), IFNULL(user, 'NULL'), IFNULL(notes, 'NULL'), IFNULL(secret_note, 'NULL'),
      creation, modified, owner, modified_by, docstatus, idx) ORDER BY name SEPARATOR '\n'))
     FROM `tabKT Simple` WHERE name LIKE 'kt-simple-seed-%') AS hasil
  UNION ALL SELECT 'v1 UP user_perm seed-1', '3f1479159eed83ff2165a6a7cd8c070f',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, user, allow, for_value, IFNULL(applicable_for, 'NULL'),
      apply_to_all_doctypes, is_default, hide_descendants, creation, modified) ORDER BY name SEPARATOR '\n'))
     FROM `tabUser Permission` WHERE user = 'user_perm@example.com' AND for_value = 'kt-simple-seed-1')
  UNION ALL SELECT 'v1 password Administrator/user uji', '04789d857d534d36dd35615f44268325',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, fieldname, password, encrypted) ORDER BY name SEPARATOR '\n'))
     FROM __Auth WHERE doctype = 'User' AND fieldname = 'password'
       AND name IN ('Administrator', 'user_limited@example.com', 'user_perm@example.com'))
  UNION ALL SELECT 'v1 baris User', '872f53d4fcbcd8ceb37989ba4c4a761e',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, enabled, user_type, first_name, creation, modified)
      ORDER BY name SEPARATOR '\n'))
     FROM tabUser WHERE name IN ('Administrator', 'Guest', 'user_limited@example.com', 'user_perm@example.com'))
  UNION ALL SELECT 'v1 Has Role user', '14765c2eef9c8b35957340facaa35ec4',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', parent, role) ORDER BY parent, role SEPARATOR '\n'))
     FROM `tabHas Role` WHERE parenttype = 'User'
       AND parent IN ('Administrator', 'Guest', 'user_limited@example.com', 'user_perm@example.com'))

  -- Data seed v2 yang tidak boleh disentuh (sidik dari snapshot v2).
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
     FROM tabDocShare WHERE share_name NOT IN ('kto-admin-4', 'ktt-shared-1') AND name NOT LIKE 'kt4-%'
       AND creation < '2026-12-09')
  UNION ALL SELECT 'v2 Custom DocPerm', 'ed2d8437dd8a02ec2af2b99943f53fdd',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, parent, role, permlevel, `read`, `write`, `create`, `delete`)
      ORDER BY name SEPARATOR '\n')) FROM `tabCustom DocPerm`)
  UNION ALL SELECT 'v2 __Auth (v3 tanpa Password)', 'ddee9adc24448005f501596f3147bbe4',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', doctype, name, fieldname, password, encrypted)
      ORDER BY doctype, name, fieldname SEPARATOR '\n')) FROM __Auth
     WHERE (doctype <> 'KT Types' OR name LIKE 'ktt-0%') AND NOT (doctype = 'User' AND name IN ('user_perm2@example.com', 'user_nosettings@example.com')))
  UNION ALL SELECT 'v2 File', '189dbcf6935073678631db0199d41154',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, IFNULL(file_url, 'NULL'), IFNULL(attached_to_doctype, 'NULL'),
      IFNULL(attached_to_name, 'NULL'), creation) ORDER BY name SEPARATOR '\n')) FROM tabFile
     WHERE name NOT LIKE 'kt4-%' AND name <> 'Home/kt4-folder' AND creation < '2026-12-09')
  UNION ALL SELECT 'v2 Comment Attachment/Shared', '630c02d558ab716f1a4f4394062c5b25',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, comment_type, IFNULL(reference_doctype, 'NULL'),
      IFNULL(reference_name, 'NULL'), IFNULL(content, 'NULL'), creation) ORDER BY name SEPARATOR '\n'))
     FROM tabComment WHERE IFNULL(reference_name, '') NOT IN ('kto-admin-4', 'ktt-shared-1')
       AND comment_type IN ('Attachment', 'Shared') AND name NOT LIKE 'kt4-%' AND creation < '2026-12-09')
  UNION ALL SELECT 'v2 tabSeries (counter seri bawaan)', ':12 KT-:2 KT-SER-2026-:3 KTS-:7',
    (SELECT GROUP_CONCAT(CONCAT(name, ':', current) ORDER BY name SEPARATOR ' ') FROM tabSeries)

  -- v3: meta DocType baru (JSON di karat_fixtures, semua controller `pass`).
  UNION ALL SELECT 'v3 DocType Karat Fixtures',
    'KT AutoInc,KT Child,KT Disable,KT Format,KT Owned,KT Parent,KT Public,KT Ref Doc,KT Ref Doc Item,KT Rule,KT Series,KT Simple,KT Single,KT Submittable,KT Titled,KT Tree,KT Types,KT Types Tag,KT UUID,KT Validate,KT Validate Row,KT Validate Tag',
    (SELECT GROUP_CONCAT(name ORDER BY name SEPARATOR ',') FROM tabDocType WHERE module = 'Karat Fixtures')
  UNION ALL SELECT 'v3 meta DocType baru (autoname:istable:submittable:track_changes:show_title)',
    'KT AutoInc:autoincrement:0:0:0:0 KT Disable:hash:0:0:0:0 KT Format:format:KTF-{YYYY}-{category}-{code}:0:0:0:0 KT Ref Doc:hash:0:1:0:0 KT Ref Doc Item:hash:1:0:0:0 KT Rule:hash:0:0:0:0 KT Titled:hash:0:0:0:1 KT UUID:UUID:0:0:0:0 KT Validate:hash:0:1:1:0 KT Validate Row:hash:1:0:0:0 KT Validate Tag:hash:1:0:0:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, autoname, istable, is_submittable, track_changes, show_title_field_in_link)
      ORDER BY name SEPARATOR ' ') FROM tabDocType WHERE name IN ('KT AutoInc', 'KT Disable', 'KT Format', 'KT Ref Doc',
        'KT Ref Doc Item', 'KT Rule', 'KT Titled', 'KT UUID', 'KT Validate', 'KT Validate Row', 'KT Validate Tag'))
  UNION ALL SELECT 'v3 KT Validate field khusus', 'fc10ea1916ca2c4fa177e3894c416e18',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS(':', parent, fieldname, fieldtype, IFNULL(options, ''), IFNULL(`default`, ''),
      IFNULL(fetch_from, ''), fetch_if_empty, set_only_once, non_negative, IFNULL(`precision`, ''), ignore_xss_filter,
      allow_on_submit, permlevel, mask, length, reqd) ORDER BY parent, idx SEPARATOR '\n'))
     FROM tabDocField WHERE parent IN ('KT Validate', 'KT Validate Row', 'KT Validate Tag'))
  UNION ALL SELECT 'v3 DocPerm KT Validate (role:permlevel:read:write:submit:mask)',
    'KT User:0:1:1:1:0 KT User:1:1:1:0:0 System Manager:0:1:1:1:1 System Manager:1:1:1:0:0 System Manager:2:1:1:0:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', role, permlevel, `read`, `write`, submit, mask) ORDER BY role, permlevel SEPARATOR ' ')
     FROM tabDocPerm WHERE parent = 'KT Validate')
  UNION ALL SELECT 'v3 kolom khusus',
    'tabKT AutoInc.name:bigint(20) tabKT UUID.name:uuid tabKT Validate.big_count:bigint(20) tabKT Validate.ratio:decimal(21,2)',
    (SELECT GROUP_CONCAT(CONCAT(TABLE_NAME, '.', COLUMN_NAME, ':', COLUMN_TYPE) ORDER BY TABLE_NAME, COLUMN_NAME SEPARATOR ' ')
     FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE()
       AND ((TABLE_NAME IN ('tabKT AutoInc', 'tabKT UUID') AND COLUMN_NAME = 'name')
         OR (TABLE_NAME = 'tabKT Validate' AND COLUMN_NAME IN ('big_count', 'ratio'))))

  -- v3: seed (dokumen bernama tetap; timestamp jam 10-17 pada 1 Des 2026).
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
  UNION ALL SELECT 'v3 KT Validate isi', '174212e1e86b76a50dfba8f2390d02f6',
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
  UNION ALL SELECT 'v3 KT Validate Row creation/docstatus = induk', '0',
    (SELECT COUNT(*) FROM `tabKT Validate Row` c JOIN `tabKT Validate` p ON p.name = c.parent
     WHERE p.name LIKE 'ktv-seed-%' AND (c.creation <> p.creation OR c.docstatus <> p.docstatus))
  UNION ALL SELECT 'v3 KT Validate Tag', 'ktv-seed-1:fixed_tags:kt-simple-seed-1 ktv-seed-1:tags:kt-simple-seed-2',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', parent, parentfield, simple) ORDER BY parent, parentfield SEPARATOR ' ')
     FROM `tabKT Validate Tag` WHERE parenttype = 'KT Validate' AND parent LIKE 'ktv-seed-%')
  UNION ALL SELECT 'v3 KT Types Tag hanya milik KT Types', '0',
    (SELECT COUNT(*) FROM `tabKT Types Tag` WHERE parenttype <> 'KT Types')
  UNION ALL SELECT 'v3 KT AutoInc', '1:AutoInc 1 2:AutoInc 2',
    (SELECT GROUP_CONCAT(CONCAT(name, ':', title) ORDER BY name SEPARATOR ' ') FROM `tabKT AutoInc` WHERE title LIKE 'AutoInc %')
  UNION ALL SELECT 'v3 kt_autoinc_id_seq >= 3 (3 di snapshot)', '1',
    (SELECT CAST(next_not_cached_value >= 3 AS CHAR) FROM kt_autoinc_id_seq)
  UNION ALL SELECT 'v3 KT UUID', '01a231e7-bee8-7000-8000-000000000001:UUID 1 01a231e7-c2d0-7000-8000-000000000002:UUID 2',
    (SELECT GROUP_CONCAT(CONCAT(name, ':', title) ORDER BY name SEPARATOR ' ') FROM `tabKT UUID` WHERE title LIKE 'UUID %')
  UNION ALL SELECT 'v3 tanpa seed KT Format/KT Rule/KT Ref Doc', '0/0/0/0',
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
  UNION ALL SELECT 'v3 creation unik', '0',
    (SELECT (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Validate`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Titled`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Disable`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT AutoInc`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT UUID`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Owned`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Types`))
  UNION ALL SELECT 'v3 KT Types posting_dt unik', '0',
    (SELECT COUNT(*) - COUNT(DISTINCT posting_dt) FROM `tabKT Types` WHERE name LIKE 'ktt-0%' OR name = 'ktt-shared-1')
  UNION ALL SELECT 'v3 Version seed', '0',
    (SELECT COUNT(*) FROM tabVersion WHERE docname LIKE 'ktv-seed-%' OR docname IN ('kto-admin-4', 'ktt-shared-1'))

  -- v4: meta DocType baru (modul `Karat Fixtures V4`, JSON di karat_fixtures_v4, semua controller `pass`).
  UNION ALL SELECT 'v4 DocType Karat Fixtures V4',
    'KT Attach,KT Attach Public,KT Attach Row,KT Json Name,KT Link V4,KT Link V4 Row,KT Owned Export,KT Read Only,KT Restricted,KT Rule Col,KT Rule Comma,KT Rule Err,KT Rule V4,KT Search Parent,KT Search Row,KT Single V4,KT Sub Hash,KT Sub NoSubmit,KT Time Parent,KT Time Row,KT V4 Misc',
    (SELECT GROUP_CONCAT(name ORDER BY name SEPARATOR ',') FROM tabDocType WHERE module = 'Karat Fixtures V4')
  UNION ALL SELECT 'v4 meta (autoname:istable:issingle:submittable:track_changes:show_title:max_att:protect:public:image:read_only)',
    'KT Attach:hash:0:0:1:1:0:3:1:0::0 KT Attach Public:hash:0:0:0:0:0:0:0:1::0 KT Attach Row:hash:1:0:0:0:0:0:0:0::0 KT Json Name:format:KTJ-{payload}:0:0:0:0:0:0:0:0::0 KT Link V4:hash:0:0:0:0:1:0:0:0:image:0 KT Link V4 Row:hash:1:0:0:0:0:0:0:0::0 KT Owned Export:hash:0:0:0:0:0:0:0:0::0 KT Read Only:hash:0:0:0:0:0:0:0:0::1 KT Restricted:hash:0:0:0:0:0:0:0:0::0 KT Rule Col:hash:0:0:0:0:0:0:0:0::0 KT Rule Comma:hash:0:0:0:0:0:0:0:0::0 KT Rule Err:hash:0:0:0:0:0:0:0:0::0 KT Rule V4:hash:0:0:0:0:0:0:0:0::0 KT Search Parent:hash:0:0:0:0:0:0:0:0::0 KT Search Row:hash:1:0:0:0:0:0:0:0::0 KT Single V4::0:1:0:0:0:0:0:0::0 KT Sub Hash:hash:0:0:1:1:0:0:0:0::0 KT Sub NoSubmit:hash:0:0:1:0:0:0:0:0::0 KT Time Parent:hash:0:0:0:0:0:0:0:0::0 KT Time Row:hash:1:0:0:0:0:0:0:0::0 KT V4 Misc:hash:0:0:0:0:0:0:0:0::0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, IFNULL(autoname, ''), istable, issingle, is_submittable, track_changes,
      show_title_field_in_link, max_attachments, protect_attached_files, make_attachments_public, IFNULL(image_field, ''),
      read_only) ORDER BY name SEPARATOR ' ') FROM tabDocType WHERE name IN ('KT Attach', 'KT Attach Public', 'KT Attach Row', 'KT Json Name', 'KT Link V4', 'KT Link V4 Row', 'KT Owned Export', 'KT Read Only', 'KT Restricted', 'KT Rule Col', 'KT Rule Comma', 'KT Rule Err', 'KT Rule V4', 'KT Search Parent', 'KT Search Row', 'KT Single V4', 'KT Sub Hash', 'KT Sub NoSubmit', 'KT Time Parent', 'KT Time Row', 'KT V4 Misc'))
  UNION ALL SELECT 'v4 DocField (sidik)',
    'bbbd4544d506fd6518cc1405f62b2a81',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS(':', parent, idx, fieldname, fieldtype, IFNULL(label, '<NULL>'),
      IFNULL(options, ''), IFNULL(`default`, ''), IFNULL(fetch_from, ''), ignore_user_permissions, IFNULL(link_filters, ''),
      allow_on_submit, mask, in_global_search, non_negative, read_only, hidden, reqd, in_list_view, permlevel)
      ORDER BY parent, idx SEPARATOR '\n')) FROM tabDocField WHERE parent IN ('KT Attach', 'KT Attach Public', 'KT Attach Row', 'KT Json Name', 'KT Link V4', 'KT Link V4 Row', 'KT Owned Export', 'KT Read Only', 'KT Restricted', 'KT Rule Col', 'KT Rule Comma', 'KT Rule Err', 'KT Rule V4', 'KT Search Parent', 'KT Search Row', 'KT Single V4', 'KT Sub Hash', 'KT Sub NoSubmit', 'KT Time Parent', 'KT Time Row', 'KT V4 Misc'))
  UNION ALL SELECT 'v4 DocPerm (sidik)',
    '4b5f8c9fcf75b5c5ccdda1f39c39bd3b',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS(':', parent, role, permlevel, `read`, `write`, `create`, `delete`, submit, cancel,
      amend, report, export, `import`, share, print, email, if_owner, mask) ORDER BY parent, role, permlevel SEPARATOR '\n'))
     FROM tabDocPerm WHERE parent IN ('KT Attach', 'KT Attach Public', 'KT Attach Row', 'KT Json Name', 'KT Link V4', 'KT Link V4 Row', 'KT Owned Export', 'KT Read Only', 'KT Restricted', 'KT Rule Col', 'KT Rule Comma', 'KT Rule Err', 'KT Rule V4', 'KT Search Parent', 'KT Search Row', 'KT Single V4', 'KT Sub Hash', 'KT Sub NoSubmit', 'KT Time Parent', 'KT Time Row', 'KT V4 Misc'))
  UNION ALL SELECT 'v4 DocPerm KT User (DocType:submit:cancel:if_owner:export)',
    'KT Attach:1:1:0:1 KT Attach Public:0:0:0:1 KT Json Name:0:0:0:1 KT Link V4:0:0:0:1 KT Owned Export:0:0:1:1 KT Read Only:0:0:0:0 KT Rule Col:0:0:0:1 KT Rule Comma:0:0:0:1 KT Rule Err:0:0:0:1 KT Rule V4:0:0:0:1 KT Search Parent:0:0:0:1 KT Single V4:0:0:0:0 KT Sub Hash:1:1:0:1 KT Sub NoSubmit:0:0:0:1 KT Time Parent:0:0:0:1 KT V4 Misc:0:0:0:1',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', parent, submit, cancel, if_owner, export) ORDER BY parent SEPARATOR ' ')
     FROM tabDocPerm WHERE role = 'KT User' AND parent IN ('KT Attach', 'KT Attach Public', 'KT Attach Row', 'KT Json Name', 'KT Link V4', 'KT Link V4 Row', 'KT Owned Export', 'KT Read Only', 'KT Restricted', 'KT Rule Col', 'KT Rule Comma', 'KT Rule Err', 'KT Rule V4', 'KT Search Parent', 'KT Search Row', 'KT Single V4', 'KT Sub Hash', 'KT Sub NoSubmit', 'KT Time Parent', 'KT Time Row', 'KT V4 Misc'))
  UNION ALL SELECT 'v4 KT Restricted hanya System Manager',
    'System Manager',
    (SELECT GROUP_CONCAT(role ORDER BY role) FROM tabDocPerm WHERE parent = 'KT Restricted')

  -- v4: user baru (user_perm2: KT User, User Permission, block_modules, time_zone; user_nosettings tanpa Notification Settings).
  UNION ALL SELECT 'v4 User baru (name:enabled:user_type:first_name:time_zone:creation)',
    'user_nosettings@example.com:1:System User:User NoSettings:Asia/Jakarta:2026-12-01 18:00:02.000002 user_perm2@example.com:1:System User:User Perm2:Asia/Makassar:2026-12-01 18:00:01.000001',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, enabled, user_type, first_name, IFNULL(time_zone, ''), creation)
      ORDER BY name SEPARATOR ' ') FROM tabUser WHERE name IN ('user_perm2@example.com', 'user_nosettings@example.com'))
  UNION ALL SELECT 'v4 Has Role/Block Module user baru',
    'user_nosettings@example.com:Has Role:KT User user_perm2@example.com:Block Module:Website user_perm2@example.com:Has Role:KT User',
    (SELECT GROUP_CONCAT(x ORDER BY x SEPARATOR ' ') FROM (
       SELECT CONCAT_WS(':', parent, 'Has Role', role) x FROM `tabHas Role` WHERE parenttype = 'User' AND parent IN ('user_perm2@example.com', 'user_nosettings@example.com')
       UNION ALL SELECT CONCAT_WS(':', parent, 'Block Module', module) FROM `tabBlock Module`
         WHERE parenttype = 'User' AND parent IN ('user_perm2@example.com', 'user_nosettings@example.com')) t)
  UNION ALL SELECT 'v4 User Permission user_perm2',
    'KT Submittable:KTS-00004:1 KT Titled:kt-titled-1:1',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', allow, for_value, apply_to_all_doctypes) ORDER BY allow SEPARATOR ' ')
     FROM `tabUser Permission` WHERE user = 'user_perm2@example.com')
  UNION ALL SELECT 'v4 Notification Settings (user_perm2 ada, user_nosettings tanpa induk dan child)',
    '1:0:0',
    (SELECT CONCAT_WS(':',
      (SELECT COUNT(*) FROM `tabNotification Settings` WHERE name = 'user_perm2@example.com'),
      (SELECT COUNT(*) FROM `tabNotification Settings` WHERE name = 'user_nosettings@example.com'),
      (SELECT COUNT(*) FROM `tabNotification Type Preference` WHERE parent = 'user_nosettings@example.com')
        + (SELECT COUNT(*) FROM `tabNotification Subscribed Document` WHERE parent = 'user_nosettings@example.com')))
  UNION ALL SELECT 'v4 password user baru',
    'user_nosettings@example.com:password:0 user_perm2@example.com:password:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, fieldname, encrypted) ORDER BY name SEPARATOR ' ')
     FROM __Auth WHERE doctype = 'User' AND name IN ('user_perm2@example.com', 'user_nosettings@example.com'))
  UNION ALL SELECT 'v4 Contact user baru (job create_contact selesai sebelum snapshot)',
    'User NoSettings:user_nosettings@example.com User Perm2:user_perm2@example.com',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, user) ORDER BY name SEPARATOR ' ') FROM tabContact WHERE user IN ('user_perm2@example.com', 'user_nosettings@example.com'))
  UNION ALL SELECT 'v4 DefaultValue time_zone user baru',
    'kt4-default-1:user_perm2@example.com:Asia/Makassar kt4-default-2:user_nosettings@example.com:Asia/Jakarta',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, parent, defvalue) ORDER BY name SEPARATOR ' ')
     FROM tabDefaultValue WHERE parent IN ('user_perm2@example.com', 'user_nosettings@example.com'))

  -- v4: dokumen seed (nama `kt4-`, timestamp jam 18-23 pada 1 Des 2026).
  UNION ALL SELECT 'v4 seed dokumen (doctype:name:title:owner:docstatus:creation)',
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
  UNION ALL SELECT 'v4 DocType baru tanpa seed (F5-F12 kecuali Single)',
    '0',
    (SELECT (SELECT COUNT(*) FROM `tabKT Rule V4` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT Rule Err` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT Rule Col` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT Rule Comma` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT Time Parent` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT V4 Misc` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT Json Name` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%')
      + (SELECT COUNT(*) FROM `tabKT Search Parent` WHERE title NOT LIKE 'e2e-%' AND title NOT LIKE 'research-%'))
  UNION ALL SELECT 'v4 KT Single V4 (tabSingles tanpa baris name/modified)',
    'count:7 title:Single V4',
    (SELECT GROUP_CONCAT(CONCAT(field, ':', IFNULL(value, 'NULL')) ORDER BY field SEPARATOR ' ')
     FROM tabSingles WHERE doctype = 'KT Single V4')
  UNION ALL SELECT 'v4 creation unik',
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
  UNION ALL SELECT 'v4 Tag/ToDo (tag:dokumen; ToDo:allocated_to:referensi)',
    'kt4-tag-a:kt4-simple-tag-1 kt4-tag-a:kt4-simple-tag-2 kt4-tag-b:kt4-simple-tag-1 | kt4-todo-1:Administrator:kt4-simple-tag-1 kt4-todo-2:user_website@example.com:kt4-simple-tag-2',
    (SELECT CONCAT(
      (SELECT GROUP_CONCAT(CONCAT(tag, ':', document_name) ORDER BY tag, document_name SEPARATOR ' ') FROM `tabTag Link`
       WHERE document_name LIKE 'kt4-%'), ' | ',
      (SELECT GROUP_CONCAT(CONCAT_WS(':', name, allocated_to, reference_name) ORDER BY name SEPARATOR ' ') FROM tabToDo
       WHERE name LIKE 'kt4-%')))

  -- v4: File seed F4 dan berkas di disk (isi berkas dicek fixtures/files-v4.sha256, scripts/harness.sh:verify_files).
  UNION ALL SELECT 'v4 File (sidik)',
    'd1d5a061b544f3b5f037c4771e88c025',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, IFNULL(file_name, 'NULL'), IFNULL(file_url, 'NULL'), is_private, is_folder,
      IFNULL(attached_to_doctype, 'NULL'), IFNULL(attached_to_name, 'NULL'), IFNULL(attached_to_field, 'NULL'),
      IFNULL(folder, 'NULL'), owner, IFNULL(content_hash, 'NULL'), IFNULL(file_size, 'NULL'), creation)
      ORDER BY name SEPARATOR '\n')) FROM tabFile WHERE name LIKE 'kt4-%' OR name = 'Home/kt4-folder')
  UNION ALL SELECT 'v4 File (name:url:private)',
    'kt4-file-admin-only:/private/files/kt4-admin-only.txt:1 kt4-file-limited:/private/files/kt4-limited.txt:1 kt4-file-pixel:/files/kt4-pixel.png:0 kt4-file-private:/private/files/kt4-private.txt:1 kt4-file-public:/files/kt4-public.txt:0 kt4-file-remote-1:https://example.com/files/kt4-remote-1.pdf:0 kt4-file-remote-2:https://example.com/files/kt4-remote-2.pdf:0 kt4-file-restricted:/private/files/kt4-restricted.txt:1',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, file_url, is_private) ORDER BY name SEPARATOR ' ') FROM tabFile
     WHERE name LIKE 'kt4-%')
  UNION ALL SELECT 'v4 lampiran kt4-attach-1 = max_attachments',
    '3',
    (SELECT COUNT(*) FROM tabFile WHERE attached_to_doctype = 'KT Attach' AND attached_to_name = 'kt4-attach-1')
  UNION ALL SELECT 'v4 Comment efek samping (sidik)',
    '6dcc26220867f4214296a04e408ce984',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', name, comment_type, IFNULL(reference_doctype, 'NULL'),
      IFNULL(reference_name, 'NULL'), IFNULL(content, 'NULL'), owner, creation) ORDER BY name SEPARATOR '\n'))
     FROM tabComment WHERE name LIKE 'kt4-%')

  -- v4: Document Naming Rule baru (hanya DocType baru; counter 0).
  UNION ALL SELECT 'v4 Document Naming Rule (name:doctype:prefix:digits:priority:counter)',
    'kt4-dnr-comma:KT Rule Comma:KT4K-:4:1:0 kt4-dnr-err:KT Rule Err:KT4E-:4:1:0 kt4-dnr-json:KT Rule V4:KT4J-:4:3:0 kt4-dnr-repr:KT Rule V4:KT4R-:4:2:0 kt4-dnr-table:KT Rule V4:KT4T-:4:4:0 kt4-dnr-upper:KT Rule Col:KT4U-:4:1:0 kt4-dnr-when:KT Rule V4:KT4W-:4:1:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, document_type, prefix, prefix_digits, priority, counter)
      ORDER BY name SEPARATOR ' ') FROM `tabDocument Naming Rule` WHERE name LIKE 'kt4-%')
  UNION ALL SELECT 'v4 Document Naming Rule Condition',
    'kt4-dnr-comma a,b = x | kt4-dnr-err docstatus > 0 | kt4-dnr-json category = Json | kt4-dnr-json payload = {"k": 1} | kt4-dnr-repr category = Json | kt4-dnr-repr code = {''k'': 1} | kt4-dnr-table category = Table | kt4-dnr-table rows != kt4-none | kt4-dnr-upper Category = Upper | kt4-dnr-when category = When | kt4-dnr-when when > 2026-01-01 00:00:00',
    (SELECT GROUP_CONCAT(CONCAT_WS(' ', parent, field, `condition`, value) ORDER BY parent, idx SEPARATOR ' | ')
     FROM `tabDocument Naming Rule Condition` WHERE parenttype = 'Document Naming Rule' AND parent LIKE 'kt4-%')
  UNION ALL SELECT 'v4 counter Document Naming Rule semua 0',
    '0',
    (SELECT CAST(IFNULL(SUM(counter), 0) AS CHAR) FROM `tabDocument Naming Rule`)

  -- v4: navigasi Desk (boot B1-B12).
  UNION ALL SELECT 'v4 Workspace KT (name:public:for_user:module:sequence)',
    'KT Private-user_limited@example.com:0:user_limited@example.com:Karat Fixtures:63.000000000:2026-12-01 22:00:04.000004 KT Role Workspace:1::Karat Fixtures:62.000000000:2026-12-01 22:00:03.000003 KT Workspace:1::Karat Fixtures:60.000000000:2026-12-01 22:00:01.000001 KT Workspace Charts:1::Karat Fixtures:61.000000000:2026-12-01 22:00:02.000002',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, public, IFNULL(for_user, ''), module, sequence_id, creation)
      ORDER BY name SEPARATOR ' ') FROM tabWorkspace WHERE name LIKE 'KT %')
  UNION ALL SELECT 'v4 Workspace KT child (sidik)',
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
  UNION ALL SELECT 'v4 Sidebar Item KT Sidebar (sidik)',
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
  UNION ALL SELECT 'v4 Custom Sidebar item (sidik)',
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
  UNION ALL SELECT 'v4 Dock item (sidik)',
    '62881e86a1440c4026b9a3729c259dcc',
    (SELECT MD5(GROUP_CONCAT(CONCAT_WS('|', i.parent, i.idx, IFNULL(i.link_to, ''), IFNULL(i.link_type, ''), i.hidden,
      i.creation) ORDER BY i.parent, i.idx SEPARATOR '\n')) FROM `tabDock Item` i JOIN tabDock d ON d.name = i.parent
     WHERE d.standard = 0)
  UNION ALL SELECT 'v4 Custom Workspace (name:visibility:icon:override_sequence:sequence)',
    'Email:Inherit:mail-open:1:2.000000000 Printing:Hidden::0:0.000000000',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', name, visibility, IFNULL(icon, ''), override_sequence, sequence_id)
      ORDER BY name SEPARATOR ' ') FROM `tabCustom Workspace`)
  UNION ALL SELECT 'v4 Module Def baru',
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
  UNION ALL SELECT 'v4 child creation = induk (User, Notification Settings, Report, Custom Sidebar, Dock)',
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
  UNION ALL SELECT 'v4 timestamp efek samping tetap (DocShare/Comment/Tag Link/Custom Sidebar/Dock/DefaultValue kt4-)',
    '0',
    (SELECT (SELECT COUNT(*) FROM tabDocShare WHERE name LIKE 'kt4-%' AND creation >= '2026-12-02')
      + (SELECT COUNT(*) FROM tabComment WHERE name LIKE 'kt4-%' AND creation >= '2026-12-02')
      + (SELECT COUNT(*) FROM `tabTag Link` WHERE name LIKE 'kt4-%' AND creation >= '2026-12-02')
      + (SELECT COUNT(*) FROM `tabCustom Sidebar` WHERE creation >= '2026-12-02')
      + (SELECT COUNT(*) FROM tabDock WHERE standard = 0 AND creation >= '2026-12-02')
      + (SELECT COUNT(*) FROM tabDefaultValue WHERE name LIKE 'kt4-%' AND creation >= '2026-12-02'))
)
SELECT cek, harapan, hasil, IF(CAST(harapan AS BINARY) <=> CAST(hasil AS BINARY), 'ok', 'BEDA') AS status FROM v
UNION ALL
SELECT 'JUMLAH BEDA', '0', CAST(SUM(NOT (CAST(harapan AS BINARY) <=> CAST(hasil AS BINARY))) AS CHAR),
  IF(SUM(NOT (CAST(harapan AS BINARY) <=> CAST(hasil AS BINARY))) = 0, 'ok', 'BEDA') FROM v;
