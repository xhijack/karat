-- Variants of the navigation state on top of fixture v3 that are not in the corpus boot-nav_<user>.json (FR-DESK-6, M4
-- S6a N3). Run INSIDE a transaction that is always rolled back, on the oracle (boot-nav-variants-record.sh, raw SQL
-- without controllers) and on Karat (tests/sidebar_db.rs); then `module_sidebars`, `entity_module`, `canonical_shell`,
-- and `home_shell` of the three users are compared with the recording boot-nav-variants.json. One statement per line
-- that ends with `;`; lines that start with `--` are ignored. Names of new rows start with research-m4-s6a-.
--
-- 0. Without the Custom Sidebar layer (the layer path belongs to S6b N4), so that the variants can still be compared on
--    fixture v4, which has a site layer and a user layer.
DELETE FROM `tabSidebar Item` WHERE `parenttype` = 'Custom Sidebar';
DELETE FROM `tabCustom Sidebar`;
-- 1. Private workspaces (`get_private_workspaces`, `append_derived_items` derived: 1, `get_module_workspaces`):
--    user_limited in the modules Build (document shell), Karat Fixtures (computed shell), and Private; user_perm in
--    Geo.
INSERT INTO `tabWorkspace` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `label`, `title`, `icon`, `sequence_id`, `for_user`, `module`, `type`, `public`, `is_hidden`, `content`) VALUES ('research-m4-s6a-ws-build', '2026-12-11 10:00:00.000001', '2026-12-11 10:00:00.000001', 'user_limited@example.com', 'user_limited@example.com', 0, 0, 'research-m4-s6a-ws-build', 'Ruang Build Saya', 'folder-normal', 90, 'user_limited@example.com', 'Build', 'Workspace', 0, 0, '[]');
INSERT INTO `tabWorkspace` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `label`, `title`, `icon`, `sequence_id`, `for_user`, `module`, `type`, `public`, `is_hidden`, `content`) VALUES ('research-m4-s6a-ws-kt', '2026-12-11 10:00:00.000002', '2026-12-11 10:00:00.000002', 'user_limited@example.com', 'user_limited@example.com', 0, 0, 'research-m4-s6a-ws-kt', 'Ruang KT Saya', NULL, 91, 'user_limited@example.com', 'Karat Fixtures', 'Workspace', 0, 0, '[]');
INSERT INTO `tabWorkspace` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `label`, `title`, `icon`, `sequence_id`, `for_user`, `module`, `type`, `public`, `is_hidden`, `content`) VALUES ('research-m4-s6a-ws-priv', '2026-12-11 10:00:00.000003', '2026-12-11 10:00:00.000003', 'user_limited@example.com', 'user_limited@example.com', 0, 0, 'research-m4-s6a-ws-priv', 'Catatan Pribadi', 'lock', 92, 'user_limited@example.com', 'Private', 'Workspace', 0, 0, '[]');
INSERT INTO `tabWorkspace` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `label`, `title`, `icon`, `sequence_id`, `for_user`, `module`, `type`, `public`, `is_hidden`, `content`) VALUES ('research-m4-s6a-ws-perm', '2026-12-11 10:00:00.000004', '2026-12-11 10:00:00.000004', 'user_perm@example.com', 'user_perm@example.com', 0, 0, 'research-m4-s6a-ws-perm', 'Ruang Geo Perm', 'map', 93, 'user_perm@example.com', 'Geo', 'Workspace', 0, 0, '[]');
-- 2. Module `Private` (`get_navigable_modules` keeps it; `resolve_private_sidebar`: never dropped, icon `user`, an
--    empty computed base becomes computed: 1). Fixture v4 already has a row `Private` (`app_name` NULL, made by the
--    private workspace of user_limited, seed.py:seed_v4_navigation); that row is replaced so that the variant is the
--    same as the v3 recording (G1).
DELETE FROM `tabModule Def` WHERE `name` = 'Private';
INSERT INTO `tabModule Def` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `module_name`, `app_name`, `custom`) VALUES ('Private', '2026-12-11 10:00:00.000005', '2026-12-11 10:00:00.000005', 'Administrator', 'Administrator', 0, 0, 'Private', 'frappe', 1);
-- 3. A `hidden` item (`filter_sidebar_items`, then dropped by `resolve_sidebar`): User Group in the shell Users.
UPDATE `tabSidebar Item` SET `hidden` = 1 WHERE `parenttype` = 'Sidebar' AND `parent` = 'Users' AND `idx` = 4;
-- 4. A Sidebar document without rows (`get_sidebar_bases`: computed base rows, computed: 1): shell Workflow.
DELETE FROM `tabSidebar Item` WHERE `parenttype` = 'Sidebar' AND `parent` = 'Workflow';
-- 5. Onboarding (`get_permitted_onboardings`): Geo has two, the earlier one only for a role that nobody has
--    (Administrator still passes through the implicit System Manager); Email only System Manager.
INSERT INTO `tabModule Onboarding` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `title`, `module`, `is_complete`) VALUES ('research-m4-s6a-ob-geo-1', '2026-12-11 10:00:00.000006', '2026-12-11 10:00:00.000006', 'Administrator', 'Administrator', 0, 0, 'Geo Pertama', 'Geo', 0);
INSERT INTO `tabModule Onboarding` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `title`, `module`, `is_complete`) VALUES ('research-m4-s6a-ob-geo-2', '2026-12-11 10:00:00.000007', '2026-12-11 10:00:00.000007', 'Administrator', 'Administrator', 0, 0, 'Geo Kedua', 'Geo', 0);
INSERT INTO `tabModule Onboarding` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `title`, `module`, `is_complete`) VALUES ('research-m4-s6a-ob-email', '2026-12-11 10:00:00.000008', '2026-12-11 10:00:00.000008', 'Administrator', 'Administrator', 0, 0, 'Email', 'Email', 0);
INSERT INTO `tabOnboarding Permission` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `role`, `parent`, `parentfield`, `parenttype`) VALUES ('research-m4-s6a-op-1', '2026-12-11 10:00:00.000009', '2026-12-11 10:00:00.000009', 'Administrator', 'Administrator', 0, 1, 'Peran Tidak Ada', 'research-m4-s6a-ob-geo-1', 'allow_roles', 'Module Onboarding');
INSERT INTO `tabOnboarding Permission` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `role`, `parent`, `parentfield`, `parenttype`) VALUES ('research-m4-s6a-op-2', '2026-12-11 10:00:00.000010', '2026-12-11 10:00:00.000010', 'Administrator', 'Administrator', 0, 1, 'KT User', 'research-m4-s6a-ob-geo-2', 'allow_roles', 'Module Onboarding');
INSERT INTO `tabOnboarding Permission` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `role`, `parent`, `parentfield`, `parenttype`) VALUES ('research-m4-s6a-op-3', '2026-12-11 10:00:00.000011', '2026-12-11 10:00:00.000011', 'Administrator', 'Administrator', 0, 1, 'System Manager', 'research-m4-s6a-ob-email', 'allow_roles', 'Module Onboarding');
-- 6. `is_default_module` items (`build_entity_module_map`): Country is claimed by Geo and Data (both frappe, the
--    smallest shell name wins).
UPDATE `tabSidebar Item` SET `is_default_module` = 1 WHERE `parenttype` = 'Sidebar' AND `parent` = 'Geo' AND `idx` = 1;
INSERT INTO `tabSidebar Item` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, `item_type`, `type`, `label`, `link_type`, `link_doctype`, `link_to`, `is_default_module`, `parent`, `parentfield`, `parenttype`) VALUES ('research-m4-s6a-si-1', '2026-12-11 10:00:00.000012', '2026-12-11 10:00:00.000012', 'Administrator', 'Administrator', 0, 99, 'DocType', 'Link', 'Country', 'DocType', 'DocType', 'Country', 1, 'Data', 'items', 'Sidebar');
