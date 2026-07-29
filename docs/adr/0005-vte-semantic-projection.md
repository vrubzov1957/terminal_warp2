# ADR-0005: Separate VTE semantic projection

- Status: Accepted

## Decision

A duplicate lossless PTY stream is parsed by a lightweight `vte::Perform` implementation to build block transcript metadata. It is not the authoritative screen renderer.

## Consequences

The product can evolve block semantics independently of GPUI terminal rendering. Projection bugs cannot break TUI rendering, but byte fan-out must preserve ordering.
