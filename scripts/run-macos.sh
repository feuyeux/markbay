#!/bin/sh
set -eu

# Cargo also uses the target runner for tests, benchmarks and examples.
if [ "$#" -gt 0 ]; then
    bin_name=$(basename -- "$1")
    if [ "$bin_name" != "MarkBay" ]; then
        exec "$@"
    fi
fi

if [ "$(uname -s)" != "Darwin" ]; then
    printf '%s\n' "scripts/run-macos.sh is for macOS only. On Windows or Linux, run: cargo run --locked -p markbay" >&2
    exit 1
fi

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$script_dir/.." && pwd)

if [ "$#" -gt 0 ]; then
    bin_dir=$(CDPATH= cd -- "$(dirname -- "$1")" && pwd)
    binary="$bin_dir/$bin_name"
    shift
    standalone=0
else
    standalone=1
    (cd "$root" && cargo build --locked -p markbay)
    target_dir="${CARGO_TARGET_DIR:-$root/target}"
    case "$target_dir" in
        /*) ;;
        *) target_dir="$root/$target_dir" ;;
    esac
    binary="$target_dir/debug/MarkBay"
fi

if [ ! -x "$binary" ]; then
    printf 'MarkBay executable not found: %s\n' "$binary" >&2
    exit 1
fi

app_dir=$(dirname -- "$binary")
app="$app_dir/MarkBay.app"
stamp_file="$app_dir/.MarkBay.app.stamp"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)
if [ -z "$version" ]; then
    version="0.1.0"
fi

sign_identity="${MARKBAY_CODESIGN_IDENTITY:-}"
if [ -z "$sign_identity" ]; then
    if /usr/bin/security find-identity -v -p codesigning 2>/dev/null | /usr/bin/grep -Fq '"MarkBay Dev"'; then
        sign_identity="MarkBay Dev"
    else
        sign_identity="-"
    fi
fi

work=$(/usr/bin/mktemp -d "$app_dir/.markbay.XXXXXXXX")
cleanup() {
    [ -n "${work:-}" ] && [ -d "$work" ] && rm -rf "$work"
}
trap cleanup EXIT INT TERM

plist="$work/Info.plist"
cat > "$plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>com.markbay.app.dev</string>
    <key>CFBundleExecutable</key><string>MarkBay</string>
    <key>CFBundleName</key><string>MarkBay</string>
    <key>CFBundleDisplayName</key><string>MarkBay</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleIconFile</key><string>MarkBay.icns</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSAppDataUsageDescription</key><string>MarkBay reads and updates your local Google Chrome and Microsoft Edge bookmarks on this Mac.</string>
</dict>
</plist>
PLIST

desired_stamp=$(
    {
        printf 'identity=%s\n' "$sign_identity"
        /usr/bin/shasum -a 256 "$binary" "$plist" \
            "$root/assets/icons/16x16.png" \
            "$root/assets/icons/32x32.png" \
            "$root/assets/icons/64x64.png" \
            "$root/assets/icons/128x128.png" \
            "$root/assets/icons/256x256.png" \
            "$root/assets/icons/512x512.png" \
            "$root/assets/icons/1024x1024.png" | awk '{print $1}'
    } | /usr/bin/shasum -a 256 | awk '{print $1}'
)

is_running=0
if /bin/ps -axo comm= | /usr/bin/grep -Fxq "$app/Contents/MacOS/MarkBay"; then
    is_running=1
fi

needs_rebuild=1
if [ -d "$app" ] && [ -f "$stamp_file" ] \
    && [ "$(cat "$stamp_file")" = "$desired_stamp" ] \
    && /usr/bin/codesign --verify --strict "$app" >/dev/null 2>&1; then
    needs_rebuild=0
fi

if [ "$needs_rebuild" -eq 1 ]; then
    if [ "$is_running" -eq 1 ]; then
        printf '%s\n' "Quit the running MarkBay development app (Cmd+Q) before starting a new build." >&2
        exit 1
    fi

    contents="$work/MarkBay.app/Contents"
    mkdir -p "$contents/MacOS" "$contents/Resources"
    cp "$binary" "$contents/MacOS/MarkBay"
    cp "$plist" "$contents/Info.plist"

    iconset="$work/MarkBay.iconset"
    mkdir "$iconset"
    for size in 16 32 128 256 512; do
        double=$((size * 2))
        cp "$root/assets/icons/${size}x${size}.png" "$iconset/icon_${size}x${size}.png"
        cp "$root/assets/icons/${double}x${double}.png" "$iconset/icon_${size}x${size}@2x.png"
    done
    /usr/bin/iconutil -c icns "$iconset" -o "$contents/Resources/MarkBay.icns"

    # Sign only the bundle copy. Cargo may hard-link its own target binary.
    /usr/bin/codesign --force --sign "$sign_identity" "$work/MarkBay.app"
    /usr/bin/codesign --verify --strict "$work/MarkBay.app"

    if [ -e "$app" ]; then
        mv "$app" "$work/previous.app"
    fi
    if ! mv "$work/MarkBay.app" "$app"; then
        [ ! -d "$work/previous.app" ] || mv "$work/previous.app" "$app"
        exit 1
    fi
    printf '%s\n' "$desired_stamp" > "$stamp_file"
elif [ "$is_running" -eq 1 ]; then
    if [ -n "${MARKBAY_CHROME_USER_DATA:-}" ] || [ -n "${MARKBAY_EDGE_USER_DATA:-}" ]; then
        printf '%s\n' "Quit the running MarkBay development app (Cmd+Q) before launching with custom profile overrides." >&2
        exit 1
    fi
    printf 'MarkBay is already running; focusing %s\n' "$app"
    cleanup
    trap - EXIT INT TERM
    exec /usr/bin/open "$app"
fi

cleanup
trap - EXIT INT TERM

if [ "$standalone" -eq 1 ]; then
    printf 'Launching %s (codesign: %s)\n' "$app" "$sign_identity"
fi

# Launch Services does not inherit shell overrides. Forward relevant env vars.
orig_argc=$#
if [ "$standalone" -eq 0 ]; then
    set -- "$@" -W
fi
for key in MARKBAY_CHROME_USER_DATA MARKBAY_EDGE_USER_DATA RUST_LOG RUST_BACKTRACE; do
    eval "is_set=\${$key+yes}"
    if [ "$is_set" = "yes" ]; then
        eval "val=\$$key"
        case "$key" in
            MARKBAY_*)
                if [ -n "$val" ]; then
                    if [ -d "$val" ]; then
                        val=$(CDPATH= cd -- "$val" && pwd)
                    else
                        case "$val" in
                            /*) ;;
                            *) val="$PWD/$val" ;;
                        esac
                    fi
                fi
                ;;
        esac
        set -- "$@" --env "$key=$val"
    fi
done
set -- "$@" "$app"
if [ "$orig_argc" -gt 0 ]; then
    set -- "$@" --args
    while [ "$orig_argc" -gt 0 ]; do
        arg=$1
        shift
        set -- "$@" "$arg"
        orig_argc=$((orig_argc - 1))
    done
fi
exec /usr/bin/open "$@"
