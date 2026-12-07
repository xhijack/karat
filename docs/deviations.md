# Deviasi dari oracle

Setiap perbedaan perilaku yang disengaja dicatat di sini dan dirujuk dari skenario difftest (`deviation:`).

| ID | Deviasi | Alasan | Sejak |
| --- | --- | --- | --- |
| DEV-1 | Field `exc` tidak berisi traceback Python. `exc_type` dan pesannya tetap sama | Tidak ada Python | M0 |
| DEV-2 | Nama hash acak, timestamp, dan token sesi berbeda nilainya | Acak per proses; difftest menormalkan | M0 |
| DEV-3 | Urutan key JSON tidak dijamin sama | Serializer berbeda | M0 |
| DEV-4 | Server Script tidak dieksekusi | D9, menunggu Q1 | M0 |
| DEV-5 | Payload job di Redis tidak kompatibel dengan RQ | D11 | M0 |
