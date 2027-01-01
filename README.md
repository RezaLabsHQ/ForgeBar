<div align="center">

<img src="assets/logo/forgebar.svg" width="112" alt="ForgeBar-icon">

# ForgeBar

A keyboard launcher for Linux, Windows and macOS, written in Rust.<br>
Press Alt+Space, type a few letters, press Enter.

[![Release](https://img.shields.io/github/v/release/RezaLabsHQ/ForgeBar?label=release&color=E4572B)](https://github.com/RezaLabsHQ/ForgeBar/releases/latest)
[![CI](https://github.com/RezaLabsHQ/ForgeBar/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/RezaLabsHQ/ForgeBar/actions/workflows/ci.yml)
[![License: FSL-1.1-MIT](https://img.shields.io/badge/license-FSL--1.1--MIT-24384F)](LICENSE.md)
![Platforms: Linux, Windows, macOS](https://img.shields.io/badge/platforms-Linux%20%7C%20Windows%20%7C%20macOS-24384F)
[![Written in Rust](https://img.shields.io/badge/written%20in-Rust-24384F?logo=rust)](https://www.rust-lang.org)
[![Unsafe code: forbidden](https://img.shields.io/badge/unsafe%20code-forbidden-24384F)](SECURITY.md)

[Install](#install) · [Keys](#keys) · [Your own shortcuts](#your-own-shortcuts) · [Arrange windows](#arrange-windows) · [Privacy and security](#privacy-and-security) · [Contribute](#contribute) · [License](#license)

</div>

It opens apps, files, links and system settings, does calculations and conversions, keeps a clipboard history, stores snippets and bookmarks, finds emoji, puts windows in place and can chat with an AI service you choose.

![Typing in ForgeBar to open an app, convert a weight, find a file and look through the clipboard history](docs/images/demo.gif)

| Clipboard history                                                           | Calculator                                                                   |
| --------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| ![Clipboard history with a preview on the right](docs/images/clipboard.png) | ![48 times 1.15 with the answer 55.2](docs/images/calculator.png)            |
| **Emoji**                                                                   | **Light theme**                                                              |
| ![Emoji in a grid](docs/images/emoji.png)                                   | ![The launcher in the light theme with colored icons](docs/images/light.png) |

You choose the accent color, how clear the glass is, the corners and the spacing:

![The Appearance page with a live preview](docs/images/appearance.png)

## Install

**Linux and macOS**

```sh
curl -fsSL https://github.com/RezaLabsHQ/ForgeBar/releases/latest/download/install.sh | sh
```

**Windows**, in PowerShell

```powershell
irm https://github.com/RezaLabsHQ/ForgeBar/releases/latest/download/install.ps1 | iex
```

Both scripts install for your user only, without root or admin rights, and stop if a download does not match its checksum. You can also get the files from the [releases page](https://github.com/RezaLabsHQ/ForgeBar/releases).

Run the same command again to update. To remove ForgeBar, use Settings > Apps on Windows; elsewhere, add `-s -- --uninstall` after `sh`. If you set up the GNOME shortcut, remove it in ForgeBar's settings first. Your settings and history stay until you delete them.

|         | Needs                                                                                              |
| ------- | -------------------------------------------------------------------------------------------------- |
| Linux   | x86_64 or ARM64, glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36), X11 or XWayland, OpenGL |
| Windows | Windows 10 version 1803 or newer, 64-bit                                                           |
| macOS   | macOS 11 or newer, Apple silicon or Intel                                                          |

The builds are not signed by a paid certificate, so Windows SmartScreen may warn when you download the installer in a browser, and macOS blocks an app downloaded that way until you allow it under Privacy & Security.

## Keys

| Key           | What it does                                          |
| ------------- | ----------------------------------------------------- |
| Enter         | Does the main thing: open, paste or copy              |
| Shift+Enter   | Does it the other way, such as copy instead of paste  |
| Tab or Ctrl+K | Shows everything you can do with the chosen row       |
| Ctrl+P        | Pins or unpins a clipboard entry, snippet or bookmark |
| Ctrl+Delete   | Deletes it, or moves a file to the trash              |
| Ctrl+F        | Shows another kind of clipboard entry                 |
| Escape        | Goes back, then closes                                |

On macOS, use Cmd instead of Ctrl, and Cmd+D to delete.

## Your own shortcuts

Settings > Shortcuts has the keys that open ForgeBar, and keys for anything you open often: apps, bookmarks, tools and system settings. You can also choose an item in the launcher, press Tab and pick "Set a shortcut". ForgeBar tells you when another program already uses the keys.

## Arrange windows

Put the window you work in on a half, a quarter, a third or two thirds of the screen, in the center, on the next screen, or back where it was:

- **With the mouse:** drag a window to the top of the screen. A bar with all places opens, and a preview shows where the window will go. Let go on a place, or press Escape to leave the window alone.
- **With keys:** Settings > Windows lists every place. Choose keys for the ones you want, or press "Use suggested keys" for a full set.
- **By name:** type "left half" in ForgeBar and press Enter.

Settings > Windows also sets the gap between windows and turns the bar off. On Windows the bar is off at first, because Windows 11 shows its own in the same spot.

## Commands

| Command               | What it does                                                     |
| --------------------- | ---------------------------------------------------------------- |
| `forgebar --toggle`   | Opens the launcher, or closes it if it is open                   |
| `forgebar --run ITEM` | Opens one item, such as `app:firefox.desktop`                    |
| `forgebar --settings` | Opens the settings window                                        |
| `forgebar --daemon`   | Runs the background helper: shortcuts, clipboard, windows, files |
| `forgebar --quit`     | Stops the window and the helper                                  |

ForgeBar uses `curl` for currency rates and Ask AI.

## Where it opens

Settings > General > Opens at sets the position (top, above center, center, or where you last dragged it) and the screen: the one in use, the main one, or one you pick from a map.

## What each system supports

|                            | Linux                                                                                         | Windows           | macOS                              |
| -------------------------- | --------------------------------------------------------------------------------------------- | ----------------- | ---------------------------------- |
| Shortcuts                  | X11, KDE: built in. GNOME: one click in Settings. Other Wayland: bind `forgebar --toggle`     | Yes               | Yes                                |
| Opens with, at first       | Alt+Space                                                                                     | Alt+Space         | Option+Space                       |
| Arrange windows            | KDE Plasma 6 and X11. Other Wayland desktops do not allow it                                  | Yes               | Needs the Accessibility permission |
| Opens on the screen in use | X11 and KDE Plasma. Other Wayland desktops: the main screen                                   | Yes               | Yes                                |
| Menu bar icon              | No                                                                                            | No                | Open, Settings and Quit            |
| Glass blur                 | KDE Plasma. Elsewhere the window stays nearly solid                                           | Acrylic           | Vibrancy                           |
| Paste into apps            | Needs `xdotool`, `wtype` or `ydotool`                                                         | Built in          | Needs the Accessibility permission |
| App icons                  | Yes                                                                                           | First letter only | Yes                                |

On KDE Plasma, KRunner owns Alt+Space. Choose other keys for ForgeBar in Settings > Shortcuts, or change KRunner's in System Settings > Keyboard > Shortcuts.

On macOS, File Search leaves out Desktop, Documents and Downloads until you allow Full Disk Access. One button in Settings > General opens the right page, and that one switch covers all folders.

## Privacy and security

- Settings, history and caches sit in folders only your user can open.
- The AI key goes into the system keychain (Secret Service, Credential Manager or Keychain). Without a keychain it stays in the settings file, readable only by you.
- The AI key is only sent over HTTPS, or to a server on your own computer.
- Passwords copied from a password manager that marks them are not saved to the clipboard history.
- ForgeBar goes online when you convert money, to get the exchange rates, and when you ask the AI something. There is no telemetry.
- To arrange windows, ForgeBar looks at their position and size. The bar at the top also watches the mouse while it is on; nothing of that is stored.
- The code contains no `unsafe` blocks; the compiler enforces this.

To report a vulnerability, see [SECURITY.md](SECURITY.md).

Clipboard history itself is not encrypted. Turn it off in Settings > Features if you prefer.

## Contribute

[CONTRIBUTING.md](CONTRIBUTING.md) explains how to build, test and propose a change.

## Code map

| Path                                                               | Contents                                                  |
| ------------------------------------------------------------------ | --------------------------------------------------------- |
| `src/launcher/`, `src/settings_ui.rs`                              | The two windows                                           |
| `src/items.rs`, `src/search.rs`, `src/usage.rs`                    | What can be found, matching, and what is used often       |
| `src/shelf.rs`                                                     | Saved lists: clipboard, snippets, bookmarks               |
| `src/theme.rs`, `src/ui.rs`, `src/icons.rs`                        | Colors, controls and icons                                |
| `src/screens.rs`                                                   | Which screen the launcher opens on, and where             |
| `src/hotkey.rs`, `src/keys.rs`                                     | Shortcuts that work in every app                          |
| `src/zones.rs`, `src/arrange.rs`, `src/drags.rs`, `src/dropbar.rs` | Places for windows, moving them, and the bar for dragging |
| `src/platform/`                                                    | Everything that differs between systems                   |
| `src/store.rs`, `src/secrets.rs`, `src/ipc.rs`                     | Files, keychain and messages between processes            |

## License

ForgeBar is [Fair Source](https://fair.io), under the [Functional Source License](LICENSE.md) (FSL-1.1-MIT):

- Use it for free, at home or at work.
- Read, change and share the code.
- Do not sell it, or a product built on it, as a competitor to ForgeBar.
- Each version becomes [MIT](https://opensource.org/license/mit) licensed two years after its release.

This list is a summary; the [license text](LICENSE.md) is what counts.

Search uses [nucleo](https://github.com/helix-editor/nucleo) (MPL-2.0), the matcher of the Helix editor. What you use often moves up by the same rule as in [zoxide](https://github.com/ajeetdsouza/zoxide). Icons are from [Lucide](https://lucide.dev) (ISC). The typefaces are [IBM Plex](https://github.com/IBM/plex) and [Noto Emoji](https://github.com/googlefonts/noto-emoji) (SIL Open Font License). Licence texts are next to the files in `assets/`, and each package contains the licences of everything it uses.
