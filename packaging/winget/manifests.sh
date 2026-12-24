#!/bin/sh
# Writes the three winget files for a release: manifests.sh VERSION SETUP.EXE OUTPUT_FOLDER
# They go to github.com/microsoft/winget-pkgs under manifests/r/RezaLabsHQ/ForgeBar/VERSION.
set -eu
version=$1
sha=$(sha256sum "$2" | cut -d' ' -f1 | tr a-f A-F)
out=$3
id=RezaLabsHQ.ForgeBar
repo=https://github.com/RezaLabsHQ/ForgeBar
schema=1.10.0
mkdir -p "$out"

# shellcheck disable=SC2016 # "$schema" is literal text here
header() { # kind
    printf '# yaml-language-server: $schema=https://aka.ms/winget-manifest.%s.%s.schema.json\n\nPackageIdentifier: %s\nPackageVersion: %s\n' "$1" "$schema" "$id" "$version"
}

{
    header version
    printf 'DefaultLocale: en-US\nManifestType: version\nManifestVersion: %s\n' "$schema"
} >"$out/$id.yaml"

{
    header installer
    cat <<YAML
InstallerType: inno
Scope: user
MinimumOSVersion: 10.0.17134.0
UpgradeBehavior: install
ProductCode: '{6D0B8C52-3C1E-4F0B-9A55-F0C6E5BA7A11}_is1'
Installers:
- Architecture: x64
  InstallerUrl: $repo/releases/download/v$version/$(basename "$2")
  InstallerSha256: $sha
ManifestType: installer
ManifestVersion: $schema
YAML
} >"$out/$id.installer.yaml"

{
    header defaultLocale
    cat <<YAML
PackageLocale: en-US
Publisher: RezaLabsHQ
PublisherUrl: https://github.com/RezaLabsHQ
PublisherSupportUrl: $repo/issues
PackageName: ForgeBar
PackageUrl: $repo
License: FSL-1.1-MIT
LicenseUrl: $repo/blob/main/LICENSE.md
ShortDescription: A keyboard launcher for apps, files, calculations, clipboard history, snippets and AI chat
Moniker: forgebar
Tags:
- clipboard
- launcher
- productivity
- rust
ReleaseNotesUrl: $repo/releases/tag/v$version
ManifestType: defaultLocale
ManifestVersion: $schema
YAML
} >"$out/$id.locale.en-US.yaml"
