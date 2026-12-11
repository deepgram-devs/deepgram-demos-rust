# AEC dependency audit

Workspace review date: 2026-12-11

## Candidate dependency

AEC candidate graph audit date: 2026-11-05

- Crate: `aec3 = "=0.4.0"`
- Cargo feature: optional `aec`, enabled by default
- Features: default features disabled; AEC3 linear pipeline only
- Registry metadata: `MIT OR BSD-3-Clause`; `aec3` 0.4.0
- Candidate graph audit: an isolated lockfile for this exact dependency and feature configuration passed with 13 packages and no findings against the 1,409-advisory RustSec database.

## Current workspace audit

`cargo check -p voice-agent --offline` passed. `cargo audit` scanned 1,018 locked packages against the current RustSec database and found zero vulnerability advisories. The lockfile was updated to patched releases of `crossbeam-epoch` (0.9.20), `openssl` (0.10.82), `openssl-sys` (0.9.118), `quinn-proto` (0.11.19), `quinn-udp` (0.5.16), `serde_json` (1.0.157), and `url` (2.5.9).

The audit still reports 33 allowed workspace warnings across unmaintained, unsound, and yanked transitive packages. Unmaintained crates include `async-std`, `chrono`, `dotenv`, `instant`, `paste`, `pin-utils`, `proc-macro-error2`, `rustybuzz`, `ttf-parser`, `unsafe-libyaml`, `zbus_names`, `zvariant`, and `zvariant_derive`. Unsoundness warnings include `event-listener`, `heapless`, `lru`, and `memmap2`; yanked versions include `async-executor`, `pin-project-lite`, `serde`, `serde_core`, `serde_derive`, and `spin`.

Suggested migration candidates for the owning workspace dependencies:

- `async-std` → `smol` or the workspace's existing Tokio runtime; `chrono` → `time` or `jiff`; `dotenv` → `dotenvy`.
- `instant` → `web-time`; `paste` → `pastey` or `with_builtin_macros`; `pin-utils` → `core::pin::pin!` or `pin-project-lite`.
- `proc-macro-error2` → `manyhow` or `proc-macro2-diagnostics`; `rustybuzz` → `harfrust`; `ttf-parser` → `skrifa`.
- `unsafe-libyaml` → `noyalib`, which Voice Agent already uses. `zvariant` and `zvariant_derive` moved into `zbus` 6; D-Bus consumers need to migrate their zbus 5 dependency before those warnings can be removed.

These remaining warnings are recorded for follow-up in the workspace. The Voice Agent release graph's OpenSSL vulnerabilities and the advisories listed above are clear in the current audit.
