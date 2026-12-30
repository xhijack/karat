"""Records CPython's `urllib.parse.urljoin` for `karat_core::urls` (K-M6-95 a). Run it with the oracle's bench Python:

python3 -I m6s12_urljoin_golden.py > m6s12_urljoin_golden.json
"""

import json
from urllib.parse import urljoin

BASES = ["http://karat.test", "http://karat.test:8000/a/b", "https://karat.test/a/b/?x=1#f"]
URLS = [
    "", "/x", "x", "//h/x", "///h/x", "////h/x", "/////h/x", "//", "///", "////", "//h", "//h?q=1", "//?q=1", "//#f",
    "?q=1", "?", "?#", "#f", "#", "/x?q=1#f", "/x?", "/x#", "x?u=//h/y", ";p", "/x;p?q", "http:/x", "http:x", "http:",
    "http:?q", "http:////h/x", "http://h/x", "HTTP:/x", "HTTP://h/x", "https:/x", "https://h/x", "mailto:a@h.test",
    "javascript:alert(1)", "x:y", ":x", "1x:y", "x/y:z", "/a/../b", "/../b", "/a/./b", "/a/..", "/a/.", "/..", "../x",
    "../../../x", "./", "..", ".", "a//b", "/a//b/../c", "a/", "/a//", "/.//h/x", "/x/..//h/y", "/\\h/x", "\\\\h/x",
    " /x", "\t//h/x", "/\t/h/x", "/\n//h/x", "/x\r\ny", "\x01//h/x", "//user@h:1/x", "//[::1]/x", "/caf\u00e9 x?\u00e9",
]
print(json.dumps([[b, u, urljoin(b, u)] for b in BASES for u in URLS], indent=0))
