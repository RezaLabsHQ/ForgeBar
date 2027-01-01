# Security

## Report a vulnerability

Please do not open a public issue. Use [private vulnerability reporting](https://github.com/RezaLabsHQ/ForgeBar/security/advisories/new) and include the ForgeBar version, your system, and the steps that show the problem.

Fixes go into the newest release. Older versions do not get updates.

## What ForgeBar protects

- Settings, history and caches are in folders only your user can open.
- The AI key goes into the system keychain. Without one, it is kept in the settings file, readable only by you.
- The AI key is only sent over HTTPS, or to a server on your own computer.
- Passwords that a password manager marks as secret are not saved to the clipboard history. When ForgeBar cannot tell, it does not save the text.
- Turning the clipboard history off counts at once, and clearing it also removes its rescue copies.
- ForgeBar goes online only to get exchange rates when you convert money, and to send what you ask the AI.
- The window and the helper talk through a socket in a private folder, not over the network.
- On KDE, ForgeBar arranges windows with small scripts for the window manager. They report positions and sizes, never titles, and only answers from the window manager itself are accepted.
- The macOS app uses the hardened runtime, so other programs cannot load code into it and borrow its permissions.
- ForgeBar's own code has no `unsafe` blocks; the compiler enforces this. Its dependencies do.

## What it does not protect

- Clipboard history, snippets and AI chats are not encrypted. Any program running as your user can read them.
- Text you send to Ask AI goes to the service you set up, under that service's terms.
- The builds have no paid code-signing certificate. Checksums catch a damaged or swapped file, but they come from the same GitHub release as the file itself.

## How releases are made

GitHub Actions builds every release from a tagged commit, with locked dependencies and actions pinned to exact commits. Each change is checked for known vulnerabilities in dependencies and for leaked secrets.

Releases made since the repository became public carry a build attestation. To check one:

```sh
gh attestation verify FILE --repo RezaLabsHQ/ForgeBar
```
