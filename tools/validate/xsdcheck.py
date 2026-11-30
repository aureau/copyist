"""xsdcheck.py XSD_DIR FILE.musicxml...: validate against the MusicXML 4.0 schema kept in XSD_DIR
(musicxml.xsd, xlink.xsd, xml.xsd), with no network. Prints `FILE<TAB>path<TAB>reason` an error
(at most 20 a file) and a tally of reasons at the end. Exit 1 if any file is invalid."""
import collections
import os
import re
import sys

import xmlschema

xsd, files = sys.argv[1], sys.argv[2:]
schema = xmlschema.XMLSchema(
    os.path.join(xsd, "musicxml.xsd"),
    locations={
        "http://www.w3.org/XML/1998/namespace": os.path.join(xsd, "xml.xsd"),
        "http://www.w3.org/1999/xlink": os.path.join(xsd, "xlink.xsd"),
    },
    allow="local",
)
tally, bad = collections.Counter(), 0
for f in files:
    n = 0
    for e in schema.iter_errors(f):
        n += 1
        reason = (e.reason or "").replace("\n", " ")
        tally[re.sub(r"\d+", "N", reason)[:140]] += 1
        if n <= 20:
            print(f"{os.path.basename(f)}\t{e.path}\t{reason[:200]}")
    bad += n > 0
print(f"{len(files)} files, {bad} invalid", file=sys.stderr)
for r, n in tally.most_common(30):
    print(f"{n:6} {r}", file=sys.stderr)
sys.exit(1 if bad else 0)
