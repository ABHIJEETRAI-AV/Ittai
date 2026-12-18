#!/usr/bin/env bash
# Extract translatable strings from Rust sources into po/ittai.pot and update
# existing po/<lang>.po files.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
POT="$ROOT/po/ittai.pot"
mkdir -p "$ROOT/po"

mapfile -t SOURCES < <(
  cd "$ROOT" && find apps crates tools -name '*.rs' -not -path '*/target/*' | sort
)

if [ "${#SOURCES[@]}" -eq 0 ]; then
  echo "No Rust sources found." >&2
  exit 1
fi

LANGUAGE="Rust"
if ! xgettext --help 2>&1 | grep -qi 'rust'; then
  LANGUAGE="C++"
fi

(cd "$ROOT" && xgettext \
  --from-code=UTF-8 \
  --language="$LANGUAGE" \
  --keyword=tr \
  --keyword=tr_plural:1,2 \
  --add-comments=TRANSLATORS \
  --package-name=ittai \
  --package-version=0.1.0 \
  --sort-output \
  --output="$POT" \
  "${SOURCES[@]}")

for po in "$ROOT"/po/*.po; do
  [ -e "$po" ] || continue
  msgmerge --update --backup=none "$po" "$POT"
done

echo "Extracted strings into $POT"
