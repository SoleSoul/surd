#!/bin/sh
# Types formulas into the window, and compares each picture of it with one that
# GTK was told to draw whole. GTK draws only what it takes for changed, and has
# left out rows of raised digits.
#
#   tests/window.sh [SURD]
#
# Needs Xvfb, xdotool, ImageMagick, and Noto Sans, with which it happened.

set -eu
surd=${1:-target/debug/surd}

if [ -n "${PICTURES:-}" ]; then # inside Xvfb
    "$surd" 2>"$PICTURES.log" &
    window=$(timeout 30 xdotool search --sync --onlyvisible --name "Surd Calculator" | tail -n 1)
    [ -n "$window" ] || { echo "The window didn't open" >&2; cat "$PICTURES.log" >&2; exit 1; }
    sleep 2
    xdotool windowfocus "$window"
    n=0
    for formula in 8 1024 8 4 "2^30" 9 "1/0" "10^40" 8; do
        xdotool key Escape type "$formula"
        sleep 1
        n=$((n + 1))
        import -window root "$PICTURES-$n.png"
    done
    kill $!
    exit
fi

for tool in xvfb-run xdotool import; do
    command -v $tool >/dev/null || { echo "The window's test needs $tool" >&2; exit 1; }
done
case $(fc-match "Noto Sans") in
    NotoSans*) ;;
    *) echo "The window's test needs the font Noto Sans" >&2; exit 1 ;;
esac

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
mkdir "$out/gtk-4.0"
printf '[Settings]\ngtk-font-name=Noto Sans 10\n' > "$out/gtk-4.0/settings.ini"
export XDG_CONFIG_HOME="$out"
# away from this desktop, where a second Surd opens its window in the first one
export GDK_BACKEND=x11 DBUS_SESSION_BUS_ADDRESS=disabled:
draw() { PICTURES=$out/$1 xvfb-run -a -n "$2" -s "-screen 0 800x900x24" "$0" "$surd"; }
draw usual 100 &
GSK_DEBUG=full-redraw draw whole 200
wait $!

wrong=0
for picture in "$out"/usual-*.png; do
    # a rounded corner may be off by a shade
    pixels=$(compare -metric AE -fuzz 2% "$picture" "$out/whole-${picture##*-}" null: 2>&1) || {
        echo "Picture ${picture##*-}: $pixels wrong pixels" >&2
        wrong=1
    }
done
[ $wrong = 1 ] || echo "The window is drawn whole"
exit $wrong
