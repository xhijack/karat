-- Varian keadaan navigasi di atas fixture v3 yang tidak ada di korpus boot-nav_<user>.json (FR-DESK-6, M4 S6a N3).
-- Dijalankan di DALAM transaksi yang selalu di-rollback, di oracle (boot-nav-variants-record.sh, SQL mentah tanpa
-- controller) dan di Karat (tests/sidebar_db.rs), lalu `module_sidebars`, `entity_module`, `canonical_shell`, dan
-- `home_shell` ketiga user dibandingkan dengan rekaman boot-nav-variants.json. Satu pernyataan per baris berakhiran
-- `;`; baris berawalan `--` diabaikan. Nama baris baru berawalan research-m4-s6a-.
--
-- 0. Tanpa lapisan Custom Sidebar (jalur lapisan milik S6b N4), supaya varian tetap bisa dibandingkan di fixture v4
--    yang punya lapisan situs dan user.
DELETE FROM `tabSidebar Item` WHERE `parenttype` = 'Custom Sidebar';
DELETE FROM `tabCustom Sidebar`;
-- 1. Workspace pribadi (`get_private_workspaces`, `append_derived_items` derived: 1, `get_module_workspaces`):
--    user_limited di modul Build (shell dokumen), Karat Fixtures (shell terhitung), dan Private; user_perm di Geo.
INSERT INTO `tabWorkspace` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `label`, `title`, `icon`, `sequence_id`, `for_user`, `module`, `type`, `public`, `is_hidden`, `content`) VALUES ('research-m4-s6a-ws-build', '2026-12-11 10:00:00.000001', '2026-12-11 10:00:00.000001', 'user_limited@example.com', 'user_limited@example.com', 0, 0, 'research-m4-s6a-ws-build', 'Ruang Build Saya', 'folder-normal', 90, 'user_limited@example.com', 'Build', 'Workspace', 0, 0, '[]');
INSERT INTO `tabWorkspace` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `label`, `title`, `icon`, `sequence_id`, `for_user`, `module`, `type`, `public`, `is_hidden`, `content`) VALUES ('research-m4-s6a-ws-kt', '2026-12-11 10:00:00.000002', '2026-12-11 10:00:00.000002', 'user_limited@example.com', 'user_limited@example.com', 0, 0, 'research-m4-s6a-ws-kt', 'Ruang KT Saya', NULL, 91, 'user_limited@example.com', 'Karat Fixtures', 'Workspace', 0, 0, '[]');
INSERT INTO `tabWorkspace` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `label`, `title`, `icon`, `sequence_id`, `for_user`, `module`, `type`, `public`, `is_hidden`, `content`) VALUES ('research-m4-s6a-ws-priv', '2026-12-11 10:00:00.000003', '2026-12-11 10:00:00.000003', 'user_limited@example.com', 'user_limited@example.com', 0, 0, 'research-m4-s6a-ws-priv', 'Catatan Pribadi', 'lock', 92, 'user_limited@example.com', 'Private', 'Workspace', 0, 0, '[]');
INSERT INTO `tabWorkspace` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `label`, `title`, `icon`, `sequence_id`, `for_user`, `module`, `type`, `public`, `is_hidden`, `content`) VALUES ('research-m4-s6a-ws-perm', '2026-12-11 10:00:00.000004', '2026-12-11 10:00:00.000004', 'user_perm@example.com', 'user_perm@example.com', 0, 0, 'research-m4-s6a-ws-perm', 'Ruang Geo Perm', 'map', 93, 'user_perm@example.com', 'Geo', 'Workspace', 0, 0, '[]');
-- 2. Modul `Private` (`get_navigable_modules` mempertahankannya; `resolve_private_sidebar`: tidak pernah dibuang, ikon
--    `user`, basis terhitung kosong menjadi computed: 1). Fixture v4 sudah punya baris `Private` (`app_name` NULL,
--    dibuat workspace privat user_limited, seed.py:seed_v4_navigation); baris itu diganti supaya varian sama dengan
--    rekaman v3 (G1).
DELETE FROM `tabModule Def` WHERE `name` = 'Private';
INSERT INTO `tabModule Def` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `module_name`, `app_name`, `custom`) VALUES ('Private', '2026-12-11 10:00:00.000005', '2026-12-11 10:00:00.000005', 'Administrator', 'Administrator', 0, 0, 'Private', 'frappe', 1);
-- 3. Item `hidden` (`filter_sidebar_items` lalu dibuang `resolve_sidebar`): User Group di shell Users.
UPDATE `tabSidebar Item` SET `hidden` = 1 WHERE `parenttype` = 'Sidebar' AND `parent` = 'Users' AND `idx` = 4;
-- 4. Dokumen Sidebar tanpa baris (`get_sidebar_bases`: baris basis terhitung, computed: 1): shell Workflow.
DELETE FROM `tabSidebar Item` WHERE `parenttype` = 'Sidebar' AND `parent` = 'Workflow';
-- 5. Onboarding (`get_permitted_onboardings`): Geo punya dua, yang lebih awal hanya untuk role yang tidak dimiliki
--    siapa pun (Administrator tetap lolos lewat System Manager implisit); Email hanya System Manager.
INSERT INTO `tabModule Onboarding` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `title`, `module`, `is_complete`) VALUES ('research-m4-s6a-ob-geo-1', '2026-12-11 10:00:00.000006', '2026-12-11 10:00:00.000006', 'Administrator', 'Administrator', 0, 0, 'Geo Pertama', 'Geo', 0);
INSERT INTO `tabModule Onboarding` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `title`, `module`, `is_complete`) VALUES ('research-m4-s6a-ob-geo-2', '2026-12-11 10:00:00.000007', '2026-12-11 10:00:00.000007', 'Administrator', 'Administrator', 0, 0, 'Geo Kedua', 'Geo', 0);
INSERT INTO `tabModule Onboarding` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `title`, `module`, `is_complete`) VALUES ('research-m4-s6a-ob-email', '2026-12-11 10:00:00.000008', '2026-12-11 10:00:00.000008', 'Administrator', 'Administrator', 0, 0, 'Email', 'Email', 0);
INSERT INTO `tabOnboarding Permission` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `role`, `parent`, `parentfield`, `parenttype`) VALUES ('research-m4-s6a-op-1', '2026-12-11 10:00:00.000009', '2026-12-11 10:00:00.000009', 'Administrator', 'Administrator', 0, 1, 'Peran Tidak Ada', 'research-m4-s6a-ob-geo-1', 'allow_roles', 'Module Onboarding');
INSERT INTO `tabOnboarding Permission` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `role`, `parent`, `parentfield`, `parenttype`) VALUES ('research-m4-s6a-op-2', '2026-12-11 10:00:00.000010', '2026-12-11 10:00:00.000010', 'Administrator', 'Administrator', 0, 1, 'KT User', 'research-m4-s6a-ob-geo-2', 'allow_roles', 'Module Onboarding');
INSERT INTO `tabOnboarding Permission` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `role`, `parent`, `parentfield`, `parenttype`) VALUES ('research-m4-s6a-op-3', '2026-12-11 10:00:00.000011', '2026-12-11 10:00:00.000011', 'Administrator', 'Administrator', 0, 1, 'System Manager', 'research-m4-s6a-ob-email', 'allow_roles', 'Module Onboarding');
-- 6. Item `is_default_module` (`build_entity_module_map`): Country diklaim Geo dan Data (keduanya frappe, nama shell
--    terkecil menang).
UPDATE `tabSidebar Item` SET `is_default_module` = 1 WHERE `parenttype` = 'Sidebar' AND `parent` = 'Geo' AND `idx` = 1;
INSERT INTO `tabSidebar Item` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `item_type`, `type`, `label`, `link_type`, `link_doctype`, `link_to`, `is_default_module`, `parent`, `parentfield`, `parenttype`) VALUES ('research-m4-s6a-si-1', '2026-12-11 10:00:00.000012', '2026-12-11 10:00:00.000012', 'Administrator', 'Administrator', 0, 99, 'DocType', 'Link', 'Country', 'DocType', 'DocType', 'Country', 1, 'Data', 'items', 'Sidebar');
