# Takes the app out of a disk image and puts it in the place of the one that is ending.
# What can fail comes before that one is touched, and whatever goes wrong, an app lies in
# its place in the end.
#
# $1: the disk image, which the editor has checked
# $2: the app that gives way
# $3: the number of the process that ends
# $4: 1 if the app is to start then

work=$(mktemp -d "$(dirname "$2")/.bracefly.XXXXXX")
is_ready=0
if [ -n "$work" ] && mkdir "$work/image" &&
    hdiutil attach -quiet -nobrowse -readonly -noautoopen -mountpoint "$work/image" "$1"; then
    if ditto "$work/image/Bracefly.app" "$work/new.app" &&
        codesign --verify --strict "$work/new.app"; then
        is_ready=1
    fi
    hdiutil detach -quiet "$work/image" || hdiutil detach -quiet -force "$work/image"
fi

# Ten seconds are enough for a program that has closed its last window.
tenths=100
while kill -0 "$3" 2>/dev/null && [ "$tenths" -gt 0 ]; do
    sleep 0.1
    tenths=$((tenths - 1))
done

# Somebody can have started it again in the meantime; then this waits for the next end.
if [ "$is_ready" -eq 1 ] && ! pgrep -x -U "$(id -u)" bracefly >/dev/null; then
    if mv "$2" "$work/old.app"; then
        mv "$work/new.app" "$2" || mv "$work/old.app" "$2"
        # The Finder and the Dock learn of a change by the time of the folder.
        touch "$2"
    fi
fi
[ -n "$work" ] && rm -rf "$work"
if [ "$4" = 1 ]; then
    open "$2"
fi
