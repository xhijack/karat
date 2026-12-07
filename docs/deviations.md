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
