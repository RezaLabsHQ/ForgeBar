#!/bin/sh
# Installs ForgeBar for the current user on Linux or macOS. No root needed.
#
#   curl -fsSL https://github.com/RezaLabsHQ/ForgeBar/releases/latest/download/install.sh | sh
#   ... | sh -s -- --uninstall
#
# FORGEBAR_VERSION=v1.0.0   installs that version instead of the latest
# FORGEBAR_FROM=/a/folder   uses release files you already downloaded
set -eu

repo=https://github.com/RezaLabsHQ/ForgeBar
data=${XDG_DATA_HOME:-$HOME/.local/share}
config=${XDG_CONFIG_HOME:-$HOME/.config}
bin_dir=$HOME/.local/bin
menu=$data/applications/forgebar.desktop
icon=$data/icons/hicolor/256x256/apps/forgebar.png
autostart=$config/autostart/forgebar.desktop
agent=$HOME/Library/LaunchAgents/com.rezalabshq.forgebar.plist

fail() {
    echo "ForgeBar: $*" >&2
    exit 1
}

fetch() { # file name, folder
    if [ -n "${FORGEBAR_FROM:-}" ]; then
        cp "$FORGEBAR_FROM/$1" "$2/$1" || fail "$FORGEBAR_FROM has no $1"
        return
    fi
    if [ -n "${FORGEBAR_VERSION:-}" ]; then
        url=$repo/releases/download/$FORGEBAR_VERSION/$1
    else
        url=$repo/releases/latest/download/$1
    fi
    curl --proto '=https' --tlsv1.2 -fsSL "$url" -o "$2/$1" || fail "could not download $url"
}

check() { # file name, folder
    want=$(awk -v f="$1" '$2 == f || $2 == "*" f { print $1 }' "$2/SHA256SUMS")
    if command -v sha256sum >/dev/null 2>&1; then
        got=$(sha256sum "$2/$1")
    else
        got=$(shasum -a 256 "$2/$1")
    fi
    [ -n "$want" ] && [ "$want" = "${got%% *}" ] || fail "$1 does not match its checksum, so nothing was installed"
}

quit_running() { # program
    if [ -x "$1" ]; then "$1" --quit >/dev/null 2>&1 || true; fi
}

desktop_entry() { # program and argument
    printf '[Desktop Entry]\nType=Application\nName=ForgeBar\nComment=Open, find and calculate from the keyboard\nExec="%s" %s\nIcon=forgebar\nTerminal=false\n' "$1" "$2"
}

install_linux() {
    app=$bin_dir/forgebar
    new=$tmp/ForgeBar/forgebar
    "$new" --version >/dev/null 2>&1 || fail "this build does not run here. It needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36)"
    mkdir -p "$bin_dir" "$(dirname "$menu")" "$(dirname "$icon")"
    quit_running "$app"
    # A new file and a rename, because a running program cannot be written to.
    cp "$new" "$app.new"
    chmod 755 "$app.new"
    mv -f "$app.new" "$app"
    cp "$tmp/ForgeBar/forgebar.png" "$icon"
    {
        desktop_entry "$app" --toggle
        printf 'GenericName=Launcher\nCategories=Utility;\nKeywords=launcher;search;clipboard;calculator;snippets;\nStartupWMClass=forgebar\nActions=Settings;\n\n[Desktop Action Settings]\nName=ForgeBar Settings\nExec="%s" --settings\n' "$app"
    } >"$menu"
    # Launch at login was on: point it at this copy.
    if [ -f "$autostart" ]; then desktop_entry "$app" --daemon >"$autostart"; fi
    update-desktop-database "$(dirname "$menu")" >/dev/null 2>&1 || true
    echo "Installed $("$app" --version) in $bin_dir"
    case ":$PATH:" in
    *":$bin_dir:"*) echo "Open ForgeBar from your app menu, or run: forgebar" ;;
    *) echo "Open ForgeBar from your app menu, or run: $app" ;;
    esac
    echo "After that, Alt+Space works on X11. On GNOME turn it on in ForgeBar's Settings; on other Wayland desktops bind it to: $app --toggle"
}

mac_folder() {
    if [ -d /Applications/ForgeBar.app ] || [ -w /Applications ]; then echo /Applications; else echo "$HOME/Applications"; fi
}

install_macos() {
    dir=$(mac_folder)
    "$tmp/ForgeBar.app/Contents/MacOS/forgebar" --version >/dev/null 2>&1 || fail "this build does not run here. It needs macOS 11 or newer"
    mkdir -p "$dir"
    quit_running "$dir/ForgeBar.app/Contents/MacOS/forgebar"
    rm -rf "$dir/ForgeBar.app"
    cp -R "$tmp/ForgeBar.app" "$dir/"
    echo "Installed $("$dir/ForgeBar.app/Contents/MacOS/forgebar" --version) in $dir"
    # It has no Dock icon, so show it once; this also starts the helper with the hotkey.
    # Only for a person at a terminal, not for a script. -n: a settings window left open
    # would otherwise count as ForgeBar already running.
    if [ -t 1 ] && open -n "$dir/ForgeBar.app" 2>/dev/null; then
        echo "ForgeBar is open. From now on, press Option+Space."
    else
        echo "Open ForgeBar once; after that, press Option+Space."
    fi
}

uninstall() {
    if [ "$system" = Darwin ]; then
        dir=$(mac_folder)
        quit_running "$dir/ForgeBar.app/Contents/MacOS/forgebar"
        rm -rf "$dir/ForgeBar.app"
        rm -f "$agent"
        echo "ForgeBar was removed. Your settings and history are still in $HOME/Library/Application Support"
    else
        quit_running "$bin_dir/forgebar"
        rm -f "$bin_dir/forgebar" "$menu" "$icon" "$autostart"
        echo "ForgeBar was removed. Your settings and history are still in $config/forgebar and $data/forgebar"
    fi
}

main() {
    system=$(uname -s)
    case "${1:-}" in
    --uninstall)
        uninstall
        return
        ;;
    "") ;;
    *) fail "unknown option $1" ;;
    esac
    [ "$(id -u)" != 0 ] || [ -n "${FORGEBAR_ALLOW_ROOT:-}" ] || fail "run this as your normal user, without sudo"
    case "$system-$(uname -m)" in
    Linux-x86_64) file=ForgeBar-linux-x86_64.tar.gz ;;
    Linux-aarch64 | Linux-arm64) file=ForgeBar-linux-aarch64.tar.gz ;;
    Darwin-*) file=ForgeBar-macos.tar.gz ;;
    *) fail "there is no build for $system on $(uname -m)" ;;
    esac
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    fetch SHA256SUMS "$tmp"
    fetch "$file" "$tmp"
    check "$file" "$tmp"
    tar -xzf "$tmp/$file" -C "$tmp"
    if [ "$system" = Darwin ]; then install_macos; else install_linux; fi
}

# Last line on purpose: a download that stops halfway runs nothing.
main "$@"
