# ADR-0001: Support file-based Markdown graphs only

Status: Accepted
Date: 2026-12-01

## Context

Logseq has both file-based graphs and a DB version. Logseq Todo is a companion for the Markdown workflow.

## Decision

Support file-based Logseq Markdown graphs only. Markdown files are the source of truth; any index is derived. Logseq DB compatibility is out of scope.

## Consequences

Users can continue working with the same files in Logseq or other editors. DB graphs are not supported.
