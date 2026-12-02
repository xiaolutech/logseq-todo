# Packaging

```sh
script/bundle-mac
```

builds the release binary, wraps it in `Logseq Todo.app` (stamped with the crate version from
`Cargo.toml` and the bundle id from `identifier`), signs it and zips it to
`target/release/Logseq-Todo-v<version>-macos-<arch>.zip`. Everything below is driven by environment variables,
so the same script runs locally and in the
[Release workflow](../.github/workflows/release.yml), which feeds it the repository
secrets only in the signing and notarizing steps and uploads the zip as the workflow artifact. The
workflow runs on every `main` push, on `v*` tags and on manual runs; it notarizes on a tag or when
requested by a manual run. A `v*` tag push also publishes the notarized zip on GitHub Releases. To
publish an existing tag, run **Release** from `main` and enter the tag in
**Existing v* tag to build, notarize and publish**.

| Variable | Effect |
| --- | --- |
| `APPLE_SIGNING_IDENTITY` | Sign with this Developer ID; without it the app is signed ad-hoc |
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD` | Import the `.p12` into a temporary keychain first, as a fresh CI runner needs; locally the identity is already in the login keychain |
| `NOTARIZE=true` | Notarize and staple; needs `APPLE_NOTARY_KEY_ID`, `APPLE_NOTARY_KEY_P8` and the optional `APPLE_NOTARY_ISSUER_ID`, and fails without them |

## Windows

```sh
script/bundle-windows
```

builds the release binary and compiles [`windows.iss`](windows.iss) with Inno Setup 6 into a
per-user installer, `target/release/Logseq-Todo-v<version>-windows-x86_64-setup.exe`. CI runs it on
`windows-latest` and uploads the installer as a workflow artifact, and the Release workflow attaches it
to the GitHub Release of a `v*` tag; nothing signs it yet.

## The icon

[`icon.svg`](icon.svg) is the one copy of the artwork; `script/make-icons` rasterizes it into the
two files the bundles read, [`AppIcon.icns`](AppIcon.icns) and [`AppIcon.ico`](AppIcon.ico). Both are
committed, so a build needs no rasterizer — rerun `script/make-icons` only after editing the SVG
(it needs `rsvg-convert` and a `python3`). `script/bundle-mac` copies the `.icns` into the app's
`Contents/Resources`, where the plist's `CFBundleIconFile` names it, and `windows.iss` takes the
`.ico` for the installer, the shortcuts and the uninstall entry. The Windows executable carries no
icon of its own, so File Explorer and the taskbar show the generic one.

## The identifier

`identifier` is the only copy of the bundle id. `script/bundle-mac` writes it into the app's
`Info.plist`, `src/paths.rs` reads the same file for the directory the app writes to, and the
updater demands it of a downloaded app before installing, so the three cannot drift apart.
`Info.plist` deliberately has no `CFBundleIdentifier` of its own.

Windows is the one exception: it names the app `XiaoLuTech\LogseqTodo` under `%LOCALAPPDATA%`,
the `Company\Product` shape Windows tools expect, which is set in `src/paths.rs`.

## Repository secrets

The workflow maps these to the variables above; builds without them, such as a manual run
from a fork, still produce an ad-hoc-signed artifact and skip notarization.

| Secret | Value |
| --- | --- |
| `APPLE_SIGNING_IDENTITY` | `Developer ID Application: <Name> (<TEAMID>)` |
| `APPLE_CERTIFICATE_P12` | base64 of the exported `.p12` (certificate and private key) |
| `APPLE_CERTIFICATE_PASSWORD` | password chosen when exporting the `.p12` |
| `APPLE_NOTARY_KEY_ID` | App Store Connect API key ID, e.g. `3MYBUJWCUX` |
| `APPLE_NOTARY_ISSUER_ID` | API key issuer ID; leave unset for individual keys |
| `APPLE_NOTARY_KEY_P8` | base64 of `AuthKey_<id>.p8` |

Add them with `gh secret set <name> --repo xiaolutech/logseq-todo`.

## Certificate

1. Open [Certificates, Identifiers & Profiles](https://developer.apple.com/account/resources/certificates/list)
   and look for a **Developer ID Application** certificate. Apple Development
   certificates cannot notarize, so create a Developer ID Application
   certificate if the list has none (Account Holder or Admin role required).
2. Download it and double-click to install it into the login keychain.
3. In Keychain Access, select **My Certificates**, right-click the
   `Developer ID Application: …` entry, choose **Export**, and save a `.p12`
   with a password. The identity string above is the certificate's common name.
4. `base64 -i certificate.p12 | pbcopy` and paste it into `APPLE_CERTIFICATE_P12`.

`security import` only reads the legacy PKCS#12 encoding, which Keychain Access
writes. A `.p12` built with OpenSSL 3 or later must be exported with `-legacy`,
otherwise signing fails with `MAC verification failed during PKCS12 import`.

## Notarization

1. In [App Store Connect → Users and Access → Integrations](https://appstoreconnect.apple.com/access/integrations/api),
   create an App Store Connect API key with the Developer role.
2. Copy its Key ID into `APPLE_NOTARY_KEY_ID` and the issuer ID into
   `APPLE_NOTARY_ISSUER_ID`. Individual keys have no issuer; leave it unset then.
3. Download the `.p8` (only offered once), then
   `base64 -i AuthKey_<id>.p8 | pbcopy` into `APPLE_NOTARY_KEY_P8`.

An existing key at `~/.appstoreconnect/private_keys/` can be reused; its issuer
ID is shown next to it in App Store Connect.
