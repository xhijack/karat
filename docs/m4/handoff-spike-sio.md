# M4 S4: spike socketioxide 0.19.1

Spike gelombang 1 untuk S12 (docs/m4/plan.md S4 "Spike socketioxide", M4-D10, F-21; risiko bagian 10 baris
"socketioxide tidak mendukung dekoder variadik atau pembersihan namespace"). Dikerjakan 11 Des 2026, ±30 menit.
Tidak ada kode produksi dan tidak ada dependency baru di workspace: crate sementara di scratch
(`sio-spike`, `[workspace]` sendiri, `Cargo.lock` disalin dari workspace, `--offline`, target di
`/mnt/01DBBA1D2B3C1F60/karat-m4-s04-spike-target`), dijalankan di `127.0.0.1:18404`, lalu prosesnya dimatikan.
Kodenya ada di Lampiran A. Direktori crate di scratch dan target spike (±430 MB di `/mnt`, bukan disk root) belum
terhapus karena izin `rm -rf` ditolak untuk agen S4; ORCH boleh menghapus keduanya
(`/mnt/01DBBA1D2B3C1F60/karat-m4-s04-spike-target`, `<scratchpad>/m4-s04/spike`).

Versi yang diuji sama dengan `Cargo.lock` workspace: `socketioxide 0.19.1` (fitur `extensions`),
`socketioxide-core 0.21.0`, `socketioxide-parser-common 0.18.0`, `engineioxide 0.18.1`, `axum 0.8.9`.

## Ringkasan

| Pertanyaan | Hasil | Perlu fork/ADR? |
| --- | --- | --- |
| Dekoder argumen variadik (`doc_subscribe(doctype, docname)` dengan argumen kurang, lebih, atau bertipe aneh; docs/m4/realtime.md 4 butir 4, 2.3) | **Bisa** tanpa fork: tipe `Args(Vec<Value>)` yang `Deserialize`-nya memanggil `deserialize_tuple` | Tidak |
| Pembersihan namespace anak dinamis (padanan `cleanupEmptyChildNamespaces`, realtime.md 4 butir 2, jebakan 18, R10) | **Bisa** tanpa fork: `SocketIo::delete_ns(path)` dipanggil di middleware saat menolak namespace yang bukan site | Tidak |
| Event tak dikenal (Node mengabaikannya tanpa ack) | `SocketRef::on_fallback` menerima semua event yang tidak punya handler, dengan `Data<Args>` yang sama | Tidak |

**Rekomendasi**: S12 memakai socketioxide 0.19.1 apa adanya. Tidak perlu fork, lapisan handler sendiri di atas
engine, maupun draft ADR. Keputusan final tetap di G1 (plan bagian 3.3), sebelum S12 mulai.

## 1. Dekoder argumen variadik

### Mekanisme (source)

- `socketioxide-parser-common-0.18.0/src/value/mod.rs:from_value` (19–42): bila `is_de_tuple::<T>()` benar,
  data dideserialisasi dari **seluruh** array event; bila tidak, hanya elemen pertama (`FirstElement`). Inilah
  sebab `Data<serde_json::Value>` hanya membaca argumen pertama dan tuple harus pas panjangnya.
- `socketioxide-core-0.21.0/src/parser.rs:is_de_tuple` (562–567) mendeteksi tuple dengan deserializer penguji
  `IsTupleSerde`: `deserialize_tuple`/`deserialize_tuple_struct` memberi `true`, selain itu `false`.
- `socketioxide-parser-common-0.18.0/src/value/de.rs` (`deserialize_tuple` 181–193): visitor dibungkus
  `SeqVisitor` yang melewati elemen pertama (nama event) bila `with_event`, lalu meneruskan ke
  `serde_json::Deserializer::deserialize_tuple`, yang mengabaikan `len` (diperlakukan sebagai seq).

Jadi tipe yang `Deserialize`-nya memanggil `deserialize_tuple(usize::MAX, visitor)` dan visitor-nya
mengumpulkan semua elemen (`visit_seq` sampai habis) menerima semua argumen setelah nama event, berapa pun jumlah dan
tipenya.

### Hasil [spike, klien polling Python]

Handler `s.on("doc_subscribe", async |s, Data(Args(a)): Data<Args>| s.emit("echo", &a))`:

| Paket dari klien (`42/good.localhost,` + …) | Dikirim balik |
| --- | --- |
| `["doc_subscribe"]` | `["echo",[]]` |
| `["doc_subscribe","KT Simple"]` | `["echo",["KT Simple"]]` |
| `["doc_subscribe","KT Simple","x"]` | `["echo",["KT Simple","x"]]` |
| `["doc_subscribe","KT Simple",null,3,{"a":1},[1,2],true,"extra"]` | `["echo",["KT Simple",null,3,{"a":1},[1,2],true,"extra"]]` |
| `["doc_open","KT Simple","y"]` (tanpa handler `doc_open`, ada `on_fallback`) | `["fallback",["KT Simple","y"]]` |

Catatan untuk S12:

- Koersi `String()` JS (`null` → `"null"`, argumen hilang → `"undefined"`, angka JS, array di-join `,`, objek
  `"[object Object]"`; realtime.md 2.3, jebakan 16) tetap ditulis sendiri di atas `Vec<Value>` (fungsi murni, uji
  unit). socketioxide tidak ikut campur.
- Paket biner tidak dipakai Desk. Dengan `Args(Vec<serde_json::Value>)` lampiran biner akan menjadi deret angka
  (dokumen `Data`), jadi tidak perlu ditangani khusus.
- `on_fallback` (`socketioxide-0.19.1/src/socket.rs:498`) memberi tempat tunggal untuk "lainnya: diabaikan tanpa
  ack" (realtime.md 2.3 baris terakhir) dan untuk `flow:*`/`open_in_editor` (DEV-34) bila tidak diberi handler
  sendiri.

## 2. Pembersihan namespace anak

### Mekanisme (source)

- `socketioxide-0.19.1/src/client.rs:Client::sock_connect` (60–119): untuk path yang cocok `dyn_ns`, namespace
  anak dibuat lalu **disisipkan ke `nsps` di `on_success` sebelum** task connect (dan middleware) berjalan
  (80–90). Tidak ada jalur yang menghapusnya, jadi CONNECT ke `/acak-1`, `/acak-2`, … menumbuhkan `nsps` selamanya.
- `socketioxide-0.19.1/src/io.rs:SocketIo::delete_ns` (502–504) → `client.rs:Client::delete_ns` (175–188):
  menghapus entri `nsps` lalu `ns.close(ServerNSDisconnect).now_or_never()`. Publik, sinkron, dan boleh dipanggil
  dari middleware (tidak ada kunci `nsps` yang dipegang saat middleware berjalan, karena connect berjalan di task
  terpisah).
- `SocketIo` adalah extractor middleware, handler pesan, dan handler disconnect (`extract/socket.rs:198-221`).
- `SocketIo::of(path)` (`io.rs:568`, `get_op` 702–707) membaca `nsps`, jadi namespace anak dinamis **bisa** dipilih
  setelah ada socket yang CONNECT ke sana. Ini mengunci butir 4.3 realtime.md: untuk publish cukup, karena tanpa
  socket memang tidak ada penerima.

### Hasil [spike]

Middleware `mw(s: SocketRef, io: SocketIo)` menolak namespace selain `/good.localhost` dengan `"Invalid
namespace"` dan memanggil `io.delete_ns(s.ns())` sebelum `Err`:

```text
nsps awal                               ["/"]
CONNECT /acak-0 … /acak-4 (5 sesi)      masing-masing 44/acak-N,{"message":"Invalid namespace"}
nsps sesudahnya                         ["/"]            (tanpa delete_ns: 6 entri)
CONNECT /good.localhost                 40/good.localhost,{"sid":"…"}
nsps akhir                              ["/","/good.localhost"]
```

Penolakan tetap terkirim ke klien (`44`), karena task connect memegang `Arc<Namespace>` sendiri.

Batas dan aturan untuk S12 (realtime.md jebakan 18):

- `delete_ns` memutus **semua** socket di namespace itu. Panggil hanya bila nama namespace (tanpa `/`) **bukan site
  yang ada** (`state.sites.exists`). Penolakan karena Origin, kredensial, atau Host yang tidak cocok dengan namespace
  site lain yang sah tidak boleh menghapus namespace itu.
- Namespace site yang sah dibiarkan walau kosong. Jumlahnya dibatasi jumlah site (NFR-8). Bila site dihapus saat
  proses hidup, `on_disconnect` socket terakhir boleh memanggil `delete_ns` setelah memeriksa ulang
  `sites.exists`.
- Jangan pernah `delete_ns("/")`. Dengan fitur `v4` itu panik (`client.rs:177-182`); workspace tidak memakai `v4`,
  tetapi aturan ini tetap berlaku.
- CONNECT serentak ke namespace palsu yang sama aman: yang kalah balapan memakai `Arc` yang sudah dilepas, atau
  membuat entri baru yang dihapus lagi oleh middleware-nya sendiri.
- Sesi engine.io yang tidak pernah tersambung ke namespace mana pun ditutup sendiri oleh `connect_timeout`
  (`client.rs:spawn_connect_timeout_task` 133–146), jadi tidak perlu pembersihan tambahan.

## 3. Pengamatan lain

- Server mengirim ping engine.io (`2`) di payload yang sama dengan, atau sebelum, `44`/`40` CONNECT. Ini cocok
  dengan jebakan 12 acceptance.md (Karat ping sebelum ack, oracle tidak). Klien harness H4 (`crates/karat-difftest/
  src/sio.rs`) membalas `3` dan mengabaikannya. Perbedaan ini tidak terlihat oleh Desk, jadi tidak perlu ditiru.
  Bila S12 ingin menyamakan, itu masuk DEV-13 (diperluas).
- Middleware yang menolak dengan `Err(&'static str)` menghasilkan `{"message": "<teks>"}`, sama dengan
  `ConnectReject` Karat sekarang.

## 4. Keputusan yang diminta di G1

1. Tidak ada fork socketioxide. Tidak ada draft ADR.
2. S12 menulis `Args` (Lampiran A) dan koersi `js_string` di `crates/karat-realtime`, lalu memakai `on_fallback`
   untuk event yang diabaikan.
3. S12 memanggil `io.delete_ns` di `server.rs:authenticate` pada penolakan `InvalidNamespace` bila namespace bukan
   site yang ada. Uji: CONNECT ke N namespace acak, lalu `io.nsps().len()` tetap; CONNECT ke site sah dari Host lain
   tidak menghapus namespace site itu dan tidak memutus socket di dalamnya.

## Lampiran A. Kode spike

```rust
/// Semua argumen setelah nama event, berapa pun jumlah dan tipenya (padanan `...args` JS).
struct Args(Vec<serde_json::Value>);

impl<'de> Deserialize<'de> for Args {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Args;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("argumen event")
            }
            fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Args, S::Error> {
                let mut out = Vec::new();
                while let Some(v) = seq.next_element::<serde_json::Value>()? {
                    out.push(v);
                }
                Ok(Args(out))
            }
        }
        // is_de_tuple = true: parser memberikan seluruh ekor array; serde_json mengabaikan `len`.
        d.deserialize_tuple(usize::MAX, V)
    }
}

async fn mw(s: SocketRef, io: SocketIo) -> Result<(), &'static str> {
    if s.ns() != "/good.localhost" {
        io.delete_ns(s.ns()); // namespace anak sudah disisipkan sebelum middleware (client.rs:80-90)
        return Err("Invalid namespace");
    }
    Ok(())
}

async fn on_connect(s: SocketRef) {
    s.on("doc_subscribe", async |s: SocketRef, Data(Args(a)): Data<Args>| {
        let _ = s.emit("echo", &a);
    });
    s.on_fallback(async |s: SocketRef, Data(Args(a)): Data<Args>| {
        let _ = s.emit("fallback", &a);
    });
}
// main: io.dyn_ns("/{site}", on_connect.with(mw)); io.ns("/", async || {});
// route GET /count -> io.nsps() (ns_path terurut); axum 0.8 + SocketIo::new_layer, 127.0.0.1:18404.
```

Klien uji: Python `urllib` polling (handshake, `40/<ns>,`, GET, `42/<ns>,[...]`, GET), tanpa dependency.
