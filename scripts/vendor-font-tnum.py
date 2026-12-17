"""Keeps Inter's `tnum` to the digits (scripts/vendor-font.sh): Inter's tabular forms also cover the space, the hyphen and the other
punctuation, and the window sets `tabular-nums` on the whole body so counts do not jitter; without this a hyphen drew figure-wide
("login - fix") and every space and comma moved. Digits and their alternates stay tabular. python3 -I scripts/vendor-font-tnum.py IN OUT"""
import sys
from fontTools.ttLib import TTFont

DIGITS = ('zero', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine')
font = TTFont(sys.argv[1])
gsub = font['GSUB'].table
users = {}
for rec in gsub.FeatureList.FeatureRecord:
    for i in rec.Feature.LookupListIndex:
        users.setdefault(i, set()).add(rec.FeatureTag)
kept = dropped = 0
for rec in gsub.FeatureList.FeatureRecord:
    if rec.FeatureTag != 'tnum':
        continue
    for i in rec.Feature.LookupListIndex:
        if users[i] != {'tnum'}:
            sys.exit('lookup %d is shared with %s: refuse to change it' % (i, sorted(users[i])))
        for sub in gsub.LookupList.Lookup[i].SubTable:
            mapping = sub.mapping
            for name in list(mapping):
                if name.split('.')[0] in DIGITS:
                    kept += 1
                else:
                    del mapping[name]
                    dropped += 1
if not kept or not dropped:
    sys.exit('tnum: kept %d, dropped %d: the font changed, look again' % (kept, dropped))
font.save(sys.argv[2])
print('tnum: %d digit forms kept, %d other forms dropped' % (kept, dropped))
