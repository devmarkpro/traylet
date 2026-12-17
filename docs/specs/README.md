# Product Specifications

Specs in this directory describe product requirements, user flows, functional contracts, and non-functional requirements. Link to ADRs in `docs/adr/` rather than duplicating decision rationale here.

## Naming

Use zero-padded sequential numbers: `NNNN-short-kebab-title.md` (for example, `0001-traylet.md`).

## Immutability

Merged specs (`NNNN-*.md`) are immutable once merged to `main`. Never edit a merged spec file. When requirements change, create a new spec that explicitly references the earlier one (for example with a `- Supersedes: [MMMM](MMMM-old-spec.md)` line) and add it to the Index below without touching the old spec file.

Every diagram in a spec must be written in a fenced `mermaid` block.

## Index

- [0001: Traylet Product Specification](0001-traylet.md)
