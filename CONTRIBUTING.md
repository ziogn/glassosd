<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# Contributing

**English** | [简体中文](CONTRIBUTING.zh-CN.md)

notiHub is a Rust workspace. Daily usage is covered by the
[user guide](docs/notihub/USER-GUIDE.md); upgrading from glassosd is covered by
the [migration guide](docs/notihub/MIGRATION.md).

## Themes

The easiest contribution, and the most useful. A theme is one JSON file in
`themes/`; the theme keys are documented in `man notihubrc` (section THEMES).

```bash
notihubctl edit-theme        # copies the active theme into your config and opens it
```

Drop it in `themes/` and open a PR. Include a screenshot taken on a plain
background. The icon set is CC0-1.0; themes follow the project license.

## Building

Building requires Rust 1.88 or newer, Cargo, and the tracked `Cargo.lock`. A C
toolchain, `pkg-config` and the Wayland/xkbcommon development headers are
needed for the vendored crates: on Debian/Ubuntu install
`build-essential pkg-config libxkbcommon-dev libwayland-dev`; on Fedora install
`gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel`.

```bash
git clone https://github.com/ziogn/notiHub.git
cd notiHub
cargo build --release --locked -p notihub-daemon -p notihub-cli
```

The binaries are `target/release/notihub`, `target/release/notihubctl` and
`target/release/notihub-setup`. Packaging is described by
`packaging/build-deb.sh` and `packaging/notihub.spec`, and CI notes live in
[docs/notihub/ci.md](docs/notihub/ci.md).

Optional at runtime: `wpctl` (PipeWire) or `pactl` for volume, `brightnessctl`
for the brightness OSD, `canberra-gtk-play`/`paplay`/`pw-play` for sounds, and
the other helpers listed in the [user guide](docs/notihub/USER-GUIDE.md).

## Code

```bash
systemctl --user stop notihub     # free the bus name while developing
cargo run --release --locked -p notihub-daemon
```

Or build once and run `target/release/notihub`. Log level follows
`NOTIHUB_LOG` (`error`, `warn`, `info`, `debug`, `trace`; default `info`).

### Tests

```bash
cargo test --locked --workspace
```

The core suite lives in `crates/notihub-core/tests/` (`tst_model`, `tst_history`,
`tst_config_rules`, `tst_appearance`, `tst_migration`, `tst_golden` with its
fixtures under `fixtures/golden/`). The daemon tests in
`crates/notihub-daemon/tests/` and the CLI tests in
`crates/notihub-cli/tests/` run against a private `dbus-daemon` with a
temporary HOME/XDG tree, so they never touch your session bus or your own
configuration. The extras integration tests in
`crates/notihub-extras/tests/` use mock services and are skipped when
`dbus-daemon` is not installed.

CI runs the suite on pushes to `main` and on pull requests in the Debian and
Fedora containers described in [docs/notihub/ci.md](docs/notihub/ci.md), and the
RPM spec's `%check` runs `cargo test --release --locked -p notihub-core` on
every build.

Almost every case in the suite is a bug that reached a user first — a tagged
notification whose repeats reset the dwell clock and produced a card that could
never expire, a `HistoryLength` read after the file had already been truncated,
a queue that left "+2 more" on screen while four were waiting. If you fix
something in `crates/notihub-core/src/model.rs`, `history.rs`, `rules.rs` or
`sound.rs`, add the case that would have caught it. Those files are where the
decisions are; everything else is drawing.

A few tests wait on real time, because expiry *is* real time. Their margins
are deliberately wide — a test that fails when the machine is busy teaches
people to ignore it.

### By hand

`tools/demo-notifications.sh` walks through the notification behaviours with
`notify-send`: stacking, rate limiting, coalescing, replace-by-tag, action
buttons and urgency. Run it before opening a PR and watch the popups and the
centre. `notihubctl test` sends a shorter set of sample notifications, and
`notihubctl history show` opens the centre so you can inspect the result.

### House rules

- **Every file needs an SPDX header.** `REUSE.toml` covers files that cannot
  carry a comment.
- **Comments explain why, not what.** Several values look arbitrary and are
  not; the comment saying which value was tried and why it failed is the point.
- **Anything Plasma-specific must degrade, not fail.** Check at runtime and log
  at info level. notiHub runs on Hyprland, sway and other wlr-layer-shell
  compositors too.
- **No compatibility aliases for old glassosd names.** Binaries, D-Bus names,
  config paths and environment variables are all renamed; see the
  [migration guide](docs/notihub/MIGRATION.md).
- Licence is GPL-2.0-or-later and cannot change — see [LICENSE](LICENSE) for
  why. The icons in `crates/notihub-ui/icons/` are CC0-1.0.

## Reporting bugs

See the issue templates. The single most common report — "app X's notifications
never arrive" — is usually the
[portal backend](docs/portal-routing.md) rather than a bug.
