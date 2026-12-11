#!/bin/sh
# Compiles every Mermaid diagram of the Markdown files it is given, so a diagram that does not
# compile fails the check. A file without a diagram needs no browser and is skipped. The rendered
# output goes to a temporary folder and is thrown away.
set -eu
rendered="$(mktemp -d)"
trap 'rm -rf "$rendered"' EXIT
for file in "$@"; do
  case "$file" in
    *.md)
      if grep -q '^```mermaid' "$file"; then
        node_modules/.bin/mmdc --quiet --input "$file" --output "$rendered/$(basename "$file")"
      fi
      ;;
  esac
done
