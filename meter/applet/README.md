# Meter · COSMIC panel preview

Meter reads an [anonymous quota snapshot](../README.md). A single icon opens
the remaining capacity, reset time and routing state for each account. There
are no controls for authentication, quota resets or account selection. The
existing tray and its installer stay independent.

[Decision and synthetic walkthrough](docs/verification.md) ·
[Issue #14](https://github.com/paulbrav/agent-balance/issues/14)

## Run the preview

Use Linux with Rust 1.94+, a system linker, pkg-config and Wayland development
libraries. Provision the dependencies once. The native applet uses a pinned
[libcosmic revision](https://github.com/pop-os/libcosmic/tree/3479b2fdd44c91d573628afd28888beefbb62ddc)
and the committed lockfile. From this directory, run

```sh
cargo fetch --locked
cargo fmt --all -- --check
cargo build --offline --locked -j 3
cargo test --offline --locked -j 3
cargo clippy --offline --locked --all-targets -j 3 -- -D warnings
desktop-file-validate io.github.paulbrav.Meter.desktop
cargo run --offline --locked -- --preview healthy
```

The last command needs a Wayland compositor. Try `mixed`, `offline` or
`missing` in place of `healthy`. The preview uses the same icon and content
widgets as the applet. Click the icon to hide or show details. Press Escape
to exit. Preview mode only accepts a named fixture, uses its fixed generation
time and never reads a runtime file. For a disposable COSMIC panel, the same
fixtures are available with `--demo mixed` and the other names.

## Read-only panel input

The [desktop entry](io.github.paulbrav.Meter.desktop) declares an optional
COSMIC applet. No desktop install or service setup runs during build or test.
When launched by the panel without arguments, Meter reads
`$XDG_RUNTIME_DIR/agent-balance-meter.json` on startup, every 15 seconds
and when opening the popup. Only a trusted producer should place **the
sanitized v1 output** there. Publish each update by replacing the file
atomically. Use a private regular file owned by the session user (mode
0600 or 0400) up to 1 MiB. Keep raw provider and tray state elsewhere.
No producer, daemon, auto-start, or proxy change is included.

The reader rejects symlinks, unknown fields, unexpected identities,
unsupported scopes, duplicate windows, contradictory states and future
observations. A missing or invalid file gives “Snapshot unavailable”.
Offline and stale data retain a visibly marked last observation until the
reset passes. Only a measured zero denotes exhaustion. An expired reset or
cooldown needs a new observation before the applet can report fresh state.

The compact icon shows a gauge by default, a warning for a depleted or
uncertain window, an account error or an active cooldown, and a minus when
the feed is unavailable, disconnected, empty or out of date. The gauge
does not certify routing readiness. Missing routes stay unknown.

This is a source preview. A deployed desktop process under the same user
would still need OS isolation to enforce a filesystem or network boundary.
The native applet has no provider API, model runtime, account configuration,
history reader or administrative command. Live provider fidelity, packaging
and installation remain unverified.
