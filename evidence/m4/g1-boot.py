"""The home page and setup state in the boot data /desk gives a signed-in Administrator."""
import json, re, sys
sys.argv, site = sys.argv[:1], sys.argv[1]
exec(open("/benches/m4/g1_flow.py").read().split("site = sys.argv[1]")[0])
c = client(); message(c, site, "/api/method/login", {"usr": "Administrator", "pwd": PASSWORD})
_, _, _, text = call(c, site, "/desk")
found = {k: re.findall(rf'"{k}"\s*:\s*("[^"]*"|\d+|true|false|null)', text)[:1] for k in ("home_page", "setup_complete")}
print(json.dumps({k: (v[0] if v else "not in boot") for k, v in found.items()}))
