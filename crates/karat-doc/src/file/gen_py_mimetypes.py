# Run in the Python of the oracle backend container (read only):
#   docker exec -i karat-oracle-backend-1 python3 -I - < gen_py_mimetypes.py > py_mimetypes.json
import json, mimetypes, os, sys
mimetypes.init()
db = mimetypes._db
print(json.dumps({
    "python": sys.version.split()[0],
    "knownfiles": [f for f in mimetypes.knownfiles if os.path.isfile(f)],
    "suffix_map": db.suffix_map,
    "encodings_map": db.encodings_map,
    "types_map": db.types_map[True],
    "types_map_inv": db.types_map_inv[True],
}, ensure_ascii=False, indent=0))
