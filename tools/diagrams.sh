#!/bin/sh
# Compiles every Mermaid diagram of the Markdown files it is given, or of every Markdown file git
# tracks when it is given none or only `.` (a run that is not about a change). A diagram that does
# not compile fails the check; a file without a diagram needs no browser and is skipped. The
# rendered output goes to a temporary folder and is thrown away.
set -eu
if [ "$#" -eq 0 ] || { [ "$#" -eq 1 ] && [ "$1" = "." ]; }; then
  set -- $(git ls-files '*.md')
fi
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
