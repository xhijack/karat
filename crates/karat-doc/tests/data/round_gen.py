# Golden values of CPython's `round(x, -n)` for `karat_doc::num::py_round` (FR-DOC-9), n = 1 to 25 and 308 to 310:
#
#   docker run --rm -i --network none --entrypoint python3 karat-oracle:v16.63.1 - \
#     < crates/karat-doc/tests/data/round_gen.py > crates/karat-doc/tests/data/round.oracle.json
#
# Each case is `[repr(x), n, repr(round(x, -n))]`; `null` = `OverflowError`. They are random values that are large,
# medium, and smaller than 10**n, and the ties `(k + 0.5) * 10**n` with both of their neighbours.

import json
import math
import random

R = random.Random(20261226)


def rounded(x, n):
	try:
		return repr(round(x, -n))
	except OverflowError:
		return None


def values(n):
	unit = 10.0**n
	yield 1234.565 * 1e20
	for _ in range(4):
		yield R.uniform(1, 10) * 10.0 ** R.randrange(n, n + 12)
		yield R.uniform(1, 1e4) * R.uniform(1, 1e4) * unit
	yield R.uniform(0, 1) * unit
	yield R.uniform(0, 1e4)
	for k in (0, R.randrange(1, 10), R.randrange(1, 1000), R.randrange(1, 1000)):
		tie = float((2 * k + 1) * 10**n // 2)
		yield from (math.nextafter(tie, 0), tie, math.nextafter(tie, math.inf))


cases = []
for n in range(1, 26):
	cases += [(x * R.choice((1, -1)), n) for x in values(n)]
top = math.ldexp(1 - 2**-53, 1024)
cases += [(x, n) for n in (308, 309, 310) for x in (top, -1.4e308, 5e307, math.nextafter(5e307, 0), -3.0)]
lines = (json.dumps([repr(x), n, rounded(x, n)]) for x, n in cases)
print("[" + ",\n".join(lines) + "]")
