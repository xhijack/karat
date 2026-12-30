"""Cases of base64.b64decode (CPython 3.14 of the oracle, non-strict binascii.a2b_base64) for the karat-auth test
b64.rs.

Run in the oracle container without DB/HTTP (no writes):

    docker compose -p karat-oracle exec -T backend python3 -I - \
        < crates/karat-auth/tests/data/gen_b64_cases.py > crates/karat-auth/tests/data/b64_cases.oracle.json

Output: [[input, hex of the result or null on binascii.Error], ...] sorted by input.
"""

import base64
import binascii
import json
import random

random.seed(20261208)
ALPHA = "AQYZaz09+/=!- \n_-"
cases = {
    "", "=", "==", "YQ", "YQ=", "YQ==", "YQ===", "YTp", "YTp=", "YTpi", "YTpi=", "YTpi====", "=YTp", "YT=p",
    "=YTpi", "=YQ=", "==YQ", "Y=Q=", "YQ==Y", "YQ=!=", "YQ=\n=", "Y Q = =", "a", "YQ==YTp=", "YQ==YQ==", "Y=Tpi",
    "YT pi", "YT-pi", "YT_pi", "YTpi\n", "!!!", "abc", "/w==", "YWI=", "YQ==YTpi", "AAAA", "AAA=", "AA==", "A===",
    "AAAAA", "AAAAAA", "AAAAAAA",
}
while len(cases) < 400:
    n = random.randint(0, 12)
    cases.add("".join(random.choice(ALPHA) for _ in range(n)))
out = []
for s in sorted(cases):
    try:
        out.append([s, base64.b64decode(s).hex()])
    except binascii.Error:
        out.append([s, None])
print(json.dumps(out))
