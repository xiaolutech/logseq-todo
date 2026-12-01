# Packaging

The [CI macOS packaging job](../.github/workflows/ci.yml) builds and signs
`Logseq Todo.app` in parallel with the checks. It notarizes and staples the app
only on a `v*` tag push or when a manual run enables **Notarize and staple the
macOS app**.

Both steps are opt-in. CI builds without signing secrets, such as pull requests
from forks, still produce an ad-hoc-signed artifact and skip notarization.

## Repository secrets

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
