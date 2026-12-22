set -eu
root=$1
marker=$root/.remote-testbed
fail() { echo "$*" >&2; exit 1; }
case $root in
/opt/*/* | /opt/ | *..*) fail "$root is not a folder directly in /opt" ;;
/opt/*) ;;
*) fail "$root is not a folder directly in /opt" ;;
esac
if [ -L "$root" ]; then fail "$root is a link"; fi
if [ -e "$root" ]; then
    [ -d "$root" ] || fail "$root is no folder"
    [ "$(readlink -f "$root")" = "$root" ] || fail "$root leads elsewhere"
fi
