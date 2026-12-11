# Serah terima S6a: Boot II-a (fungsi murni dan sidebar)

Tahap S6a gelombang 1 rencana M4 ([plan.md](plan.md) bagian 3.2). FR-DESK-6 (bagian). Port 18306, DB `karat_m4s06`
(dibersihkan di akhir tahap). Dasar: N1 S5a (`5308f63`, `NavCtx`).

## 1. Status

| Butir | Status | Commit |
| --- | --- | --- |
| Fungsi murni `keys.rs`: `item_key`/`unlinked_key` (`sha1`), kolom payload, `shell_slug`, `resolve_layers` tanpa anchor; korpus boot oracle v3 tiga user dan perekamnya | selesai | `7f223f7` |
| `shells.rs` (`ShellIndex::resolve`, `home_shell`, `build_canonical_shells`, `routable_entities`) dan N3 `sidebar.rs` (basis, terhitung, visibilitas, filter, resolve, privat, onboarding, `module_sidebars`, `entity_module`) | selesai | `da2752b` |
| Uji DB `tests/sidebar_db.rs` terhadap korpus v3 dan varian oracle ber-rollback | selesai | `b74f26f`, `753e2cb` |
| Pemasangan ke boot (`canonical_shell`/`home_shell`, S-BOOT-07..10 dihapus) | bukan bagian S6a: S6b N5 | — |
| Registri dua cabang D-4 sidebar ke baris S-BOOT-07 | lewat bagian "Registri" di bawah (baris milik S6b) | — |

Belum ada route yang memanggil modul ini. Boot masih menyajikan `module_sidebars`, `entity_module`, `canonical_shell`,
dan `home_shell` rekaman (S-BOOT-07..10, guard S-BOOT-01), jadi tidak ada perilaku HTTP yang berubah. Skenario
`desk/*` dan `www/desk_*` baca-saja tetap lulus terhadap Karat pribadi (8 skenario, 51 PASS, 1 DEV-9).

## 2. Antarmuka nyata

Semua di `crates/karat-desk/src/nav/`, diekspor lewat `karat_desk::nav::{keys, shells, sidebar}` (baris `pub mod` di
`nav/mod.rs`). Satu `NavCtx` per request, sama dengan yang dipakai `DeskViews` boot (interfaces.md bagian 4).

### `keys.rs`: identitas item dan penggabung lapisan

- `Item = Map<String, Json>` (dict baris/entri).
- `sidebar_item.py`: `as_item_type_columns(type, link_type)`, `item_type_columns(row)`, `payload_columns(row)`,
  `as_payload_row(row)`, `DESK_LINK_TYPES`.
- `sidebar.py`: `is_linked(item)`, `item_key(item) -> String`, `unlinked_key(item)` (`sha1("<type>|<label>")[:10]`),
  `is_computed_key(key)`, `shell_slug(name)`, `LINKED_IDENTITY_FIELDS`.
- `layers.py`: `resolve_layers(base, layers, key, apply_row, keep_unnamed) -> (Vec<Item>, HiddenMap)`,
  `apply_layer(items, rows, &mut hidden, &key, &mut apply_row, keep_unnamed)`, `stated_hidden(row)`. **Mode anchor
  (`anchor_layer`, `place_by_anchors`, `hidden_of` selain `stated_hidden`) belum ada**: milik S6b N4.

### `shells.rs`: tangga shell kanonik

- `ShellIndex::new(module_sidebars, code_only_module_heirs)`; `all`, `contains`, `workspace_owners`, `shell_of`,
  `shell_of_app`, `listed_in`, `resolve(kind, entity, module)` (tujuh anak tangga `sidebar.py:ShellIndex.resolve`).
- `home_shell(module_sidebars, canonical, workspace_shells, default_workspace) -> Option<String>`.
- `build_canonical_shells(module_sidebars, entity_module, routable, heirs, default_workspace, app_of_module)` (murni) dan
  `canonical_json(canonical)` (urutan key `ROUTABLE_ENTITY_KINDS`).
- `routable_entities(ctx, nav) -> Routable` (DocType `get_all` urutan bawaan disaring `can_read`, `allowed_reports`,
  `allowed_pages` tanpa `system_page`, `dashboards`).
- `canonical_shells(ctx, nav, module_sidebars, entity_module, heirs, default_workspace)
  -> FrappeResult<(canonical, home_shell)>`: padanan langsung `boot.py:load_desktop_data` bagian
  `build_canonical_shells(...)`, dengan `app_of_module` dari `modules.txt` (`karat_meta::modules::module_app`).

### `sidebar.rs`: `module_sidebars`

- `get_module_sidebars(ctx, nav) -> FrappeResult<Map<String, Json>>` (`boot.py:get_module_sidebars`), payload siap
  ditaruh di `bootinfo.module_sidebars`.
- `build_entity_module_map(ctx, module_sidebars)` dan versi murni `entity_module(module_sidebars, installed_apps)`.
- `code_only_module_heirs(ctx) -> IndexMap<String, Vec<String>>` (`utils/modules.py:get_code_only_module_heirs`, juga
  nilai boot `code_only_module_heirs` yang dikirim apa adanya). Kuncinya = `get_code_only_modules`.
- Tahapan yang bisa dipakai ulang: `get_navigable_modules`, `get_sidebar_bases` (`SidebarBase`), `get_sidebar_items`,
  `get_computed_bases`, `get_module_contents`, `arrange_contents`, `generate_items`, `build_computed_base`,
  `own_page_icon`, `get_module_workspaces`, `get_private_workspaces`, `get_permitted_onboardings`,
  `layer_names_for` (alamat `custom_sidebar/address.py:get_layers_for`: nama dokumen per shell, situs lalu user,
  tanpa `get_cached_doc`), `load_item_types`, `SidebarContext::for_modules`, `visible`
  (`ItemVisibility.visible`), `sections_holding_something`, `filter_sidebar_items(.., check_permission, keep_unseen)`,
  `attach_report`, `append_derived_items`, `resolve_sidebar` (None = shell dibuang), `resolve_private_sidebar`,
  `ResolvedSidebar::as_boot_entry`.
- Konstanta: `PRIVATE_MODULE`, `MODULE_CONTENT_ENTITIES`, `COMPUTED_DOCTYPE_LIMIT`, `DEFAULT_HEADER_ICON`,
  `PRIVATE_HEADER_ICON`, dan awal pesan D-4 `D4_LAYERS`, `D4_CUSTOM_RULE`.

Perilaku yang ditiru (boot.md bagian 6): basis terhitung tanpa dokumen membawa `computed: 0`, dan hanya dokumen
`Sidebar` tanpa baris yang mendapat `computed: 1`. Item terhitung membawa `null` untuk kolom yang tidak dibuat
`generate_items`. Item `hidden` dibuang. Shell yang hanya berisi Section Break/Spacer dibuang (shell `Private` tidak
pernah). Semua query lewat `run_list` dengan argumen upstream (`pluck="name"` ditulis `fields=["name"]`, karena
`run_list` pemanggil internal tidak menerima `pluck`; SQL-nya sama). Tanpa cache Redis `sidebar_computed_base` dan
`sidebar_item_types` (M4-D6). `_()` label = identitas (`en`, sama dengan S-MISC-05; bahasa lain ditahan guard S-BOOT-14).

Cabang yang dijawab D-4 (`ctx.not_implemented`, 501 `Karat M1: ...`):

1. `SidebarContext::for_modules`: ada lapisan Custom Sidebar yang berlaku untuk salah satu shell (`D4_LAYERS`). Jalur
   baca lapisan (`custom_sidebar.py:merged_for_viewer`/`merged_arrangement`, `allowed_added_item`, label/ikon
   lapisan, `customized: 1`) milik S6b N4.
2. `visible`: Sidebar Item Type ber-`permission_rule` `Custom` (`D4_CUSTOM_RULE`). `can_see` adalah Python milik app
   (`visibility.py:ItemVisibility.ask_the_type`): M6 `SPEC.md:383`, D-12.

## 3. Cara uji

```bash
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-desk --lib nav::            # keys, shells, sidebar (murni) + korpus oracle
KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-desk --test sidebar_db
```

Uji murni (boot.md 7.7):

- `nav::keys`: seluruh kunci item korpus Administrator dihitung ulang sama persis (165 baris `Sidebar Item` dokumen
  ditambah 16 item terhitung), `7857d3fe30` = `Section Break|Customization`, kolom payload lama/baru dan huruf
  besar/kecil, `shell_slug`, dan delapan kasus urutan lapisan (lapisan belakangan menang, baris kembar, lapisan yang
  semuanya tambahan, referensi hilang, dock membuang yang tidak dinamai, hidden dari basis lalu dibuka lagi).
- `nav::shells`: tabel tangga dua belas kasus (tujuh anak tangga, ditambah `Private`, pewaris, dan kasus None), seri
  `home_shell`, ladder owned/homeless, dan `home_shell` dari korpus oracle tiga user.
- `nav::sidebar`: `arrange_contents` (urutan dengan/tanpa workspace, potong 15/16), `generate_items` (0/1/2 Page,
  Report selalu ber-section, Dashboard tunggal, label Home, ikon `settings`, item "N more not shown" dengan `filters`
  `json.dumps`), header icon basis terhitung, `sections_holding_something`, klaim `entity_module`, urutan key
  `as_boot_entry`.

Uji DB (`tests/sidebar_db.rs`, hanya DB pribadi; transaksi tulis selalu di-rollback):

- `module_sidebars_sama_dengan_korpus`: `module_sidebars`, `entity_module`, `code_only_module_heirs`, `canonical_shell`,
  dan `home_shell` tiga user sama persis dengan `tests/data/boot-nav_<user>.json`, termasuk urutan key. Bila snapshot
  memuat lapisan yang berlaku (fixture v4), D-4 `D4_LAYERS` diterima dan dicetak; S6b N4 mengubahnya menjadi
  perbandingan penuh.
- `varian_sama_dengan_rekaman_oracle`: `tests/data/boot-nav-variants.sql` (tanpa lapisan; workspace pribadi
  `derived: 1` di shell dokumen dan terhitung; modul `Private` dengan shell `Private` `computed: 1` ikon `user`; item
  `hidden`; Sidebar `Workflow` tanpa baris `computed: 1`; onboarding dengan role implisit System Manager dan pemilihan
  yang paling awal dibuat; klaim `is_default_module` dua shell) dibandingkan dengan `boot-nav-variants.json`.
- `lapisan_custom_sidebar_d4`, `item_type_aturan_custom_d4`: kedua cabang D-4; lapisan milik user lain diabaikan.

Rekam ulang (keduanya hanya membaca oracle, memegang `oracle_lock_shared`):

- `crates/karat-desk/tests/data/boot-nav-record.sh` -> `boot-nav_<user>.json` (`GET /desk`; Administrator login sandi
  lalu logout, dua user lain token API).
- `crates/karat-desk/tests/data/boot-nav-variants-record.sh` -> `boot-nav-variants.json`. SQL varian dijalankan di
  satu transaksi oracle (`docker exec -i karat-oracle-backend-1`, Python frappe, SQL mentah tanpa controller) yang
  selalu di-rollback. Sesudahnya cache dokumen `research-m4-s6a-*` dan kolom `Private` hash `sidebar_computed_base`
  dibersihkan, lalu jumlah baris yang disentuh dibandingkan sebelum dan sesudah. Rekaman ulang v3 identik byte demi byte.

## 4. Skenario

Tidak ada skenario difftest baru. Modul belum dipasang ke route mana pun, jadi tidak ada respons yang bisa dibedakan.
Skenario boot `desk/boot_user_*`, `boot_fixture_v4_*`, dan `www/desk_boot` milik S6b (N5). Pembanding perilaku S6a
adalah korpus dan rekaman varian oracle di bagian 3.

## 5. Registri

Baris S-BOOT-07 milik S6b (plan bagian 4.1: "S-BOOT-01..13 | S6b (data dari S5a, S6a)"), jadi S6a tidak menyuntingnya.
Kedua cabang D-4 di `nav/sidebar.rs` sementara ditandai komentar biasa ("D-4 (registri: handoff-s06a.md ...,
S-BOOT-07)") dan konstanta `D4_LAYERS`/`D4_CUSTOM_RULE`, tanpa penanda `STUB` (uji `stub_registry` aturan 3 menolak
penanda di file yang belum ada di Lokasi). Kode ini belum terjangkau dari HTTP: `module_sidebars` dari luar tetap
rekaman S-BOOT-07 ber-guard S-BOOT-01. Usulan, untuk G1 (M4-D22 a) atau langsung S6b:

- **S-BOOT-07**:
  - Lokasi: dari "sama dengan S-BOOT-01" menjadi "sama dengan S-BOOT-01; `crates/karat-desk/src/nav/sidebar.rs`
    (`SidebarContext::for_modules`, `visible`)".
  - Perilaku, tambahkan: "Port `module_sidebars` (`nav::sidebar::get_module_sidebars`, M4 S6a) belum dipasang ke boot.
    Cabangnya menjawab D-4 untuk lapisan Custom Sidebar yang berlaku (`custom_sidebar.py:merged_for_viewer`, S6b N4)
    dan Sidebar Item Type ber-aturan `Custom` (`visibility.py:ask_the_type`, `can_see` app)".
  - Bersamaan, dua komentar "D-4 (registri: ...)" di `nav/sidebar.rs` diganti `// STUB S-BOOT-07: ...`.
- **Saat S6b N5 menghapus S-BOOT-07**: cabang lapisan hilang bersama N4. Cabang aturan `Custom` dipindah ke S-BOOT-28
  (hook app lain, M6 `SPEC.md:383`, plan bagian 4.1) dengan Lokasi `crates/karat-desk/src/nav/sidebar.rs:visible`.

Tidak ada baris `docs/stubs.md` atau `docs/deviations.md` yang diubah S6a. Tidak ada DEV baru.

## 6. Upstream map

Baris untuk [docs/upstream-map.md](../upstream-map.md), digabung gerbang:

- Tambah baris:

  | Sidebar dan shell Desk (`karat-desk::nav::{keys,shells,sidebar}`, tahap S6a M4) | `desk/doctype/sidebar/sidebar.py`, `desk/doctype/sidebar_item/sidebar_item.py`, `desk/doctype/sidebar_item_type/{visibility,sidebar_item_type}.py`, `desk/layers.py`, `desk/doctype/custom_sidebar/address.py`, `desk/doctype/module_onboarding/module_onboarding.py`, `utils/modules.py`, `boot.py` | ada, belum dipasang ke boot (S6b N5). `sidebar.py` (`MODULE_CONTENT_ENTITIES`, `get_module_contents`, `arrange_contents`, `generate_items`, `build_computed_base`, `own_page_icon`, `get_computed_bases` tanpa cache, `get_sidebar_items`, `get_sidebar_bases`, `get_navigable_modules`, `get_module_workspaces`, `get_private_workspaces`, `all_private_rows`, `SidebarContext.for_modules`, `filter_sidebar_items`, `attach_report`, `append_derived_items`, `resolve_sidebar`, `resolve_private_sidebar`, `ResolvedSidebar.as_boot_entry`, `is_linked`, `item_key`, `unlinked_key`, `is_computed_key`, `shell_slug`, `ShellIndex`, `home_shell`, `build_canonical_shells`, `routable_entities`, `app_of_module`), `sidebar_item.py` (`as_item_type_columns`, `item_type_columns`, `payload_columns`, `as_payload_row`), `visibility.py` (`ItemVisibility.visible`/`decide`, `sections_holding_something`), `sidebar_item_type.py::load_item_types`, `layers.py` (`resolve_layers`, `apply_layer` tanpa anchor, `stated_hidden`), `address.py::get_layers_for` (alamat saja), `module_onboarding.py::get_permitted_onboardings`, `utils/modules.py::get_code_only_modules`/`get_code_only_module_heirs`/`get_visible_modules`, `boot.py::get_module_sidebars`/`build_entity_module_map`. D-4: lapisan Custom Sidebar (S6b N4) dan aturan `Custom` (M6) |

- Baris "Sidebar v16": tambahkan rujukan ke baris di atas untuk `desk/doctype/sidebar*/`.

## 7. Untuk tahap berikutnya

- **S6b N4 (lapisan)**: ganti cabang D-4 di `SidebarContext::for_modules` dengan `nav/layers.rs`.
  `layer_names_for(ctx, user, modules, shells)` sudah memberi nama dokumen per shell dalam urutan penerapan (situs lalu
  user, lapisan milik shell menang atas lapisan modul lama). `get_layers_for` memakai `get_cached_doc`; isi dokumen
  dibaca S6b. Yang masih perlu di `resolve_sidebar`: `merged_for_viewer` lalu `allowed_added_item`, `hidden` dari
  lapisan diteruskan ke `append_derived_items` (parameternya sudah ada), label/`header_icon` lapisan, dan
  `customized`. Di `resolve_private_sidebar` hanya lapisan user sendiri. `keys::resolve_layers` belum punya mode
  anchor. Sesudah itu cabang lapisan `module_sidebars_sama_dengan_korpus` dijadikan perbandingan penuh.
- **S6b N5 (boot)**: di `boot::get_bootinfo`, dengan `NavCtx` yang sama dengan `DeskViews` boot:

  ```rust
  let ms = nav::sidebar::get_module_sidebars(ctx, &mut nav).await?;
  let em = nav::sidebar::build_entity_module_map(ctx, &ms).await?;
  let heirs = nav::sidebar::code_only_module_heirs(ctx).await?;
  let default_ws = /* bootinfo.user.default_workspace.name */;
  let (canonical, home) = nav::shells::canonical_shells(ctx, &mut nav, &ms, &em, &heirs, default_ws).await?;
  // bootinfo: module_sidebars = ms, entity_module = em, canonical_shell = shells::canonical_json(&canonical),
  // home_shell = home, code_only_module_heirs = heirs (urutan key boot ikut load_desktop_data)
  ```

  Urutan key boot: `dock`, `module_sidebars`, `entity_module`, `canonical_shell`, `home_shell` (`load_desktop_data`);
  `code_only_module_heirs` di tempat asalnya di `get_bootinfo`. Lalu S-BOOT-07..10 dan baris registri bagian 5.
- **G1 (fixture v4)**: jalankan ulang kedua perekam di bagian 3 (hanya membaca/rollback). SQL varian memakai baris v3
  frappe (`Users` idx 4 = User Group, baris `Workflow`, `Geo` idx 1 = Country) dan menghapus lapisan lebih dulu, jadi
  tetap berlaku di v4. Lalu `KARAT_TEST_SITES=... cargo test -p karat-desk --test sidebar_db` dan
  `cargo test -p karat-desk --lib nav::` (`home_shell_dari_korpus_oracle` dan `kunci_korpus_boot_oracle` membaca
  korpus baru). Dengan lapisan v4 yang berlaku, uji korpus mencetak D-4 untuk user yang terkena; itu benar sampai
  S6b N4.

## 8. Catatan lingkungan

- DB `karat_m4s06`, `var/sites-karat_m4s06`, dan prefix Redis `karat_m4s06` dibuat lewat `scripts/karat-env.sh` dan
  dibersihkan di akhir tahap. `karat serve` pribadi hanya di 18306 (`KARAT_DB_MAX_CONNECTIONS=4`), sudah dihentikan.
- Oracle: perekam `boot-nav-record.sh` login Administrator dengan sandi (baris `tabSessions` dan Activity Log
  login/logout, dipulihkan G1). Perekam varian tidak meninggalkan baris (diperiksa), dan cache Redis oracle yang
  sempat terisi baris rollback dibersihkan. Counter seri tidak berubah (`''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7).
