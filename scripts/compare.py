#!/usr/bin/env python3
"""Compare hslint-rs JSON output with reference HLint JSON output."""
import json, sys, collections

def load(p):
    with open(p) as f:
        return json.load(f)

ref = load(sys.argv[1])
new = load(sys.argv[2])
only = set(sys.argv[3].split(',')) if len(sys.argv) > 3 and sys.argv[3] else None
show = int(sys.argv[4]) if len(sys.argv) > 4 else 3

FIELDS = ['file','startLine','startColumn','endLine','endColumn','hint','severity','from','to','note','module','decl','refactorings']
def key(x, fields=FIELDS):
    return tuple(json.dumps(x[k]) for k in fields)

LOC = ['file','startLine','startColumn','endLine','endColumn','hint']
rc = collections.Counter(key(x) for x in ref)
nc = collections.Counter(key(x) for x in new)
rl = collections.Counter(key(x, LOC) for x in ref)
nl = collections.Counter(key(x, LOC) for x in new)

hints = sorted(set(x['hint'] for x in ref) | set(x['hint'] for x in new))
total_ok = 0
rows = []
for h in hints:
    if only and h not in only: continue
    r = [x for x in ref if x['hint'] == h]
    n = [x for x in new if x['hint'] == h]
    rcc = collections.Counter(key(x) for x in r)
    ncc = collections.Counter(key(x) for x in n)
    exact = sum((rcc & ncc).values())
    rlc = collections.Counter(key(x, LOC) for x in r)
    nlc = collections.Counter(key(x, LOC) for x in n)
    locmatch = sum((rlc & nlc).values())
    rows.append((h, len(r), len(n), exact, locmatch))
    total_ok += exact
rows.sort(key=lambda r: -(r[1] - r[3]) - (r[2] - r[3]))
print(f"{'hint':40} {'ref':>6} {'new':>6} {'exact':>6} {'loc':>6}")
for h, a, b, e, l in rows:
    if a == e and b == e: continue
    print(f"{h[:40]:40} {a:6} {b:6} {e:6} {l:6}")
print(f"TOTAL ref={len(ref)} new={len(new)} exact={total_ok}")

if only:
    for h in only:
        r = [x for x in ref if x['hint'] == h]
        n = [x for x in new if x['hint'] == h]
        rlc = {key(x, LOC): x for x in r}
        nlc = {key(x, LOC): x for x in n}
        missing = [rlc[k] for k in rlc if k not in nlc]
        extra = [nlc[k] for k in nlc if k not in rlc]
        diff = [(rlc[k], nlc[k]) for k in rlc if k in nlc and key(rlc[k]) != key(nlc[k])]
        print(f"== {h}: missing {len(missing)} extra {len(extra)} differing {len(diff)}")
        for x in missing[:show]:
            print("MISSING", json.dumps(x))
        for x in extra[:show]:
            print("EXTRA", json.dumps(x))
        for a, b in diff[:show]:
            for k in FIELDS:
                if a[k] != b[k]:
                    print("DIFF", a['file'], a['startLine'], k, "\n  ref:", json.dumps(a[k]), "\n  new:", json.dumps(b[k]))
