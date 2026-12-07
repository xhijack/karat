# Kontrak Desk

Dihasilkan oleh `scripts/har-to-contract.py` dari `e2e/har/desk-flow.har`: 208 request, 18 endpoint backend unik, 3 varian socket.io.
Alur: login, /desk, list KT Simple, form baru, save, reload. Nilai rahasia disamarkan.

## Indeks semua request

| # | Method | Path | Query | Status | Content-Type | Kali per method+path |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | GET | `/login` | `` | 200 | text/html; charset=utf-8 | 1 |
| 2 | GET | `/assets/frappe/dist/css/website.bundle.KMSTKB73.css` | `` | 200 | text/css | 1 |
| 3 | GET | `/assets/frappe/dist/css/login.bundle.VI46WCZ6.css` | `` | 200 | text/css | 1 |
| 4 | GET | `/assets/frappe/dist/js/frappe-web.bundle.Z4QAYSAD.js` | `` | 200 | application/javascript | 1 |
| 5 | GET | `/website_script.js` | `` | 200 | text/javascript; charset=utf-8 | 1 |
| 6 | GET | `/assets/frappe/icons/lucide/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 7 | GET | `/assets/frappe/icons/timeless/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 8 | GET | `/assets/frappe/icons/espresso/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 9 | GET | `/assets/frappe/images/frappe-framework-logo.svg` | `` | 200 | image/svg+xml | 6 |
| 10 | GET | `/assets/frappe/css/fonts/inter/InterVariable.woff2` | `` | 200 | font/woff2 | 6 |
| 11 | GET | `/assets/frappe/dist/js/file_uploader.bundle.QFQKMBG2.js` | `` | 200 | application/javascript | 6 |
| 12 | POST | `/api/method/login` | `` | 200 | application/json | 1 |
| 13 | GET | `/desk` | `` | 200 | text/html; charset=utf-8 | 2 |
| 14 | GET | `/assets/frappe/dist/css/desk.bundle.GPRFI6XE.css` | `` | 200 | text/css | 5 |
| 15 | GET | `/assets/frappe/dist/css/report.bundle.3KSJT6MS.css` | `` | 200 | text/css | 5 |
| 16 | GET | `/assets/frappe/dist/js/libs.bundle.2C7YIMWO.js` | `` | 200 | application/javascript | 5 |
| 17 | GET | `/assets/frappe/dist/js/billing.bundle.36I6UHPJ.js` | `` | 200 | application/javascript | 5 |
| 18 | GET | `/assets/frappe/dist/js/desk.bundle.IXLOD7NR.js` | `` | 200 | application/javascript | 5 |
| 19 | GET | `/assets/frappe/dist/js/list.bundle.QEC7Z6ZA.js` | `` | 200 | application/javascript | 5 |
| 20 | GET | `/assets/frappe/dist/js/form.bundle.YPRKEMU4.js` | `` | 200 | application/javascript | 5 |
| 21 | GET | `/assets/frappe/dist/js/controls.bundle.OFSVREPW.js` | `` | 200 | application/javascript | 5 |
| 22 | GET | `/assets/frappe/dist/js/report.bundle.ZPXD3SHJ.js` | `` | 200 | application/javascript | 5 |
| 23 | GET | `/assets/frappe/dist/js/telemetry.bundle.RXBBNH3H.js` | `` | 200 | application/javascript | 5 |
| 24 | GET | `/assets/frappe/icons/lucide/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 25 | GET | `/assets/frappe/icons/timeless/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 26 | GET | `/assets/frappe/images/frappe-framework-logo.svg` | `` | 200 | image/svg+xml | 6 |
| 27 | GET | `/assets/frappe/dist/js/flow_launcher.bundle.4OJYS4AM.js` | `` | 200 | application/javascript | 5 |
| 28 | GET | `/assets/frappe/css/fonts/inter/InterVariable.woff2` | `` | 200 | font/woff2 | 6 |
| 29 | GET | `/assets/frappe/icons/espresso/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 30 | GET | `/assets/frappe/icons/desktop_icons/alphabets.svg` | `v=1796609268.0` | 200 | image/svg+xml | 5 |
| 31 | GET | `/assets/frappe/icons/module-icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 5 |
| 32 | GET | `/assets/frappe/dist/js/file_uploader.bundle.QFQKMBG2.js` | `` | 200 | application/javascript | 6 |
| 33 | GET | `/assets/frappe/sounds/email.mp3` | `` | 206 | audio/mpeg | 5 |
| 34 | GET | `/assets/frappe/sounds/submit.mp3` | `` | 206 | audio/mpeg | 5 |
| 35 | GET | `/assets/frappe/sounds/cancel.mp3` | `` | 206 | audio/mpeg | 5 |
| 36 | GET | `/assets/frappe/sounds/delete.mp3` | `` | 206 | audio/mpeg | 5 |
| 37 | GET | `/assets/frappe/sounds/click.mp3` | `` | 206 | audio/mpeg | 5 |
| 38 | GET | `/assets/frappe/sounds/error.mp3` | `` | 206 | audio/mpeg | 5 |
| 39 | GET | `/assets/frappe/sounds/alert.mp3` | `` | 206 | audio/mpeg | 5 |
| 40 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n91etdyg` | 200 | text/plain; charset=UTF-8 | 18 |
| 41 | GET | `/api/method/frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values` | `_=1796610073854` | 200 | application/json | 5 |
| 42 | GET | `/api/method/frappe.desk.desk_page.getpage` | `name=desktop&_=1796610073855` | 200 | application/json | 1 |
| 43 | GET | `/api/method/frappe.desk.doctype.notification_log.notification_log.get_notification_logs` | `limit=20&_=1796610073856` | 200 | application/json | 7 |
| 44 | POST | `/socket.io/` | `EIO=4&transport=polling&t=n91gd25y&sid=<REDACTED>` | 200 | text/html | 5 |
| 45 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n91gf53c&sid=<REDACTED>` | 200 | text/plain; charset=UTF-8 | 18 |
| 46 | GET | `/socket.io/` | `EIO=4&transport=websocket&sid=<REDACTED>` | 101 |  | 18 |
| 47 | GET | `/api/method/frappe.desk.doctype.notification_log.notification_log.get_notification_logs` | `limit=20&_=1796610073857` | 200 | application/json | 7 |
| 48 | GET | `/assets/frappe/dist/flow/frappe.flow.chat.island.CkOJuTbe.js` | `` | 200 | application/javascript | 5 |
| 49 | GET | `/assets/frappe/dist/flow/frappe.island.BQybrvTG.css` | `` | 200 | text/css | 5 |
| 50 | GET | `/desk` | `` | 200 | text/html; charset=utf-8 | 2 |
| 51 | GET | `/assets/frappe/dist/css/desk.bundle.GPRFI6XE.css` | `` | 200 | text/css | 5 |
| 52 | GET | `/assets/frappe/dist/css/report.bundle.3KSJT6MS.css` | `` | 200 | text/css | 5 |
| 53 | GET | `/assets/frappe/dist/js/libs.bundle.2C7YIMWO.js` | `` | 200 | application/javascript | 5 |
| 54 | GET | `/assets/frappe/dist/js/billing.bundle.36I6UHPJ.js` | `` | 200 | application/javascript | 5 |
| 55 | GET | `/assets/frappe/dist/js/desk.bundle.IXLOD7NR.js` | `` | 200 | application/javascript | 5 |
| 56 | GET | `/assets/frappe/dist/js/list.bundle.QEC7Z6ZA.js` | `` | 200 | application/javascript | 5 |
| 57 | GET | `/assets/frappe/dist/js/form.bundle.YPRKEMU4.js` | `` | 200 | application/javascript | 5 |
| 58 | GET | `/assets/frappe/dist/js/controls.bundle.OFSVREPW.js` | `` | 200 | application/javascript | 5 |
| 59 | GET | `/assets/frappe/dist/js/report.bundle.ZPXD3SHJ.js` | `` | 200 | application/javascript | 5 |
| 60 | GET | `/assets/frappe/dist/js/telemetry.bundle.RXBBNH3H.js` | `` | 200 | application/javascript | 5 |
| 61 | GET | `/assets/frappe/icons/lucide/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 62 | GET | `/assets/frappe/icons/timeless/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 63 | GET | `/assets/frappe/images/frappe-framework-logo.svg` | `` | 200 | image/svg+xml | 6 |
| 64 | GET | `/assets/frappe/dist/js/flow_launcher.bundle.4OJYS4AM.js` | `` | 200 | application/javascript | 5 |
| 65 | GET | `/assets/frappe/icons/espresso/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 66 | GET | `/assets/frappe/icons/desktop_icons/alphabets.svg` | `v=1796609268.0` | 200 | image/svg+xml | 5 |
| 67 | GET | `/assets/frappe/icons/module-icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 5 |
| 68 | GET | `/assets/frappe/css/fonts/inter/InterVariable.woff2` | `` | 200 | font/woff2 | 6 |
| 69 | GET | `/assets/frappe/dist/js/file_uploader.bundle.QFQKMBG2.js` | `` | 200 | application/javascript | 6 |
| 70 | GET | `/assets/frappe/sounds/email.mp3` | `` | 206 | audio/mpeg | 5 |
| 71 | GET | `/assets/frappe/sounds/submit.mp3` | `` | 206 | audio/mpeg | 5 |
| 72 | GET | `/assets/frappe/sounds/cancel.mp3` | `` | 206 | audio/mpeg | 5 |
| 73 | GET | `/assets/frappe/sounds/delete.mp3` | `` | 206 | audio/mpeg | 5 |
| 74 | GET | `/assets/frappe/sounds/click.mp3` | `` | 206 | audio/mpeg | 5 |
| 75 | GET | `/assets/frappe/sounds/error.mp3` | `` | 206 | audio/mpeg | 5 |
| 76 | GET | `/assets/frappe/sounds/alert.mp3` | `` | 206 | audio/mpeg | 5 |
| 77 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n91wsj40` | 200 | text/plain; charset=UTF-8 | 18 |
| 78 | GET | `/api/method/frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values` | `_=1796610074693` | 200 | application/json | 5 |
| 79 | GET | `/api/method/frappe.desk.doctype.notification_log.notification_log.get_notification_logs` | `limit=20&_=1796610074694` | 200 | application/json | 7 |
| 80 | GET | `/api/method/frappe.desk.doctype.notification_log.notification_log.get_notification_logs` | `limit=20&_=1796610074695` | 200 | application/json | 7 |
| 81 | POST | `/socket.io/` | `EIO=4&transport=polling&t=n91yaoyd&sid=<REDACTED>` | 200 | text/html | 5 |
| 82 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n91ybfqd&sid=<REDACTED>` | 200 | text/plain; charset=UTF-8 | 18 |
| 83 | GET | `/socket.io/` | `EIO=4&transport=websocket&sid=<REDACTED>` | 101 |  | 18 |
| 84 | GET | `/assets/frappe/dist/flow/frappe.flow.chat.island.CkOJuTbe.js` | `` | 200 | application/javascript | 5 |
| 85 | GET | `/assets/frappe/dist/flow/frappe.island.BQybrvTG.css` | `` | 200 | text/css | 5 |
| 86 | GET | `/desk/kt-simple` | `` | 200 | text/html; charset=utf-8 | 1 |
| 87 | GET | `/assets/frappe/dist/css/desk.bundle.GPRFI6XE.css` | `` | 200 | text/css | 5 |
| 88 | GET | `/assets/frappe/dist/css/report.bundle.3KSJT6MS.css` | `` | 200 | text/css | 5 |
| 89 | GET | `/assets/frappe/dist/js/libs.bundle.2C7YIMWO.js` | `` | 200 | application/javascript | 5 |
| 90 | GET | `/assets/frappe/dist/js/billing.bundle.36I6UHPJ.js` | `` | 200 | application/javascript | 5 |
| 91 | GET | `/assets/frappe/dist/js/desk.bundle.IXLOD7NR.js` | `` | 200 | application/javascript | 5 |
| 92 | GET | `/assets/frappe/dist/js/list.bundle.QEC7Z6ZA.js` | `` | 200 | application/javascript | 5 |
| 93 | GET | `/assets/frappe/dist/js/form.bundle.YPRKEMU4.js` | `` | 200 | application/javascript | 5 |
| 94 | GET | `/assets/frappe/dist/js/controls.bundle.OFSVREPW.js` | `` | 200 | application/javascript | 5 |
| 95 | GET | `/assets/frappe/dist/js/report.bundle.ZPXD3SHJ.js` | `` | 200 | application/javascript | 5 |
| 96 | GET | `/assets/frappe/dist/js/telemetry.bundle.RXBBNH3H.js` | `` | 200 | application/javascript | 5 |
| 97 | GET | `/assets/frappe/icons/lucide/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 98 | GET | `/assets/frappe/icons/timeless/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 99 | GET | `/assets/frappe/images/frappe-framework-logo.svg` | `` | 200 | image/svg+xml | 6 |
| 100 | GET | `/assets/frappe/dist/js/flow_launcher.bundle.4OJYS4AM.js` | `` | 200 | application/javascript | 5 |
| 101 | GET | `/assets/frappe/css/fonts/inter/InterVariable.woff2` | `` | 200 | font/woff2 | 6 |
| 102 | GET | `/assets/frappe/icons/espresso/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 103 | GET | `/assets/frappe/icons/desktop_icons/alphabets.svg` | `v=1796609268.0` | 200 | image/svg+xml | 5 |
| 104 | GET | `/assets/frappe/icons/module-icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 5 |
| 105 | GET | `/assets/frappe/dist/js/file_uploader.bundle.QFQKMBG2.js` | `` | 200 | application/javascript | 6 |
| 106 | GET | `/assets/frappe/sounds/email.mp3` | `` | 206 | audio/mpeg | 5 |
| 107 | GET | `/assets/frappe/sounds/submit.mp3` | `` | 206 | audio/mpeg | 5 |
| 108 | GET | `/assets/frappe/sounds/cancel.mp3` | `` | 206 | audio/mpeg | 5 |
| 109 | GET | `/assets/frappe/sounds/delete.mp3` | `` | 206 | audio/mpeg | 5 |
| 110 | GET | `/assets/frappe/sounds/click.mp3` | `` | 206 | audio/mpeg | 5 |
| 111 | GET | `/assets/frappe/sounds/error.mp3` | `` | 206 | audio/mpeg | 5 |
| 112 | GET | `/assets/frappe/sounds/alert.mp3` | `` | 206 | audio/mpeg | 5 |
| 113 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n92kqo67` | 200 | text/plain; charset=UTF-8 | 18 |
| 114 | GET | `/api/method/frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values` | `_=1796610075656` | 200 | application/json | 5 |
| 115 | GET | `/api/method/frappe.desk.form.load.getdoctype` | `doctype=KT%20Simple&with_parent=1&_=1796610075657` | 200 | application/json | 3 |
| 116 | POST | `/socket.io/` | `EIO=4&transport=polling&t=n92l8sss&sid=<REDACTED>` | 200 | text/html | 5 |
| 117 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n92l89d9&sid=<REDACTED>` | 200 | text/plain; charset=UTF-8 | 18 |
| 118 | GET | `/socket.io/` | `EIO=4&transport=websocket&sid=<REDACTED>` | 101 |  | 18 |
| 119 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n92lpuiw&sid=<REDACTED>` | 200 | text/plain; charset=UTF-8 | 18 |
| 120 | GET | `/api/method/frappe.desk.doctype.notification_log.notification_log.get_notification_logs` | `limit=20&_=1796610075658` | 200 | application/json | 7 |
| 121 | GET | `/api/method/frappe.desk.listview.get_list_settings` | `doctype=KT%20Simple&_=1796610075659` | 200 | application/json | 1 |
| 122 | GET | `/assets/frappe/dist/flow/frappe.flow.chat.island.CkOJuTbe.js` | `` | 200 | application/javascript | 5 |
| 123 | GET | `/assets/frappe/dist/flow/frappe.island.BQybrvTG.css` | `` | 200 | text/css | 5 |
| 124 | GET | `/assets/frappe/dist/js/list_filter.bundle.VJJN2OGF.js` | `` | 200 | application/javascript | 1 |
| 125 | GET | `/api/method/frappe.desk.reportview.get_list` | `fields=%5B%22name%22%2C%22filter_name%22%2C%22for_user%22%2C%22is_standard%22…` | 200 | application/json | 1 |
| 126 | QUERY | `/api/method/frappe.desk.reportview.get` | `` | 200 | application/json | 1 |
| 127 | QUERY | `/api/method/frappe.model.utils.user_settings.save` | `` | 200 | application/json | 2 |
| 128 | QUERY | `/api/method/frappe.model.utils.user_settings.save` | `` | 200 | application/json | 2 |
| 129 | GET | `/api/method/frappe.desk.reportview.get_count` | `doctype=KT%20Simple&filters=%5B%5D&fields=%5B%5D&distinct=false&limit=1001` | 200 | application/json | 1 |
| 130 | GET | `/desk/kt-simple/new` | `` | 200 | text/html; charset=utf-8 | 1 |
| 131 | GET | `/assets/frappe/dist/css/desk.bundle.GPRFI6XE.css` | `` | 200 | text/css | 5 |
| 132 | GET | `/assets/frappe/dist/css/report.bundle.3KSJT6MS.css` | `` | 200 | text/css | 5 |
| 133 | GET | `/assets/frappe/dist/js/libs.bundle.2C7YIMWO.js` | `` | 200 | application/javascript | 5 |
| 134 | GET | `/assets/frappe/dist/js/billing.bundle.36I6UHPJ.js` | `` | 200 | application/javascript | 5 |
| 135 | GET | `/assets/frappe/dist/js/desk.bundle.IXLOD7NR.js` | `` | 200 | application/javascript | 5 |
| 136 | GET | `/assets/frappe/dist/js/list.bundle.QEC7Z6ZA.js` | `` | 200 | application/javascript | 5 |
| 137 | GET | `/assets/frappe/dist/js/form.bundle.YPRKEMU4.js` | `` | 200 | application/javascript | 5 |
| 138 | GET | `/assets/frappe/dist/js/controls.bundle.OFSVREPW.js` | `` | 200 | application/javascript | 5 |
| 139 | GET | `/assets/frappe/dist/js/report.bundle.ZPXD3SHJ.js` | `` | 200 | application/javascript | 5 |
| 140 | GET | `/assets/frappe/dist/js/telemetry.bundle.RXBBNH3H.js` | `` | 200 | application/javascript | 5 |
| 141 | GET | `/assets/frappe/icons/lucide/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 142 | GET | `/assets/frappe/icons/timeless/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 143 | GET | `/assets/frappe/images/frappe-framework-logo.svg` | `` | 200 | image/svg+xml | 6 |
| 144 | GET | `/assets/frappe/dist/js/flow_launcher.bundle.4OJYS4AM.js` | `` | 200 | application/javascript | 5 |
| 145 | GET | `/assets/frappe/css/fonts/inter/InterVariable.woff2` | `` | 200 | font/woff2 | 6 |
| 146 | GET | `/assets/frappe/icons/espresso/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 147 | GET | `/assets/frappe/icons/desktop_icons/alphabets.svg` | `v=1796609268.0` | 200 | image/svg+xml | 5 |
| 148 | GET | `/assets/frappe/icons/module-icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 5 |
| 149 | GET | `/assets/frappe/dist/js/file_uploader.bundle.QFQKMBG2.js` | `` | 200 | application/javascript | 6 |
| 150 | GET | `/assets/frappe/sounds/email.mp3` | `` | 206 | audio/mpeg | 5 |
| 151 | GET | `/assets/frappe/sounds/submit.mp3` | `` | 206 | audio/mpeg | 5 |
| 152 | GET | `/assets/frappe/sounds/cancel.mp3` | `` | 206 | audio/mpeg | 5 |
| 153 | GET | `/assets/frappe/sounds/delete.mp3` | `` | 206 | audio/mpeg | 5 |
| 154 | GET | `/assets/frappe/sounds/click.mp3` | `` | 206 | audio/mpeg | 5 |
| 155 | GET | `/assets/frappe/sounds/error.mp3` | `` | 206 | audio/mpeg | 5 |
| 156 | GET | `/assets/frappe/sounds/alert.mp3` | `` | 206 | audio/mpeg | 5 |
| 157 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n93eo4j3` | 200 | text/plain; charset=UTF-8 | 18 |
| 158 | GET | `/api/method/frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values` | `_=1796610076748` | 200 | application/json | 5 |
| 159 | GET | `/api/method/frappe.desk.form.load.getdoctype` | `doctype=KT%20Simple&with_parent=1&_=1796610076749` | 200 | application/json | 3 |
| 160 | POST | `/socket.io/` | `EIO=4&transport=polling&t=n93fgkjw&sid=<REDACTED>` | 200 | text/html | 5 |
| 161 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n93fg9fh&sid=<REDACTED>` | 200 | text/plain; charset=UTF-8 | 18 |
| 162 | GET | `/socket.io/` | `EIO=4&transport=websocket&sid=<REDACTED>` | 101 |  | 18 |
| 163 | GET | `/api/method/frappe.desk.form.load.getdoc` | `doctype=KT%20Simple&name=new&_=1796610076750` | 200 | application/json | 2 |
| 164 | GET | `/api/method/frappe.desk.doctype.notification_log.notification_log.get_notification_logs` | `limit=20&_=1796610076751` | 200 | application/json | 7 |
| 165 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n93g8cai&sid=<REDACTED>` | 200 | text/plain; charset=UTF-8 | 18 |
| 166 | GET | `/assets/frappe/css/fonts/inter/InterVariable-Italic.woff2` | `` | 200 | font/woff2 | 2 |
| 167 | GET | `/assets/frappe/dist/flow/frappe.flow.chat.island.CkOJuTbe.js` | `` | 200 | application/javascript | 5 |
| 168 | GET | `/assets/frappe/dist/flow/frappe.island.BQybrvTG.css` | `` | 200 | text/css | 5 |
| 169 | POST | `/api/method/frappe.desk.form.save.savedocs` | `` | 200 | application/json | 1 |
| 170 | GET | `/desk/karat-fixtures/kt-simple/s9agrku9m2` | `` | 200 | text/html; charset=utf-8 | 1 |
| 171 | GET | `/assets/frappe/dist/css/desk.bundle.GPRFI6XE.css` | `` | 200 | text/css | 5 |
| 172 | GET | `/assets/frappe/dist/css/report.bundle.3KSJT6MS.css` | `` | 200 | text/css | 5 |
| 173 | GET | `/assets/frappe/dist/js/libs.bundle.2C7YIMWO.js` | `` | 200 | application/javascript | 5 |
| 174 | GET | `/assets/frappe/dist/js/billing.bundle.36I6UHPJ.js` | `` | 200 | application/javascript | 5 |
| 175 | GET | `/assets/frappe/dist/js/desk.bundle.IXLOD7NR.js` | `` | 200 | application/javascript | 5 |
| 176 | GET | `/assets/frappe/dist/js/list.bundle.QEC7Z6ZA.js` | `` | 200 | application/javascript | 5 |
| 177 | GET | `/assets/frappe/dist/js/form.bundle.YPRKEMU4.js` | `` | 200 | application/javascript | 5 |
| 178 | GET | `/assets/frappe/dist/js/controls.bundle.OFSVREPW.js` | `` | 200 | application/javascript | 5 |
| 179 | GET | `/assets/frappe/dist/js/report.bundle.ZPXD3SHJ.js` | `` | 200 | application/javascript | 5 |
| 180 | GET | `/assets/frappe/dist/js/telemetry.bundle.RXBBNH3H.js` | `` | 200 | application/javascript | 5 |
| 181 | GET | `/assets/frappe/icons/lucide/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 182 | GET | `/assets/frappe/icons/timeless/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 183 | GET | `/assets/frappe/images/frappe-framework-logo.svg` | `` | 200 | image/svg+xml | 6 |
| 184 | GET | `/assets/frappe/dist/js/flow_launcher.bundle.4OJYS4AM.js` | `` | 200 | application/javascript | 5 |
| 185 | GET | `/assets/frappe/css/fonts/inter/InterVariable.woff2` | `` | 200 | font/woff2 | 6 |
| 186 | GET | `/assets/frappe/css/fonts/inter/InterVariable-Italic.woff2` | `` | 200 | font/woff2 | 2 |
| 187 | GET | `/assets/frappe/icons/espresso/icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 6 |
| 188 | GET | `/assets/frappe/icons/desktop_icons/alphabets.svg` | `v=1796609268.0` | 200 | image/svg+xml | 5 |
| 189 | GET | `/assets/frappe/icons/module-icons.svg` | `v=1796609268.0` | 200 | image/svg+xml | 5 |
| 190 | GET | `/assets/frappe/dist/js/file_uploader.bundle.QFQKMBG2.js` | `` | 200 | application/javascript | 6 |
| 191 | GET | `/assets/frappe/sounds/email.mp3` | `` | 206 | audio/mpeg | 5 |
| 192 | GET | `/assets/frappe/sounds/submit.mp3` | `` | 206 | audio/mpeg | 5 |
| 193 | GET | `/assets/frappe/sounds/cancel.mp3` | `` | 206 | audio/mpeg | 5 |
| 194 | GET | `/assets/frappe/sounds/delete.mp3` | `` | 206 | audio/mpeg | 5 |
| 195 | GET | `/assets/frappe/sounds/click.mp3` | `` | 206 | audio/mpeg | 5 |
| 196 | GET | `/assets/frappe/sounds/error.mp3` | `` | 206 | audio/mpeg | 5 |
| 197 | GET | `/assets/frappe/sounds/alert.mp3` | `` | 206 | audio/mpeg | 5 |
| 198 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n94l58us` | 200 | text/plain; charset=UTF-8 | 18 |
| 199 | GET | `/api/method/frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values` | `_=1796610078257` | 200 | application/json | 5 |
| 200 | GET | `/api/method/frappe.desk.form.load.getdoctype` | `doctype=KT%20Simple&with_parent=1&_=1796610078258` | 200 | application/json | 3 |
| 201 | POST | `/socket.io/` | `EIO=4&transport=polling&t=n94lmleu&sid=<REDACTED>` | 200 | text/html | 5 |
| 202 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n94lnmrk&sid=<REDACTED>` | 200 | text/plain; charset=UTF-8 | 18 |
| 203 | GET | `/socket.io/` | `EIO=4&transport=websocket&sid=<REDACTED>` | 101 |  | 18 |
| 204 | GET | `/socket.io/` | `EIO=4&transport=polling&t=n94m4sx9&sid=<REDACTED>` | 200 | text/plain; charset=UTF-8 | 18 |
| 205 | GET | `/api/method/frappe.desk.form.load.getdoc` | `doctype=KT%20Simple&name=s9agrku9m2&_=1796610078259` | 200 | application/json | 2 |
| 206 | GET | `/api/method/frappe.desk.doctype.notification_log.notification_log.get_notification_logs` | `limit=20&_=1796610078260` | 200 | application/json | 7 |
| 207 | GET | `/assets/frappe/dist/flow/frappe.flow.chat.island.CkOJuTbe.js` | `` | 200 | application/javascript | 5 |
| 208 | GET | `/assets/frappe/dist/flow/frappe.island.BQybrvTG.css` | `` | 200 | text/css | 5 |

## Endpoint backend

### 1. GET `/login`

Header request:

- `Accept: text/html,application/xhtml+xml,application/xml;q=0.9,image/jxl,image/avif,image/webp,image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.7`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: text/html; charset=utf-8`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:12 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`
- `Set-Cookie: system_user=no; Path=/; SameSite=Lax`
- `Set-Cookie: full_name=Guest; Path=/; SameSite=Lax`
- `Set-Cookie: user_id=Guest; Path=/; SameSite=Lax`
- `Set-Cookie: user_lang=en; Path=/; SameSite=Lax`

```

<!DOCTYPE html>
<!-- Built on Frappe. https://frappeframework.com/ -->
<html lang="en" dir="ltr">
<head>
	<meta charset="utf-8">
	<meta name="viewport" content="width=device-width, initial-scale=1, shrink-to-fit=no">
	<meta name="generator" content="frappe">

	
		<meta name="title" content="Login"><meta name="language" content="en"><meta property="og:type"  content="article"><meta property="og:title"  content="Login"><meta name="twitter:title" content="Login"><meta name="twitter:card" content="summary">
	

	<title>Login</title>

	
	<link
		rel="shortcut icon"
		href="/assets/frappe/images/frappe-favicon.svg"
		type="image/x-icon"
	>
	<link type="text/css" rel="stylesheet" href="/assets/frappe/dist/css/website.bundle.KMSTKB73.css">
<link type="text/css" rel="stylesheet" href="/assets/frappe/dist/css/login.bundle.VI46WCZ6.css">

		

	<script>
		window.frappe = {};
		window._version_number = "1796609268.0";
		frappe.ready_events = [];
		frappe.ready = function(fn) {
			frappe.ready_events.push(fn);
		}
		window.dev_server = 0;
		window.socketio_port = 9000;
		window.show_language_picker = false;
	</script>
</head>
<body frappe-session-status="logged-out" data-path="login" class="">

		












<div id="page-login" data-path="login">
	
<div class="page-content-wrapper">
	<!-- breadcrumbs -->
	<div class="page-breadcrumbs">
		
			
		
	</div>

	
	<main class="container">
		<div class="page-header-wrapper">
			<div class="page-header">
				
			</div>

			
		</div>

		<div class="page_content">

<!-- login.html -->
<div>
	<noscript>
		<div class="text-center my-5">
			<h4>Javascript is disabled on your browser</h4>
			<p class="text-muted">
				You need to enable JavaScript for your app to work.<br>To enable it follow the instructions in the following link: <a href='https://enable-javascript.com/'>enable-javascript.com</a></p>
		</div>
	</noscript>
	<section class='for-login'>
		<div class="login-content page-card flex flex-col gap-5">
			
<div class="page-card-head flex flex-col items-start gap-4 text-left">
	<img class="app-logo" src="/assets/frappe/images/frappe-framework-logo.svg">
	<div class="page-card-head-text flex flex-col gap-1.5 w-full">
		
		<h4 class="text-3xl-bold text-ink-gray-9 w-full mt-0 mb-0">Sign In</h4>
		
		
		<p class="page-card-subtitle text-p-base text-ink-gray-6 mb-0">Welcome! Please sign in to continue.</p>
		
	</div>
</div>

			<form class="form-signin form-login flex flex-col gap-8" role="form" novalidate>
				
<div class="page-card-body flex flex-col gap-4">
	<div class="login-error-banner es-alert hidden" role="alert" data-theme="red">
	<svg fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
		<use href="#icon-circle-x-solid"></use>
	</svg>
	<span class="es-alert__title"></span>
</div>
	<div class="form-group flex flex-col items-start gap-1.5 mb-0">
		<label class="text-base text-ink-gray-5 w-full mb-0" for="login_email">Email</label>
		<div class="em
… (31128 karakter dipotong)
```

### 2. GET `/website_script.js`

Header request:

- `Accept: */*`

Response 200:

- `Cache-Control: public,max-age=300,stale-while-revalidate=10800`
- `Content-Type: text/javascript; charset=utf-8`

```
// website_script.js





```

### 3. POST `/api/method/login`

Header request:

- `Accept: application/json, text/javascript, */*; q=0.01`
- `Content-Type: application/x-www-form-urlencoded; charset=UTF-8`
- `X-Frappe-CSRF-Token: <REDACTED>`

Body request:

```
cmd=login&usr=Administrator&pwd=<REDACTED>
```

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: application/json`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:13 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`
- `Set-Cookie: system_user=yes; Path=/; SameSite=Lax`
- `Set-Cookie: full_name=Administrator; Path=/; SameSite=Lax`
- `Set-Cookie: user_id=Administrator; Path=/; SameSite=Lax`

### 4. GET `/desk`

Header request:

- `Accept: text/html,application/xhtml+xml,application/xml;q=0.9,image/jxl,image/avif,image/webp,image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.7`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: text/html; charset=utf-8`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:13 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
<!DOCTYPE html>
<html data-theme-mode="light" data-theme="light" dir=ltr lang="en">
	<head>
		<meta charset="UTF-8">
		<!-- Chrome, Firefox OS and Opera -->
		<meta name="theme-color" content="#0089FF">
		<!-- Windows Phone -->
		<meta name="msapplication-navbutton-color" content="#0089FF">
		<!-- iOS Safari -->
		<meta name="apple-mobile-web-app-status-bar-style" content="#0089FF">
		<meta content="text/html;charset=utf-8" http-equiv="Content-Type">
		<meta content="utf-8" http-equiv="encoding">
		<meta name="author" content="">
		<meta name="viewport" content="width=device-width, initial-scale=1.0,
			maximum-scale=1.0, minimum-scale=1.0, user-scalable=no, minimal-ui, viewport-fit=cover">
		<meta name="apple-mobile-web-app-capable" content="yes">
		<meta name="apple-mobile-web-app-status-bar-style" content="white">
		<meta name="mobile-web-app-capable" content="yes">
		<title>Frappe</title>
		
		<link rel="shortcut icon"
			href="/assets/frappe/images/frappe-favicon.svg" type="image/x-icon">
		<link rel="icon"
			href="/assets/frappe/images/frappe-favicon.svg" type="image/x-icon">
		<link type="text/css" rel="stylesheet" href="/assets/frappe/dist/css/desk.bundle.GPRFI6XE.css"><link type="text/css" rel="stylesheet" href="/assets/frappe/dist/css/report.bundle.3KSJT6MS.css">
	</head>
	<body>
		<div class="centered splash">
	<img src="/assets/frappe/images/frappe-framework-logo.svg"
		style="width: auto; max-width: 200px;">
</div>
		<div class="main-section">
			<header></header>
			<div id="body"></div>
			<footer></footer>
		</div>
		<div id="all-symbols" style="display:none"></div>
		<div id="build-events-overlay"></div>

		<script type="text/javascript">
			window._version_number = "1796609268.0";
			// browser support
			window.app = true;
			window.dev_server = 0;

			if (!window.frappe) window.frappe = {};

			frappe.boot = {"user":{"creation":"2026-12-07 07:49:40.488057","desk_theme":"Light","code_editor_type":"vscode","document_follow_notify":0,"email":"admin@example.com","email_signature":null,"first_name":"Administrator","language":null,"last_name":null,"mute_sounds":0,"show_absolute_datetime_in_timeline":0,"send_me_a_copy":0,"send_read_receipt":0,"user_type":"System User","onboarding_status":{},"default_workspace":null,"name":"Administrator","roles":["KT User","Flow User","Studio User","Maintenance User","Maintenance Manager","Sales Master Manager","Purchase Manager","Purchase Master Manager","Accounts User","Purchase User","Sales User","Newsletter Manager","Marketing Manager","Knowledge Base Contributor","Knowledge Base Editor","Prepared Report User","Inbox User","Sales Manager","Accounts Manager","Translator","Script Manager","Report Manager","Workspace Manager","Dashboard Manager","Website Manager","Desk User","All","System Manager","Guest","Administrator"],"defaults":{"app_name":"Frappe","enable_onboarding":"0","setup_complete":"0","disable_document_sharing":"0","time_format":"HH:mm:ss","use_number_format_from_currency":"0","first_d
… (165081 karakter dipotong)
```

### 5. GET `/api/method/frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values`

Query:

```json
{
 "_": "1796610073854"
}
```

Header request:

- `Accept: application/json`
- `X-Frappe-CSRF-Token: <REDACTED>`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: application/json`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:14 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
{"message":"[]"}
```

### 6. GET `/api/method/frappe.desk.desk_page.getpage`

Query:

```json
{
 "name": "desktop",
 "_": "1796610073855"
}
```

Header request:

- `Accept: application/json`
- `X-Frappe-CSRF-Token: <REDACTED>`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: application/json`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:14 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
{"docs":[{"name":"desktop","owner":"Administrator","creation":"2025-08-18 16:17:07.259326","modified":"2026-06-17 12:56:17.129975","modified_by":"Administrator","docstatus":0,"idx":0,"system_page":1,"shared_page":0,"page_name":"desktop","title":"Desktop","type":null,"island":null,"icon":"","module":"Desk","restrict_to_domain":null,"standard":"Yes","doctype":"Page","roles":[{"name":"r4npld8qs7","owner":"Administrator","creation":"2025-08-18 16:17:07.259326","modified":"2026-12-07 07:49:20.737726","modified_by":"Administrator","docstatus":0,"idx":1,"role":"All","parent":"desktop","parentfield":"roles","parenttype":"Page","doctype":"Has Role"}],"script":"frappe.templates[\"desktop\"] = ' <div class=\"desktop-wrapper\"> <header class=\"desktop-navbar navbar-expand navbar-container\" role=\"navigation\"> <div class=\"navbar-home\"> <img id=\"brand-logo\" src=\"/assets/frappe/images/frappe-framework-logo.svg\" alt=\"App Logo\" > </div> <p class=\"desktop-navbar-title\">Desktop</p> <div class=\"search-widget-wrapper input-group search-bar\"> <button id=\"search-widget-button\" class=\"btn-reset search-widget-button\" title=\"Search\"> <span class=\"search-widget-icon\"> <svg class=\"icon icon-sm\"> <use href=\"#icon-search\"></use> </svg> Search </span> <span class=\"search-widget-shortcut\"> </span> </button> </div> <div class=\"flex\" style=\"gap:16px; align-items: center;\"> <button class=\"btn-reset nav-link text-muted desktop-cloud-settings hidden\" title=\"Cloud settings\" aria-label=\"Cloud settings\" > <svg class=\"icon icon-md\"> <use href=\"#icon-cloud\"></use> </svg> </button>  <div class=\"desktop-notifications\"> <button class=\"btn-reset nav-link text-muted desktop-notification-icon\" aria-label=\"Notifications\"> <svg class=\"icon icon-md\" aria-hidden=\"true\" > <use href=\"#icon-bell\"></use> </svg> <span class=\"notification-count hidden\" aria-live=\"polite\"></span> </button> </div> <div class=\"desktop-avatar\"> </div> </div> </header> <div class=\"desktop-container\"> </div> <div class=\"edit-mode-buttons\"> <button class=\"discard btn btn-default ellipsis\"> Discard </button> <button class=\"save btn btn-primary ellipsis\"> Save </button> </div> </div>';\nfrappe.templates[\"desktop_icons\"] = ' <div class=\"desktop-wrapper\"> <header class=\"desktop-navbar navbar navbar-expand navbar-container\" role=\"navigation\"> <div class=\"navbar-home\"> <img id=\"brand-logo\" src=\"/assets/frappe/images/frappe-framework-logo.svg\" alt=\"App Logo\" > </div> <div class=\"desktop-search-wrapper input-group search-bar\"> <button id=\"desktop-navbar-modal-search\" class=\"btn-reset flex justify-between desktop-navbar-modal-search\" title=\"Search\" > <span class=\"desktop-search-icon\"> <svg class=\"icon icon-sm\"><use href=\"#icon-search\"></use></svg> Search </span> <span class=\"desktop-keyboard-shortcut\"> </span> </button> </div> <div class=\"flex\" style=\"gap:16px; align-items: center;\">  <div class=\"desktop-notifications\"> <button cla
… (30936 karakter dipotong)
```

### 7. GET `/api/method/frappe.desk.doctype.notification_log.notification_log.get_notification_logs`

Query:

```json
{
 "limit": "20",
 "_": "1796610073856"
}
```

Header request:

- `Accept: application/json`
- `X-Frappe-CSRF-Token: <REDACTED>`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: application/json`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:14 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
{"message":{"notification_logs":[],"user_info":{}}}
```

### 8. GET `/desk/kt-simple`

Header request:

- `Accept: text/html,application/xhtml+xml,application/xml;q=0.9,image/jxl,image/avif,image/webp,image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.7`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: text/html; charset=utf-8`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:15 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
<!DOCTYPE html>
<html data-theme-mode="light" data-theme="light" dir=ltr lang="en">
	<head>
		<meta charset="UTF-8">
		<!-- Chrome, Firefox OS and Opera -->
		<meta name="theme-color" content="#0089FF">
		<!-- Windows Phone -->
		<meta name="msapplication-navbutton-color" content="#0089FF">
		<!-- iOS Safari -->
		<meta name="apple-mobile-web-app-status-bar-style" content="#0089FF">
		<meta content="text/html;charset=utf-8" http-equiv="Content-Type">
		<meta content="utf-8" http-equiv="encoding">
		<meta name="author" content="">
		<meta name="viewport" content="width=device-width, initial-scale=1.0,
			maximum-scale=1.0, minimum-scale=1.0, user-scalable=no, minimal-ui, viewport-fit=cover">
		<meta name="apple-mobile-web-app-capable" content="yes">
		<meta name="apple-mobile-web-app-status-bar-style" content="white">
		<meta name="mobile-web-app-capable" content="yes">
		<title>Frappe</title>
		
		<link rel="shortcut icon"
			href="/assets/frappe/images/frappe-favicon.svg" type="image/x-icon">
		<link rel="icon"
			href="/assets/frappe/images/frappe-favicon.svg" type="image/x-icon">
		<link type="text/css" rel="stylesheet" href="/assets/frappe/dist/css/desk.bundle.GPRFI6XE.css"><link type="text/css" rel="stylesheet" href="/assets/frappe/dist/css/report.bundle.3KSJT6MS.css">
	</head>
	<body>
		<div class="centered splash">
	<img src="/assets/frappe/images/frappe-framework-logo.svg"
		style="width: auto; max-width: 200px;">
</div>
		<div class="main-section">
			<header></header>
			<div id="body"></div>
			<footer></footer>
		</div>
		<div id="all-symbols" style="display:none"></div>
		<div id="build-events-overlay"></div>

		<script type="text/javascript">
			window._version_number = "1796609268.0";
			// browser support
			window.app = true;
			window.dev_server = 0;

			if (!window.frappe) window.frappe = {};

			frappe.boot = {"user":{"creation":"2026-12-07 07:49:40.488057","desk_theme":"Light","code_editor_type":"vscode","document_follow_notify":0,"email":"admin@example.com","email_signature":null,"first_name":"Administrator","language":null,"last_name":null,"mute_sounds":0,"show_absolute_datetime_in_timeline":0,"send_me_a_copy":0,"send_read_receipt":0,"user_type":"System User","onboarding_status":{},"default_workspace":null,"name":"Administrator","roles":["KT User","Flow User","Studio User","Maintenance User","Maintenance Manager","Sales Master Manager","Purchase Manager","Purchase Master Manager","Accounts User","Purchase User","Sales User","Newsletter Manager","Marketing Manager","Knowledge Base Contributor","Knowledge Base Editor","Prepared Report User","Inbox User","Sales Manager","Accounts Manager","Translator","Script Manager","Report Manager","Workspace Manager","Dashboard Manager","Website Manager","Desk User","All","System Manager","Guest","Administrator"],"defaults":{"app_name":"Frappe","enable_onboarding":"0","setup_complete":"0","disable_document_sharing":"0","time_format":"HH:mm:ss","use_number_format_from_currency":"0","first_d
… (165096 karakter dipotong)
```

### 9. GET `/api/method/frappe.desk.form.load.getdoctype`

Query:

```json
{
 "doctype": "KT Simple",
 "with_parent": "1",
 "_": "1796610075657"
}
```

Header request:

- `Accept: application/json`
- `X-Frappe-CSRF-Token: <REDACTED>`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: application/json`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:15 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
{"docs":[{"doctype":"DocType","name":"KT Simple","creation":"2026-12-07 00:00:00","modified":"2026-12-07 00:00:00","modified_by":"Administrator","owner":"Administrator","docstatus":0,"idx":0,"search_fields":"title,status","issingle":0,"is_virtual":0,"is_tree":0,"istable":0,"editable_grid":0,"track_changes":1,"module":"Karat Fixtures","autoname":"hash","naming_rule":"Random","title_field":"title","sort_field":"creation","sort_order":"DESC","read_only":0,"in_create":0,"allow_copy":0,"allow_rename":0,"allow_import":0,"hide_toolbar":0,"track_seen":0,"max_attachments":0,"engine":"InnoDB","is_submittable":0,"show_name_in_global_search":0,"custom":0,"beta":0,"has_web_view":0,"allow_guest_to_view":0,"email_append_to":0,"show_title_field_in_link":0,"migration_hash":"b0fc339d3747749f23dfc495d7f092b4","translated_doctype":0,"protect_attached_files":0,"is_calendar_and_gantt":0,"quick_entry":0,"grid_page_length":0,"rows_threshold_for_grid_search":0,"allow_bulk_edit":0,"track_views":0,"deprecated":0,"queue_in_background":0,"allow_events_in_timeline":0,"allow_auto_repeat":0,"make_attachments_public":0,"enable_upload_first_workflow":0,"link_display_mode":"Search","show_image_in_link":0,"force_re_route_to_default_view":0,"show_preview_popup":0,"index_web_pages_for_search":0,"row_format":"Dynamic","fields":[{"doctype":"DocField","name":"rd288apio2","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":1,"fieldname":"title","label":"Title","fieldtype":"Data","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":1,"bold":0,"in_global_search":0,"collapsible":0,"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":0,"ignore_user_permissions":0,"columns":0,"in_list_view":1,"fetch_if_empty":0,"in_filter":0,"remember_last_selected_value":0,"ignore_xss_filter":0,"print_hide_if_no_value":0,"allow_bulk_edit":0,"in_standard_filter":1,"in_preview":0,"read_only":0,"length":0,"translatable":0,"hide_border":0,"hide_days":0,"hide_seconds":0,"non_negative":0,"is_virtual":0,"not_nullable":0,"mask":0,"sort_options":0,"show_on_timeline":0,"in_import_template":0,"sticky":0,"make_attachment_public":0,"show_description_on_click":0},{"doctype":"DocField","name":"rd2qjuijg3","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":2,"fieldname":"qty","label":"Qty","fieldtype":"Int","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":0,"bold":0,"in_global_search":0,"collapsible":0,"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":0,"ignore_user_permissions":0,"columns":0,"in_list_
… (11713 karakter dipotong)
```

### 10. GET `/api/method/frappe.desk.listview.get_list_settings`

Query:

```json
{
 "doctype": "KT Simple",
 "_": "1796610075659"
}
```

Header request:

- `Accept: application/json`
- `X-Frappe-CSRF-Token: <REDACTED>`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: application/json`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:15 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
{}
```

### 11. GET `/api/method/frappe.desk.reportview.get_list`

Query:

```json
{
 "fields": "[\"name\",\"filter_name\",\"for_user\",\"is_standard\",\"filters\",\"columns\",\"sort_field\",\"sort_order\",\"route_signature\"]",
 "filters": "{\"reference_doctype\":\"KT Simple\"}",
 "or_filters": "[[\"for_user\",\"=\",\"Administrator\"],[\"for_user\",\"=\",\"\"]]",
 "order_by": "is_standard desc, layout_order asc, filter_name asc",
 "limit": "200",
 "doctype": "List Filter",
 "_": "1796610075660"
}
```

Header request:

- `Accept: application/json`
- `X-Frappe-CSRF-Token: <REDACTED>`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: application/json`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:15 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
{"message":[]}
```

### 12. QUERY `/api/method/frappe.desk.reportview.get`

Header request:

- `Accept: application/json`
- `Content-Type: application/x-www-form-urlencoded; charset=UTF-8`
- `X-Frappe-CSRF-Token: <REDACTED>`

Body request:

```
doctype=KT+Simple&fields=%5B%22%60tabKT+Simple%60.%60name%60%22%2C%22%60tabKT+Simple%60.%60owner%60%22%2C%22%60tabKT+Simple%60.%60creation%60%22%2C%22%60tabKT+Simple%60.%60modified%60%22%2C%22%60tabKT+Simple%60.%60modified_by%60%22%2C%22%60tabKT+Simple%60.%60_user_tags%60%22%2C%22%60tabKT+Simple%60.%60_assign%60%22%2C%22%60tabKT+Simple%60.%60_liked_by%60%22%2C%22%60tabKT+Simple%60.%60docstatus%60%22%2C%22%60tabKT+Simple%60.%60idx%60%22%2C%22%60tabKT+Simple%60.%60title%60%22%2C%22%60tabKT+Simple%60.%60qty%60%22%2C%22%60tabKT+Simple%60.%60rate%60%22%2C%22%60tabKT+Simple%60.%60status%60%22%5D&filters=%5B%5D&order_by=%60tabKT+Simple%60.%60creation%60+desc&start=0&page_length=20&view=List&group_by=&with_comment_count=1
```

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: application/json`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:15 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
{"message":{"keys":["name","owner","creation","modified","modified_by","_user_tags","_assign","_liked_by","docstatus","idx","title","qty","rate","status","_comment_count"],"values":[["kt-simple-seed-3","Administrator","2026-12-07 07:49:49.085406","2026-12-07 07:49:49.085406","Administrator",null,null,null,0,0,"Gamma",3,3000.5,"Open",0],["kt-simple-seed-2","Administrator","2026-12-07 07:49:49.083719","2026-12-07 07:49:49.083719","Administrator",null,null,null,0,0,"Beta",2,2000.5,"Open",0],["kt-simple-seed-1","Administrator","2026-12-07 07:49:49.081963","2026-12-07 07:49:49.081963","Administrator",null,null,null,0,0,"Alpha",1,1000.5,"Open",0]],"user_info":{}}}
```

### 13. QUERY `/api/method/frappe.model.utils.user_settings.save`

Header request:

- `Accept: application/json`
- `Content-Type: application/x-www-form-urlencoded; charset=UTF-8`
- `X-Frappe-CSRF-Token: <REDACTED>`

Body request:

```
doctype=KT+Simple&user_settings=%7B%22updated_on%22%3A%22Mon+Dec+07+2026+09%3A21%3A15+GMT%2B0700%22%2C%22last_view%22%3A%22List%22%7D
```

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: application/json`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:15 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
{"message":{"updated_on":"Mon Dec 07 2026 09:21:15 GMT+0700","last_view":"List"}}
```

### 14. GET `/api/method/frappe.desk.reportview.get_count`

Query:

```json
{
 "doctype": "KT Simple",
 "filters": "[]",
 "fields": "[]",
 "distinct": "false",
 "limit": "1001"
}
```

Header request:

- `Accept: application/json`
- `X-Frappe-CSRF-Token: <REDACTED>`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: application/json`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:16 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
{"message":3}
```

### 15. GET `/desk/kt-simple/new`

Header request:

- `Accept: text/html,application/xhtml+xml,application/xml;q=0.9,image/jxl,image/avif,image/webp,image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.7`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: text/html; charset=utf-8`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:16 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
<!DOCTYPE html>
<html data-theme-mode="light" data-theme="light" dir=ltr lang="en">
	<head>
		<meta charset="UTF-8">
		<!-- Chrome, Firefox OS and Opera -->
		<meta name="theme-color" content="#0089FF">
		<!-- Windows Phone -->
		<meta name="msapplication-navbutton-color" content="#0089FF">
		<!-- iOS Safari -->
		<meta name="apple-mobile-web-app-status-bar-style" content="#0089FF">
		<meta content="text/html;charset=utf-8" http-equiv="Content-Type">
		<meta content="utf-8" http-equiv="encoding">
		<meta name="author" content="">
		<meta name="viewport" content="width=device-width, initial-scale=1.0,
			maximum-scale=1.0, minimum-scale=1.0, user-scalable=no, minimal-ui, viewport-fit=cover">
		<meta name="apple-mobile-web-app-capable" content="yes">
		<meta name="apple-mobile-web-app-status-bar-style" content="white">
		<meta name="mobile-web-app-capable" content="yes">
		<title>Frappe</title>
		
		<link rel="shortcut icon"
			href="/assets/frappe/images/frappe-favicon.svg" type="image/x-icon">
		<link rel="icon"
			href="/assets/frappe/images/frappe-favicon.svg" type="image/x-icon">
		<link type="text/css" rel="stylesheet" href="/assets/frappe/dist/css/desk.bundle.GPRFI6XE.css"><link type="text/css" rel="stylesheet" href="/assets/frappe/dist/css/report.bundle.3KSJT6MS.css">
	</head>
	<body>
		<div class="centered splash">
	<img src="/assets/frappe/images/frappe-framework-logo.svg"
		style="width: auto; max-width: 200px;">
</div>
		<div class="main-section">
			<header></header>
			<div id="body"></div>
			<footer></footer>
		</div>
		<div id="all-symbols" style="display:none"></div>
		<div id="build-events-overlay"></div>

		<script type="text/javascript">
			window._version_number = "1796609268.0";
			// browser support
			window.app = true;
			window.dev_server = 0;

			if (!window.frappe) window.frappe = {};

			frappe.boot = {"user":{"creation":"2026-12-07 07:49:40.488057","desk_theme":"Light","code_editor_type":"vscode","document_follow_notify":0,"email":"admin@example.com","email_signature":null,"first_name":"Administrator","language":null,"last_name":null,"mute_sounds":0,"show_absolute_datetime_in_timeline":0,"send_me_a_copy":0,"send_read_receipt":0,"user_type":"System User","onboarding_status":{},"default_workspace":null,"name":"Administrator","roles":["KT User","Flow User","Studio User","Maintenance User","Maintenance Manager","Sales Master Manager","Purchase Manager","Purchase Master Manager","Accounts User","Purchase User","Sales User","Newsletter Manager","Marketing Manager","Knowledge Base Contributor","Knowledge Base Editor","Prepared Report User","Inbox User","Sales Manager","Accounts Manager","Translator","Script Manager","Report Manager","Workspace Manager","Dashboard Manager","Website Manager","Desk User","All","System Manager","Guest","Administrator"],"defaults":{"app_name":"Frappe","enable_onboarding":"0","setup_complete":"0","disable_document_sharing":"0","time_format":"HH:mm:ss","use_number_format_from_currency":"0","first_d
… (165096 karakter dipotong)
```

### 16. GET `/api/method/frappe.desk.form.load.getdoc`

Query:

```json
{
 "doctype": "KT Simple",
 "name": "new",
 "_": "1796610076750"
}
```

Header request:

- `Accept: application/json`
- `X-Frappe-CSRF-Token: <REDACTED>`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: application/json`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:16 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
{"message":[]}
```

### 17. POST `/api/method/frappe.desk.form.save.savedocs`

Header request:

- `Accept: application/json`
- `Content-Type: application/x-www-form-urlencoded; charset=UTF-8`
- `X-Frappe-CSRF-Token: <REDACTED>`

Body request:

```
doc=%7B%22docstatus%22%3A0%2C%22doctype%22%3A%22KT+Simple%22%2C%22name%22%3A%22new-kt-simple-gkrgakyqkt%22%2C%22__islocal%22%3A1%2C%22__unsaved%22%3A1%2C%22owner%22%3A%22Administrator%22%2C%22status%22%3A%22Open%22%2C%22title%22%3A%22HAR%22%7D&action=Save
```

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: application/json`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:18 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
{"docs":[{"name":"s9agrku9m2","owner":"Administrator","creation":"2026-12-07 09:21:17.806001","modified":"2026-12-07 09:21:17.806001","modified_by":"Administrator","docstatus":0,"idx":0,"title":"HAR","qty":0,"rate":0.0,"amount":0.0,"status":"Open","posting_date":null,"user":null,"notes":null,"secret_note":null,"doctype":"KT Simple","localname":"new-kt-simple-gkrgakyqkt"}],"docinfo":{"user_info":{"Administrator":{"fullname":"Administrator","image":null,"name":"Administrator","email":"admin@example.com","time_zone":"Asia/Jakarta"}},"comments":[],"share_logs":[],"assignment_logs":[],"attachment_logs":[],"info_logs":[],"like_logs":[],"workflow_logs":[],"doctype":"KT Simple","name":"s9agrku9m2","attachments":[],"communications":[],"automated_messages":[],"versions":[],"assignments":[],"permissions":{"select":1,"read":1,"write":1,"create":1,"delete":1,"submit":0,"cancel":1,"amend":1,"print":1,"email":1,"report":1,"import":0,"export":1,"share":1},"shared":[],"views":[],"additional_timeline_content":[],"milestones":[],"is_document_followed":null,"tags":"","document_email":null},"_server_messages":"[\"{\\\"message\\\":\\\"Saved\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"green\\\",\\\"alert\\\":1}\"]"}
```

### 18. GET `/desk/karat-fixtures/kt-simple/s9agrku9m2`

Header request:

- `Accept: text/html,application/xhtml+xml,application/xml;q=0.9,image/jxl,image/avif,image/webp,image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.7`

Response 200:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
- `Content-Type: text/html; charset=utf-8`
- `Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 04:21:18 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`

```
<!DOCTYPE html>
<html data-theme-mode="light" data-theme="light" dir=ltr lang="en">
	<head>
		<meta charset="UTF-8">
		<!-- Chrome, Firefox OS and Opera -->
		<meta name="theme-color" content="#0089FF">
		<!-- Windows Phone -->
		<meta name="msapplication-navbutton-color" content="#0089FF">
		<!-- iOS Safari -->
		<meta name="apple-mobile-web-app-status-bar-style" content="#0089FF">
		<meta content="text/html;charset=utf-8" http-equiv="Content-Type">
		<meta content="utf-8" http-equiv="encoding">
		<meta name="author" content="">
		<meta name="viewport" content="width=device-width, initial-scale=1.0,
			maximum-scale=1.0, minimum-scale=1.0, user-scalable=no, minimal-ui, viewport-fit=cover">
		<meta name="apple-mobile-web-app-capable" content="yes">
		<meta name="apple-mobile-web-app-status-bar-style" content="white">
		<meta name="mobile-web-app-capable" content="yes">
		<title>Frappe</title>
		
		<link rel="shortcut icon"
			href="/assets/frappe/images/frappe-favicon.svg" type="image/x-icon">
		<link rel="icon"
			href="/assets/frappe/images/frappe-favicon.svg" type="image/x-icon">
		<link type="text/css" rel="stylesheet" href="/assets/frappe/dist/css/desk.bundle.GPRFI6XE.css"><link type="text/css" rel="stylesheet" href="/assets/frappe/dist/css/report.bundle.3KSJT6MS.css">
	</head>
	<body>
		<div class="centered splash">
	<img src="/assets/frappe/images/frappe-framework-logo.svg"
		style="width: auto; max-width: 200px;">
</div>
		<div class="main-section">
			<header></header>
			<div id="body"></div>
			<footer></footer>
		</div>
		<div id="all-symbols" style="display:none"></div>
		<div id="build-events-overlay"></div>

		<script type="text/javascript">
			window._version_number = "1796609268.0";
			// browser support
			window.app = true;
			window.dev_server = 0;

			if (!window.frappe) window.frappe = {};

			frappe.boot = {"user":{"creation":"2026-12-07 07:49:40.488057","desk_theme":"Light","code_editor_type":"vscode","document_follow_notify":0,"email":"admin@example.com","email_signature":null,"first_name":"Administrator","language":null,"last_name":null,"mute_sounds":0,"show_absolute_datetime_in_timeline":0,"send_me_a_copy":0,"send_read_receipt":0,"user_type":"System User","onboarding_status":{},"default_workspace":null,"name":"Administrator","roles":["KT User","Flow User","Studio User","Maintenance User","Maintenance Manager","Sales Master Manager","Purchase Manager","Purchase Master Manager","Accounts User","Purchase User","Sales User","Newsletter Manager","Marketing Manager","Knowledge Base Contributor","Knowledge Base Editor","Prepared Report User","Inbox User","Sales Manager","Accounts Manager","Translator","Script Manager","Report Manager","Workspace Manager","Dashboard Manager","Website Manager","Desk User","All","System Manager","Guest","Administrator"],"defaults":{"app_name":"Frappe","enable_onboarding":"0","setup_complete":"0","disable_document_sharing":"0","time_format":"HH:mm:ss","use_number_format_from_currency":"0","first_d
… (165096 karakter dipotong)
```

## socket.io

Urutan: open engine.io (polling), CONNECT namespace `/<site>`, upgrade websocket (101).

### 1. GET `/socket.io/?EIO=4&transport=polling` -> 200

Query:

```json
{
 "EIO": "4",
 "transport": "polling",
 "t": "n91etdyg"
}
```

Header request:

- `Accept: */*`

Response 200:

- `Content-Type: text/plain; charset=UTF-8`
- `cache-control: no-store`

```
0{"sid":<REDACTED>","upgrades":["websocket"],"pingInterval":25000,"pingTimeout":20000,"maxPayload":1000000}
```

### 2. POST `/socket.io/?EIO=4&transport=polling` -> 200

Query:

```json
{
 "EIO": "4",
 "transport": "polling",
 "t": "n91gd25y",
 "sid": <REDACTED>"
}
```

Header request:

- `Accept: */*`
- `Content-type: text/plain;charset=UTF-8`

Body request:

```
40/oracle.localhost,
```

Response 200:

- `Content-Type: text/html`
- `cache-control: no-store`

```
ok
```

### 3. GET `/socket.io/?EIO=4&transport=websocket` -> 101

Query:

```json
{
 "EIO": "4",
 "transport": "websocket",
 "sid": <REDACTED>"
}
```

Response 101:


Frame websocket (maks. 20):

```
send: 2probe
receive: 3probe
send: 5
```
