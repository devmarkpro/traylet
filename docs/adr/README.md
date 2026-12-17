# Architecture Decision Records

ADRs in this directory record ONLY the reasoning behind significant technical and product-architecture decisions made during design sessions. Keep every ADR short, direct, and free of implementation details or code snippets. Product requirements belong in `docs/specs/`, not here.

## Naming

Use zero-padded sequential numbers: `NNNN-short-kebab-title.md` (for example, `0001-tauri-v2-multi-icon-lazy-webview-host.md`).

## Immutability

Merged ADRs (`NNNN-*.md`) are immutable once merged to `main`. Never edit a merged ADR file. When a past decision changes, create a new ADR that explicitly references the earlier one in its `Supersedes` line (and optionally note the supersession next to the old entry in the Index below without touching the old ADR file).

## Template

Every new ADR must use these exact sections:

```markdown
# NNNN: Short Decision Title

- Status: Proposed | Accepted
- Date: YYYY-MM-DD
- Supersedes: [MMMM](MMMM-old-decision.md) (optional; include only when superseding an earlier ADR)

## Context

One short paragraph on the problem, constraint, or force that required a decision.

## Decision

One to three direct sentences stating what we decided.

## Alternatives Considered

- Option name: why it was not chosen.
- Option name: why it was not chosen.

## Consequences

- Positive or negative trade-offs accepted by this decision.
```

If a diagram clarifies a decision, write it in a fenced `mermaid` block.

## Index

- [0001: Tauri v2 Multi-Icon Host with Lazy WebView Teardown](0001-tauri-v2-multi-icon-lazy-webview-host.md)
- [0002: Svelte 5, Per-OS Token Layers, and Schema-Driven Settings](0002-svelte-5-os-tokens-and-schema-driven-settings.md)
- [0003: Idiomatic GNOME AppIndicator Model on Debian/Ubuntu Linux](0003-linux-gnome-wayland-appindicator-model.md)
