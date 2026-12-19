"""BOT-02: compare the recorded schema operations of stock and Rust (bot02_ops.py output)."""
import json, sys
s = json.load(open(sys.argv[1]))["ops"]; r = json.load(open(sys.argv[2]))["ops"]
def created(ops): return [t for k, t in ops if k == "create table"]
cs, cr = created(s), created(r)
print(f"schema operations: stock {len(s)}, Rust {len(r)}")
for kind in sorted({k for k, _ in s + r}):
	print(f"  {kind:14} stock {sum(k == kind for k, _ in s):4}  Rust {sum(k == kind for k, _ in r):4}")
print(f"tables created: stock {len(cs)}, Rust {len(cr)}; same set: {set(cs) == set(cr)}")
print(f"  only in stock: {sorted(set(cs) - set(cr))}")
print(f"  only in Rust:  {sorted(set(cr) - set(cs))}")
same = 0
for a, b in zip(cs, cr):
	if a != b: break
	same += 1
print(f"creation order: the first {same} tables in the same order")
print("first 15 tables created, stock | Rust:")
for i in range(15):
	print(f"  {i+1:2}. {cs[i] if i < len(cs) else '':32} | {cr[i] if i < len(cr) else ''}")
d = next((i for i in range(min(len(s), len(r))) if s[i] != r[i]), None)
if s == r:
	print(f"whole sequence: all {len(s)} schema operations the same, in the same order")
else:
	at = d if d is not None else min(len(s), len(r))
	print(f"whole sequence: DIFFERENT from operation {at + 1}: stock {s[at] if at < len(s) else None}, Rust {r[at] if at < len(r) else None}")
