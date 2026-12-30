#!/bin/sh
# A made-up install script.
set -eu
PREFIX="${HOME}/apps"
count=0
readonly NAME=bracefly VERSION=1
log() {
  echo "[$NAME] $*" >&2
}
function cleanup {
  rm -f "$tmp"
}
if [ -d "$PREFIX" ] && [ "$count" -eq 0 ]; then
  log "folder exists: $(basename "$PREFIX")"
elif test -n "$1"; then
  count=$((count + 1))
fi
for file in *.txt; do
  case "$file" in
    a*|b*) echo 'starts with a or b';;
    *) echo "other: \"$file\"";;
  esac
done
cat <<-EOF > "$PREFIX/readme.txt"
	Installed $NAME in $PREFIX
	EOF
cat <<'END'
No $expansion here
END
echo 'a string
over two lines' 2>&1
x=`date` # backquotes
