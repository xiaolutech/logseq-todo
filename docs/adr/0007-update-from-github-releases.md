# ADR-0007: Update from GitHub Releases

Status: Accepted
Date: 2026-12-02

## Context

Logseq Todo already distributes signed, notarized macOS bundles on GitHub Releases.

## Decision

Check for newer stable GitHub Releases in the background. With user consent, install
the Apple silicon bundle only after checking its GitHub digest, version, Developer ID
team, bundle identifier, and Gatekeeper assessment. Atomically exchange the bundles
without elevation. Other installs can open the release page.

## Consequences

No separate update feed or publishing step is required. On macOS the release needs
the existing versioned ZIP asset, and automatic installation needs a writable bundle
directory. Users can turn off startup checks without disabling manual checks.
