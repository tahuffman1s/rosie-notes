#!/bin/sh
# Usage: make-sample.sh DIR   creates DIR/notes with sample notes for the sim screenshots.
# Run from the repository: the handwriting comes from tests/fixtures.
set -e
d="$1/notes"
mkdir -p "$d/work"
cat > "$d/Reading list.md" <<'END'
# Reading list

Books I want to get to this year, *roughly* in order.

- The Dispossessed
- A Pattern Language
    - only the first part
- [x] Piranesi
- [ ] The Peregrine

1. Finish the first one **before** the holidays

> Reading is the sole means by which we slip, involuntarily, often helplessly, into another's skin.

## Notes on style

Keep each entry short. A long line like this one wraps onto a second line, so the wrap can be checked on screen.

```
cargo run --example sample
```
END
printf 'Groceries\nmilk\neggs and milk\nbread\n' > "$d/Groceries.txt"
printf '# Meeting notes\n\nAgenda: milk run and budget.\n' > "$d/work/Meeting.md"
printf '# Ideas\n\n- e-ink drawing app\n- a habit tracker\n' > "$d/Ideas.md"
# A note that is handwriting still: opened, it offers to go on writing or to convert it.
printf '# Weekend\n' > "$d/Weekend.md"
cp tests/fixtures/note-list.ink "$d/.Weekend.md.ink"
touch -d '3 days ago' "$d/Groceries.txt" "$d/Ideas.md"
touch -d '2 days ago' "$d/work/Meeting.md"
touch -d '1 day ago' "$d/Weekend.md"
