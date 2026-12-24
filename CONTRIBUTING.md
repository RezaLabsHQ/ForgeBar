# Contributing

Bug reports and pull requests are welcome. For a larger change, open an issue first so we can agree on the direction. Report security problems as described in [SECURITY.md](SECURITY.md), not in an issue.

## Build

You need stable [Rust](https://rustup.rs) and a C compiler (Visual Studio Build Tools on Windows, Xcode command line tools on macOS).

```sh
cargo run --release                  # open the launcher
cargo run --release -- --settings    # open the settings
cargo run -- --screenshot shot.png   # draw the launcher into a file
```

## Check a change

```sh
cargo clippy --all-targets -- -D warnings
cargo test
cargo test -- --ignored keychain   # writes and removes a test entry in your real keychain
cargo deny check                   # needs cargo-deny
```

CI runs these on Linux, Windows and macOS. Anything that differs between systems belongs in `src/platform/`, with the same function in each file.

## Send it

- Keep a pull request to one subject and say how you tested it.
- Add a test when you fix a bug.
- Write commit messages as `fetch: short description`.
- Never commit keys, `.env` files or your own ForgeBar data.
- Icons come from Lucide. After changing the logo in `assets/logo/*.svg`, run `cargo test -- --ignored write_icon_files`.

By sending a contribution, you agree that it is licensed under the same [terms](LICENSE.md) as the rest of ForgeBar.

## Release

1. Set the version in `Cargo.toml`, run `cargo check`, write the notes in `docs/releases/vVERSION.md`, and commit.
2. Tag the commit `vVERSION` and push the tag. The release workflow builds, installs and tests every package, then publishes them. A version with a dash, like `1.1.0-rc.1`, becomes a pre-release.
3. For winget, send the files in `winget-manifests.tar.gz` from the release to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs).
