#!/bin/sh
@HEADER@
requests=@REQUESTS@

usage() {
  cat <<'END'
Usage: @COMMAND@ [--wait] [path ...]
       @COMMAND@ [--wait] --diff <old> <new>

Opens folders and files in @NAME@; without a path, the current folder.

  -w, --wait  return once the tabs of the files are closed, as $GIT_EDITOR needs it
  -d, --diff  compare two files
  -h, --help  show this help
END
}

fail() {
  code=$1
  shift
  printf '%s: %s\n' @COMMAND@ "$*" >&2
  exit "$code"
}

waits=
compares=
plain=
left=$#
while [ "$left" -gt 0 ]; do
  arg=$1
  shift
  left=$((left - 1))
  if [ -z "$plain" ]; then
    case "$arg" in
    -w | --wait) waits=1 && continue ;;
    -d | --diff) compares=1 && continue ;;
    -h | --help) usage && exit 0 ;;
    --) plain=1 && continue ;;
    -?*) fail 2 "unknown option $arg, see --help" ;;
    esac
  fi
  case "$arg" in /*) ;; *) arg="$PWD/$arg" ;; esac
  set -- "$@" "$arg"
done

if [ -z "$waits$compares" ]; then
  [ "$#" -eq 0 ] && set -- "$PWD"
  for target in "$@"; do
    open -b @BUNDLE@ "$target" || exit $?
  done
  exit 0
fi

if [ -n "$compares" ]; then
  [ "$#" -eq 2 ] || fail 2 "--diff takes two files"
else
  [ "$#" -gt 0 ] || fail 2 "--wait takes a file"
fi
for file in "$@"; do
  [ -d "$file" ] && fail 2 "$file is a folder"
  [ -f "$file" ] && continue
  # git names the missing side of an added or deleted file /dev/null.
  [ -n "$compares" ] && [ "$file" = /dev/null ] && continue
  fail 2 "$file is no file"
done

umask 077
mkdir -p "$requests" && request=$(mktemp -d "$requests/XXXXXXXX") || exit 1
trap 'rm -f "$request/request" "$request/answer"; rmdir "$request" 2>/dev/null' EXIT
trap 'exit 130' INT
trap 'exit 143' HUP TERM
printf '%s\0' 1 "${waits:+wait}" "${compares:+diff}" "$PWD" "$@" >"$request/request" || exit 1
open -b @BUNDLE@ "$request/request" || exit 1

pid=
code=
why=
tries=0
while [ -z "$code" ]; do
  sleep 0.2
  if [ -f "$request/answer" ]; then
    gone=
    [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null && gone=1
    read -r pid code why <"$request/answer"
    [ -z "$code" ] && [ -n "$gone" ] && fail 1 "@NAME@ ended before it answered"
  elif [ -n "$pid" ]; then
    # The app replaces its answer without a gap, and takes it back only when it cannot write the last one.
    fail 1 "@NAME@ could not write its answer"
  else
    tries=$((tries + 1))
    [ "$tries" -lt 300 ] || fail 1 "@NAME@ does not answer"
  fi
done
[ "$code" -eq 0 ] || fail "$code" "$why"
