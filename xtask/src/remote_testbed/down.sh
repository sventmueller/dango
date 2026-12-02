if [ ! -e "$root" ]; then echo "nothing at $root"; exit 0; fi
[ -f "$marker" ] || fail "$root has no testbed marker; nothing was changed"
find "$root" -xdev -mindepth 1 ! -path "$marker" -delete
find "$marker" -delete
sudo -n rmdir "$root"
echo "removed $root"
