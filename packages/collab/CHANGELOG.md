# Changelog — @zseven-w/collab

## [0.4.0] - 2026-12-23

- Typing in the middle of a very long paragraph no longer rebuilds the order of the whole paragraph, which makes it much faster.

## [0.2.0] - 2026-11-21

### Added & Changed
- Graduated Table CRDT (`@zseven-w/collab/table`) with Lamport ID allocator and binary wire codec.
- Added lightweight subpath adapters: `./ws` (WebSocket reconnect/heartbeat), `./storage` (Memory/IndexedDB offline draft storage), and `./ai-agent` (AI collaborator adapter).
- Marked package `sideEffects: false` and achieved 100% V8 unit test coverage.
