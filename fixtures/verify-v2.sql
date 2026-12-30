-- Checks the content of fixture v2 (docs/m2/plan.md M2-D13, docs/m2/infra.md 5.3 step 5).
--
--   docker compose -p karat-oracle exec -T db mariadb -uroot -pkarat-oracle -N -B <site db> < fixtures/verify-v2.sql
--
-- Each row: check, expected, actual, ok|DIFF (compared as binary); 53 checks, the last row counts DIFF (must be 0).
-- The "v1" checks prove that the data of snapshot v1 did not change (MD5 fingerprints computed from snapshot v1); the
-- other checks look at the content of the seed oracle/apps/karat_fixtures/karat_fixtures/seed.py. Not affected by
-- logins and research/e2e data in the live oracle (KT Simple with titles `research-`/`e2e-`), so it also holds for a
-- DB restored from snapshot v2.
WITH v AS (
  -- v1 data that must not be touched.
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

  -- Row counts per test DocType.
  UNION ALL SELECT 'KT Simple seed v1 + v2', '43',
    (SELECT COUNT(*) FROM `tabKT Simple` WHERE name LIKE 'kt-simple-seed-%' OR name LIKE 'kt-m2-%')
  UNION ALL SELECT 'KT Simple kt-m2-%', '40', (SELECT COUNT(*) FROM `tabKT Simple` WHERE name LIKE 'kt-m2-%')
  UNION ALL SELECT 'KT Types', '60', (SELECT COUNT(*) FROM `tabKT Types`)
  UNION ALL SELECT 'KT Types Tag', '90', (SELECT COUNT(*) FROM `tabKT Types Tag`)
  UNION ALL SELECT 'KT Tree', '12', (SELECT COUNT(*) FROM `tabKT Tree`)
  UNION ALL SELECT 'KT Parent', '12', (SELECT COUNT(*) FROM `tabKT Parent`)
  UNION ALL SELECT 'KT Child', '25', (SELECT COUNT(*) FROM `tabKT Child`)
  UNION ALL SELECT 'KT Submittable docstatus', '0:4 1:3 2:1',
    (SELECT GROUP_CONCAT(CONCAT(docstatus, ':', n) ORDER BY docstatus SEPARATOR ' ')
     FROM (SELECT docstatus, COUNT(*) n FROM `tabKT Submittable` GROUP BY docstatus) s)
  UNION ALL SELECT 'KT Submittable amended', 'KTS-00007-1<KTS-00007',
    (SELECT GROUP_CONCAT(CONCAT(name, '<', amended_from)) FROM `tabKT Submittable` WHERE amended_from IS NOT NULL)
  UNION ALL SELECT 'KT Series', 'KT-0001 KT-0002 KT-SER-2026-00001 KT-SER-2026-00002 KT-SER-2026-00003',
    (SELECT GROUP_CONCAT(name ORDER BY name SEPARATOR ' ') FROM `tabKT Series`)
  UNION ALL SELECT 'KT Owned per owner', 'Administrator:3 user_limited@example.com:3 user_perm@example.com:3',
    (SELECT GROUP_CONCAT(CONCAT(owner, ':', n) ORDER BY owner SEPARATOR ' ')
     FROM (SELECT owner, COUNT(*) n FROM `tabKT Owned` GROUP BY owner) s)
  UNION ALL SELECT 'KT Public', 'ktpub-1 ktpub-2 ktpub-3',
    (SELECT GROUP_CONCAT(name ORDER BY name SEPARATOR ' ') FROM `tabKT Public`)

  -- Deterministic default order: creation is unique per document, posting_dt (sort_field of KT Types) is unique.
  UNION ALL SELECT 'creation unique', '0',
    (SELECT (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Simple`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Types`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Tree`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Parent`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Submittable`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Series`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Owned`)
      + (SELECT COUNT(*) - COUNT(DISTINCT creation) FROM `tabKT Public`))
  UNION ALL SELECT 'KT Types posting_dt unique', '60', (SELECT COUNT(DISTINCT posting_dt) FROM `tabKT Types`)

  -- Value variants of KT Simple kt-m2-% (NULL through db_set, "" and NULL kept apart).
  UNION ALL SELECT 'KT Simple status', 'NULL:10 :10 Closed:10 Open:10',
    (SELECT GROUP_CONCAT(CONCAT(IFNULL(status, 'NULL'), ':', n) ORDER BY status IS NOT NULL, status SEPARATOR ' ')
     FROM (SELECT status, COUNT(*) n FROM `tabKT Simple` WHERE name LIKE 'kt-m2-%' GROUP BY status) s)
  UNION ALL SELECT 'KT Simple notes NULL/""/html', '13/14/13',
    (SELECT CONCAT(SUM(notes IS NULL), '/', SUM(notes = ''), '/', SUM(notes LIKE '<p>%'))
     FROM `tabKT Simple` WHERE name LIKE 'kt-m2-%')
  UNION ALL SELECT 'KT Simple qty min/max', '-5/2147483647',
    (SELECT CONCAT(MIN(qty), '/', MAX(qty)) FROM `tabKT Simple` WHERE name LIKE 'kt-m2-%')
  UNION ALL SELECT 'KT Simple rate set', '-1.000000000 0.000000000 0.000000001 1.500000000 99.990000000 1000.500000000 1234567.123456789',
    (SELECT GROUP_CONCAT(DISTINCT rate ORDER BY rate SEPARATOR ' ') FROM `tabKT Simple` WHERE name LIKE 'kt-m2-%')
  UNION ALL SELECT 'KT Simple user', 'NULL:8 Administrator:8 Guest:8 user_limited@example.com:8 user_perm@example.com:8',
    (SELECT GROUP_CONCAT(CONCAT(IFNULL(user, 'NULL'), ':', n) ORDER BY user IS NOT NULL, user SEPARATOR ' ')
     FROM (SELECT user, COUNT(*) n FROM `tabKT Simple` WHERE name LIKE 'kt-m2-%' GROUP BY user) s)
  UNION ALL SELECT 'KT Simple secret_note filled in', '22', (SELECT COUNT(secret_note) FROM `tabKT Simple` WHERE name LIKE 'kt-m2-%')
  UNION ALL SELECT 'KT Simple special titles', '140|1|1|1|1',
    (SELECT CONCAT((SELECT CHAR_LENGTH(title) FROM `tabKT Simple` WHERE name = 'kt-m2-025'), '|',
      (SELECT COUNT(*) FROM `tabKT Simple` WHERE name = 'kt-m2-013' AND BINARY title = 'back\\slash'), '|',
      (SELECT COUNT(*) FROM `tabKT Simple` WHERE name = 'kt-m2-022' AND BINARY title = 'emoji 😀 roket 🚀'), '|',
      (SELECT COUNT(*) FROM `tabKT Simple` WHERE name = 'kt-m2-023' AND BINARY title = '<b>tebal</b> judul'), '|',
      (SELECT COUNT(*) FROM `tabKT Simple` WHERE name = 'kt-m2-024' AND BINARY title = '  spasi di tepi  ')))

  -- KT Types: NULL vs "" vs 0 per fieldtype, permlevel 2, mask, password, Table MultiSelect.
  UNION ALL SELECT 'KT Types kind', 'NULL:12 :12 Alpha:12 Beta:12 Gamma:12',
    (SELECT GROUP_CONCAT(CONCAT(IFNULL(kind, 'NULL'), ':', n) ORDER BY kind IS NOT NULL, kind SEPARATOR ' ')
     FROM (SELECT kind, COUNT(*) n FROM `tabKT Types` GROUP BY kind) s)
  UNION ALL SELECT 'KT Types NULL duration/rating/date/time/end_dt', '10/15/8/10/15',
    (SELECT CONCAT(SUM(duration IS NULL), '/', SUM(rating IS NULL), '/', SUM(posting_date IS NULL), '/',
      SUM(start_time IS NULL), '/', SUM(end_dt IS NULL)) FROM `tabKT Types`)
  UNION ALL SELECT 'KT Types duration 0/rating 0', '10/15',
    (SELECT CONCAT(SUM(duration = 0), '/', SUM(rating = 0)) FROM `tabKT Types`)
  UNION ALL SELECT 'KT Types email NULL/""', '12/12',
    (SELECT CONCAT(SUM(email IS NULL), '/', SUM(email = '')) FROM `tabKT Types`)
  UNION ALL SELECT 'KT Types flag 0/1', '30/30', (SELECT CONCAT(SUM(flag = 0), '/', SUM(flag = 1)) FROM `tabKT Types`)
  UNION ALL SELECT 'KT Types count min/max', '-2147483647/2147483647',
    (SELECT CONCAT(MIN(count), '/', MAX(count)) FROM `tabKT Types`)
  UNION ALL SELECT 'KT Types posting_dt min/max', '1900-01-01 00:00:00.000000/2099-12-31 23:59:59.000000',
    (SELECT CONCAT(MIN(posting_dt), '/', MAX(posting_dt)) FROM `tabKT Types`)
  UNION ALL SELECT 'KT Types start_time', '00:00:00.000000 00:00:01.000000 08:00:00.500000 12:30:00.000000 23:59:59.999999',
    (SELECT GROUP_CONCAT(DISTINCT start_time ORDER BY start_time SEPARATOR ' ') FROM `tabKT Types`)
  UNION ALL SELECT 'KT Types dynamic link', 'NULL:10 DocType:10 KT Simple:20 KT Tree:10 User:10',
    (SELECT GROUP_CONCAT(CONCAT(IFNULL(ref_doctype, 'NULL'), ':', n) ORDER BY ref_doctype IS NOT NULL, ref_doctype SEPARATOR ' ')
     FROM (SELECT ref_doctype, COUNT(*) n FROM `tabKT Types` GROUP BY ref_doctype) s)
  UNION ALL SELECT 'KT Types hidden_amount/masked_note filled in', '45/30',
    (SELECT CONCAT(SUM(hidden_amount <> 0), '/', SUM(masked_note <> '')) FROM `tabKT Types`)
  UNION ALL SELECT 'KT Types password', '6/6',
    (SELECT CONCAT((SELECT COUNT(*) FROM `tabKT Types` WHERE password = '*********'), '/',
      (SELECT COUNT(*) FROM __Auth WHERE doctype = 'KT Types' AND fieldname = 'password' AND encrypted = 1)))
  UNION ALL SELECT 'KT Types tags per document', '0:15 1:15 2:15 3:15',
    (SELECT GROUP_CONCAT(CONCAT(n, ':', c) ORDER BY n SEPARATOR ' ')
     FROM (SELECT n, COUNT(*) c FROM (SELECT t.name, COUNT(g.name) n FROM `tabKT Types` t
       LEFT JOIN `tabKT Types Tag` g ON g.parent = t.name AND g.parenttype = 'KT Types' GROUP BY t.name) x GROUP BY n) s)
  UNION ALL SELECT 'KT Types File/Comment Attachment', '12/12',
    (SELECT CONCAT((SELECT COUNT(*) FROM tabFile WHERE attached_to_doctype = 'KT Types'), '/',
      (SELECT COUNT(*) FROM tabComment WHERE reference_doctype = 'KT Types' AND comment_type = 'Attachment')))

  -- KT Parent/KT Child, KT Tree, KT Single, tabSeries.
  UNION ALL SELECT 'KT Parent simple', 'NULL:2 kt-m2-001:1 kt-m2-002:2 kt-m2-003:1 kt-simple-seed-1:2 kt-simple-seed-2:2 kt-simple-seed-3:2',
    (SELECT GROUP_CONCAT(CONCAT(IFNULL(simple, 'NULL'), ':', n) ORDER BY simple IS NOT NULL, simple SEPARATOR ' ')
     FROM (SELECT simple, COUNT(*) n FROM `tabKT Parent` GROUP BY simple) s)
  UNION ALL SELECT 'KT Child creation = parent', '0',
    (SELECT COUNT(*) FROM `tabKT Child` c JOIN `tabKT Parent` p ON p.name = c.parent WHERE c.creation <> p.creation)
  UNION ALL SELECT 'KT Tree root/groups/leaves', '1:24/4/8',
    (SELECT CONCAT((SELECT CONCAT(lft, ':', rgt) FROM `tabKT Tree` WHERE parent_kt_tree IS NULL), '/',
      SUM(is_group), '/', SUM(rgt - lft = 1)) FROM `tabKT Tree`)
  UNION ALL SELECT 'KT Tree children inside the parent', '0',
    (SELECT COUNT(*) FROM `tabKT Tree` c JOIN `tabKT Tree` p ON p.name = c.parent_kt_tree
     WHERE NOT (c.lft > p.lft AND c.rgt < p.rgt) OR c.old_parent <> p.name)
  UNION ALL SELECT 'KT Single', 'company_name=PT Karat Fixture enabled=1 max_items=25 rate=1234.5 start_date=2026-01-01',
    (SELECT GROUP_CONCAT(CONCAT(field, '=', value) ORDER BY field SEPARATOR ' ') FROM tabSingles
     WHERE doctype = 'KT Single' AND field IN ('company_name', 'enabled', 'max_items', 'rate', 'start_date'))
  UNION ALL SELECT 'tabSeries', ':12 KT-:2 KT-SER-2026-:3 KTS-:7',
    (SELECT GROUP_CONCAT(CONCAT(name, ':', current) ORDER BY name SEPARATOR ' ') FROM tabSeries)

  -- User, API key, permission.
  UNION ALL SELECT 'new Users', 'user_disabled@example.com:0:System User:KT User user_website@example.com:1:Website User:',
    (SELECT GROUP_CONCAT(CONCAT(u.name, ':', u.enabled, ':', u.user_type, ':',
      IFNULL((SELECT GROUP_CONCAT(role) FROM `tabHas Role` r WHERE r.parent = u.name AND r.parenttype = 'User'), ''))
      ORDER BY u.name SEPARATOR ' ')
     FROM tabUser u WHERE u.name IN ('user_website@example.com', 'user_disabled@example.com'))
  UNION ALL SELECT 'api_key', 'user_disabled@example.com:ktdisabledkey01 user_limited@example.com:ktlimitedkey001 user_perm@example.com:ktpermkey000001',
    (SELECT GROUP_CONCAT(CONCAT(name, ':', api_key) ORDER BY name SEPARATOR ' ') FROM tabUser WHERE api_key IS NOT NULL)
  UNION ALL SELECT 'api_secret encrypted', '3',
    (SELECT COUNT(*) FROM __Auth WHERE doctype = 'User' AND fieldname = 'api_secret' AND encrypted = 1)
  UNION ALL SELECT 'UP user_perm', 'KT Simple:kt-m2-002:NULL:1:1:0 KT Simple:kt-simple-seed-1:NULL:1:0:0 KT Simple:kt-simple-seed-3:KT Parent:0:0:0 KT Tree:tree-a:NULL:1:0:0 KT Tree:tree-c:NULL:1:0:1',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', allow, for_value, IFNULL(applicable_for, 'NULL'), apply_to_all_doctypes,
      is_default, hide_descendants) ORDER BY allow, for_value SEPARATOR ' ')
     FROM `tabUser Permission` WHERE user = 'user_perm@example.com')
  UNION ALL SELECT 'DocShare KT Owned', 'kto-admin-1:user_limited@example.com:0:1:0 kto-admin-2:NULL:1:1:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', share_name, IFNULL(user, 'NULL'), everyone, `read`, `write`)
      ORDER BY share_name SEPARATOR ' ') FROM tabDocShare WHERE share_doctype = 'KT Owned')
  UNION ALL SELECT 'Custom DocPerm KT Series', 'KT User:1:0:0:0 System Manager:1:1:1:1',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', role, `read`, `write`, `create`, `delete`) ORDER BY role SEPARATOR ' ')
     FROM `tabCustom DocPerm` WHERE parent = 'KT Series')
  UNION ALL SELECT 'DocPerm KT Owned/KT Public/KT Types',
    'KT Owned:KT User:0:1:1:1:0 KT Owned:System Manager:0:0:1:1:0 KT Public:Guest:0:0:1:0:0 KT Public:System Manager:0:0:1:1:0 KT Types:KT User:0:0:1:0:0 KT Types:System Manager:0:0:1:1:1 KT Types:System Manager:2:0:1:1:0',
    (SELECT GROUP_CONCAT(CONCAT_WS(':', parent, role, permlevel, if_owner, `read`, `write`, mask)
      ORDER BY parent, role, permlevel SEPARATOR ' ')
     FROM tabDocPerm WHERE parent IN ('KT Owned', 'KT Public', 'KT Types'))
  UNION ALL SELECT 'Version KT Submittable', '0', (SELECT COUNT(*) FROM tabVersion WHERE ref_doctype = 'KT Submittable')
)
SELECT label, expected, actual, IF(CAST(expected AS BINARY) <=> CAST(actual AS BINARY), 'ok', 'DIFF') AS status FROM v
UNION ALL
SELECT 'TOTAL DIFF', '0', CAST(SUM(NOT (CAST(expected AS BINARY) <=> CAST(actual AS BINARY))) AS CHAR),
  IF(SUM(NOT (CAST(expected AS BINARY) <=> CAST(actual AS BINARY))) = 0, 'ok', 'DIFF') FROM v;
