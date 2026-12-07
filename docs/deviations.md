# Deviasi dari oracle

Setiap perbedaan perilaku yang disengaja dicatat di sini dan dirujuk dari skenario difftest (`deviation:`).

| ID | Deviasi | Alasan | Sejak |
| --- | --- | --- | --- |
| DEV-1 | Field `exc` tidak berisi traceback Python. `exc_type` dan pesannya tetap sama | Tidak ada Python | M0 |
| DEV-2 | Nama hash acak, timestamp, dan token sesi berbeda nilainya | Acak per proses; difftest menormalkan | M0 |
| DEV-3 | Urutan key JSON tidak dijamin sama | Serializer berbeda | M0 |
| DEV-4 | Server Script tidak dieksekusi | D9, menunggu Q1 | M0 |
| DEV-5 | Payload job di Redis tidak kompatibel dengan RQ | D11 | M0 |
| DEV-6 | Nama site ilegal (`X-Frappe-Site-Name` atau Host di luar `^[a-zA-Z0-9._-]+$`) dijawab 404 Werkzeug `<site> does not exist.` seperti site tak dikenal | Oracle crash di jalur error lalu gunicorn menjawab 500 HTML polos (bug upstream, lifecycle §2.2). Meniru crash tidak berguna; lewat nginx jalur ini tidak terjangkau | M1 |
| DEV-7 | Hash `argon2` di `__Auth` diverifikasi (crate `argon2`, FR-AUTH-5); login dengan hash itu berhasil | Oracle tidak punya backend argon2 passlib (`argon2_cffi`), jadi `verify` melempar `MissingBackendError` dan login 500 (auth §2.3, §6.25). Tidak ada hash argon2 di oracle maupun snapshot, dan M1 tidak membuat hash; keputusan akhir (ADR) sebelum M2 | M1 |
| DEV-8 | `Session.update` setelah respons tidak menghapus `csrf_token` yang dibuat request lain sejak data sesi request ini dibaca | Upstream menulis ulang seluruh `sessiondata` dari salinan request (balapan Redis), sehingga POST berikutnya bisa ditolak 400. Hanya terjadi pada request paralel setelah restart (cache kosong); tidak terlihat di alur berurutan | M1 |
| DEV-9 | `/desk` tidak menyisipkan `<script … flow_launcher …>` sebelum `</body>` (hook `after_request` `frappe/flow/launcher.py:add_to_page`); tiga request `flow_launcher.bundle.*.js` dan `dist/flow/*` dari HAR tidak terjadi | D-9: Flow non-goal SPEC. Menyisipkannya memasang tombol dan Cmd/Ctrl+I yang memanggil API `frappe.flow.*` yang tidak ada di Karat. Desk tetap jalan tanpa skrip ini (www §5.3). `boot.ui_islands` tetap dikirim (tahap boot) | M1 |
| DEV-10 | Lapisan nginx Karat (`karat_http::nginx`) tidak mengompres respons (gzip on-the-fly nginx: `Content-Encoding: gzip`, ETag lemah `W/…`, `Vary: Accept-Encoding`), tidak mengirim `Server: nginx`, dan reason phrase status mengikuti hyper (`301 Moved Permanently`, `405 Method Not Allowed`), bukan Werkzeug (`301 MOVED PERMANENTLY`) atau nginx (`405 Not Allowed`) | Semua itu lapisan transport deployment oracle, bukan perilaku Frappe; browser dan klien API tidak bergantung padanya. Body, status, MIME, `ETag`/`Last-Modified`, Range, 304/404/405/416, rewrite, dan header keamanan nginx tetap ditiru (www §2.13, §7.5). Difftest tidak mengirim `Accept-Encoding` | M1 |
