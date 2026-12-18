#!/bin/sh
# Lists the manual pages (docs/manual/<topic>.md) that have no Turkish twin (docs/manual/tr/<topic>.md). Report only: it always exits 0
# (t-10730); scripts/check-docs.sh prints it.
set -u
cd "$(dirname "$0")/.." || exit 0
missing=0
for f in docs/manual/*.md; do
    t=$(basename "$f")
    if [ ! -f "docs/manual/tr/$t" ]; then
        echo "manual page without a Turkish twin: docs/manual/$t"
        missing=$((missing + 1))
    fi
done
echo "manual: $missing page(s) without a Turkish twin"
exit 0
