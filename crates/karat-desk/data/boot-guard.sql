-- Guard rekaman boot (crates/karat-desk/src/boot/snapshot.rs, scripts/record-boot.sh). Satu bagian per key rekaman,
-- diawali `-- key: <key>`; satu statement per baris. sha256 keluaran `mariadb -N -B -r` setiap bagian disimpan di
-- data/boot-administrator.json (`guards`) dan dihitung ulang Karat setiap boot segar.
-- key: __messages
SELECT COUNT(*) FROM `tabTranslation` WHERE `language` = 'en';
-- key: print_css
SELECT `field`, COALESCE(`value`, '') FROM `tabSingles` WHERE `doctype` = 'Print Settings' AND `field` NOT IN ('modified', 'modified_by') ORDER BY `field`;
SELECT `name`, `disabled`, CAST(`modified` AS CHAR), MD5(COALESCE(`css`, '')) FROM `tabPrint Style` ORDER BY `name`;
-- key: custom_icons
SELECT `name`, COALESCE(`icon_name`, ''), MD5(COALESCE(`svg`, '')), CAST(`modified` AS CHAR) FROM `tabCustom Icon` ORDER BY `name`;
