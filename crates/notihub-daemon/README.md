# notihub-daemon — Stage 1 daemon and UI contract

`notihub-daemon` (lib `notihub_daemon`) is the stage-1 notiHub daemon: it owns the
session D-Bus notification service, the xdg-desktop-portal notification backend,
the notiHub control interface, timers, watchers, job-progress bridge, sound
playback and the read-only UI snapshot / action API consumed by `notihub-ui`.
The final `notihub` binary is assembled by the lead in `src/bin/notihub.rs` +
`src/adapter.rs`; both files are lead-owned and not part of the daemon contract
below. `src/lib.rs` exports them as `pub mod adapter` and
`pub fn run_daemon_binary() -> i32` for the default headless entry point.

## Modules

| File | Responsibility |
| --- | --- |
| `src/daemon.rs` | `Daemon::start(DaemonConfig)`, own tokio runtime/thread, migration, name registration, ready notification, shutdown, `run_daemon_binary` |
| `src/dbus_notify.rs` | `org.freedesktop.Notifications` object (`Notify`, `CloseNotification`, `GetCapabilities`, `GetServerInformation`, KDE `Inhibit`/`UnInhibit`, `Inhibited` property) |
| `src/dbus_portal.rs` | `org.freedesktop.impl.portal.Notification` v2 backend (or v1 relay when notifications are disabled) |
| `src/portal_relay.rs` | v1 relay mode: forwards portal calls to the desktop's `org.freedesktop.Notifications` when this daemon does not serve notifications |
| `src/dbus_control.rs` | `org.notihub.Control` on `org.notihub.Daemon` `/Control` (all `glassosdctl` methods) |
| `src/handle.rs` | `DaemonHandle`, shared state mutations, event-to-signal dispatch, `UISnapshot` builder, all UI actions |
| `src/state.rs` | internal `Shared`/`State` (never exposed mutably to the GUI), config load/apply, portal entries, legacy hints |
| `src/settings.rs` | `DaemonConfig`, `DaemonSettings`, `Modules` switches, path resolution |
| `src/wire.rs` | notification wire sanitising/limits, hint parsing, image conversion, desktop-entry lookup |
| `src/watchers.rs` | ScreenSaver lock polling, PowerManagement.Inhibit busy polling, `NameOwnerChanged` inhibition cleanup |
| `src/jobs.rs` | KJobViewer (`org.kde.JobViewServer`/`JobViewV3`) and Unity `LauncherEntry` monitor → transfer notifications/jobs |
| `src/log.rs` | stderr + `~/.cache/notihub/notihub.log` (2 MiB rotation), privacy-safe logging |
| `src/ui.rs` | `UISnapshot`, `Ui*` types, `UiEvent` |
| `src/adapter.rs`, `src/bin/notihub.rs` | lead-owned UI/OSD/Lock/Tray/Shortcuts glue and binary (do not edit from daemon code) |

## Rust API (stable for stage 2 UI)

```rust
pub fn Daemon::start(cfg: DaemonConfig) -> Result<Daemon, DaemonError>;
pub fn Daemon::handle(&self) -> DaemonHandle;   // Clone + Send + Sync + 'static
pub fn Daemon::is_ready(&self) -> bool;
pub fn Daemon::shutdown(&mut self);             // idempotent; Drop also stops
```

`Daemon::start` creates its own multi-thread tokio runtime on a named thread, so
it does **not** need a caller runtime and can be called from sync or async code.
`DaemonError::{AlreadyRunning, NameTaken(String), Bus(String)}`:

* another notiHub process owns `org.notihub.Daemon` → `AlreadyRunning` (non-zero exit from the binary);
* another process owns `org.freedesktop.Notifications` → `NameTaken("org.freedesktop.Notifications")` (explicit error, no silent idle daemon);
* name registration happens **before** readiness is signalled; `GetServerInformation` is answerable as soon as `handle.is_ready()` is true. UI initialisation is not on that path.

### `DaemonHandle` — observation

| Method | Purpose |
| --- | --- |
| `snapshot() -> UISnapshot` | Complete immutable UI view (below) |
| `subscribe() -> watch::Receiver<u64>` | Revision counter; any state change bumps it; `.changed().await` works with iced's tokio runtime |
| `events() -> broadcast::Receiver<UiEvent>` | Discrete events (`SnapshotChanged`, `NotificationClosed`, `ActionInvoked`, `Replied`, `ActivationToken`, `SoundWanted`, `DoNotDisturbChanged`, `InhibitedChanged`, `HistoryChanged`, `LegacyHintsChanged`, `ConfigReloaded`, `SnoozeChanged`, `JobsChanged`, `OsdChanged`) |
| `is_ready()`, `wait_ready().await`, `version()` | Startup/service info |
| `changed().await` | Convenience wrapper over the revision watch |

`UISnapshot` contains: `revision`, `version`, `ready`; displayed notifications
`notifications: Vec<UiNotification>` (ordered, with id, app/icon, summary/body
(lock-privacy filtered) plus `raw_summary`/`raw_body`, actions, inline-reply
fields, urgency/category/stack tags, progress, timeout/when, default-action flag,
icon source `image://notifyimage/{id}` / `image://icon/{icon}`); `waiting_count`,
`hidden_count`; flags `do_not_disturb`, `inhibited`, `screen_locked`,
`busy_quiet`, `quiet`, `user_idle`, `hover_pause`; `history: UiHistory` (panel
open, search/group filter, match/unread/total, sorted `rows` with header/entry
fields and icon source); `config: UiConfigState` (paths, writable, language,
effective `values`, `user_values`, revision); `legacy_hints: Vec<LegacyHint>`;
`snoozed_count`, `snoozed: Vec<UiSnoozed>`; `jobs: Vec<UiJob>`; `osd: Option<UiOsd>`.

Images are fetched on demand: `notification_image(id) -> Option<ImageData>`,
`history_image(row) -> Option<ImageData>`.

### `DaemonHandle` — actions

All methods take `&self`, are callable from non-tokio threads, mutate the state
machine only through its methods, and then bump the revision / emit events.

| Area | Methods |
| --- | --- |
| Notification cards | `dismiss(id)`, `close(id)`, `dismiss_all()`, `invoke_action(id, key)`, `default_action(id)`, `activate(id, key, token)`, `reply(id, text)` / `send_reply`, `snooze(id, Option<minutes>) -> Option<wake_at_ms>`, `cancel_snooze(index)`, `set_hovered(Option<id>)` |
| DND / idle | `set_dnd(bool) -> bool`, `toggle_dnd() -> bool`, `do_not_disturb()`, `set_user_idle(bool)` (Wayland idle integration is supplied by the UI/compositor; default false) |
| History centre | `open_history()`, `hide_history()`, `toggle_history()`, `set_history_panel(open)`, `set_panel_open(open)`, `history_search(text)`, `history_clear_filter()`, `history_set_group_filter(Option<&str>)`, `history_show_group(key, with_settings)`, `history_toggle_group(key)`, `history_clear_group(key)`, `history_remove(row)`, `history_clear()`, `history_mark_read()`, `history_activate(row)` (`default` action for live cards, `gio launch` for desktop entries) |
| Config | `set_config_value(group, key, value) -> Result<(), String>`, `delete_config_key(section, key) -> Result<(), String>`, `config_reload()`, `test_notification() -> u32`, `config_restart() -> bool` (`systemctl --user restart notihub.service`), plus `config_reload` on mtime change when enabled |
| Legacy notices | `legacy_hints()`, `dismiss_legacy_hint(id)` (persisted to `~/.config/notihub/legacy-hints.json`) |
| OSD actions (adapter/UI driven) | `show_osd(kind, icon, text, value, max, sound)`, `clear_osd()` / `hide_osd()`, `osd()`, `volume_changed(percent, max)`, `microphone_volume_changed(percent)`, `brightness_changed(percent)`, `keyboard_brightness_changed(percent)`, `show_text_osd(icon, text)`, `show_progress_osd(icon, value, max)` |
| Job bridge | `update_job(UiJob)`, `remove_job(path)`, `jobs()` |
| Lifecycle | `shutdown()` |

`set_config_value` passes unknown keys through as strings, validates known keys
through `notihub_core::notifyconfig::normalise_value`, writes the user file, then
reloads and applies config atomically. `UiConfigState.values` contains effective
values plus runtime `DoNotDisturb`.

## D-Bus contract

### `org.freedesktop.Notifications` at `/org/freedesktop/Notifications`

* `GetCapabilities() -> as`: `body`, `body-markup`, `actions`, `icon-static`,
  `persistence`, `x-kde-display-appname`, `x-dunst-stack-tag`,
  `x-canonical-private-synchronous`, `inline-reply`.
* `GetServerInformation() -> (ssss)`: `("notiHub", "notihub", "1.0.0", "1.2")`
  (rebranded from the C++ `glassosd/glassosd/0.1/1.2`; version comes from
  `notihub_core::VERSION`).
* `Notify(app_name, replaces_id, app_icon, summary, body, actions, hints, expire_timeout) -> u32`.
  Limits: summary 1024 chars, body 64 KiB chars, 8 drawn actions; markup is
  sanitised to the `b/i/u/a/img/br` whitelist; `file:` icon URIs are resolved;
  `replaces_id` is honoured only for live non-portal ids; hints handled:
  `urgency`, `x-kde-reply-placeholder-text`, `x-kde-reply-submit-button-text`,
  `value` (clamped 0..100), `transient`, `category`, `desktop-entry`,
  `x-dunst-stack-tag` / `x-canonical-private-synchronous`, image data hints
  (`image-data`/`image_data`/`icon_data`), `image-path`/`image_path`,
  `inline-reply` via an action key. Missing appName/icon are completed from the
  desktop entry. Rules run before display; rule commands do not use a shell and
  receive `NOTIHUB_APP/SUMMARY/BODY/CATEGORY/URGENCY/ID/DESKTOP_ENTRY` plus
  `%a %s %b %c %u %i` expansion. Snooze rules do not show a card; history is
  written unless `transient`; an empty summary+body closes with reason 1.
* `CloseNotification(u32)` → `NotificationClosed(id, 3)`.
* KDE extras: `Inhibit(desktop_entry, reason, hints) -> cookie`, `UnInhibit(cookie)`
  (only the caller that owns the inhibition may release it; inhibitions are
  dropped when the caller leaves the bus), read-only property `Inhibited` with
  `org.freedesktop.DBus.Properties.PropertiesChanged` on flag changes.
* Signals: `NotificationClosed(u32, u32)`, `ActionInvoked(u32, s)`,
  `NotificationReplied(u32, s)`, `ActivationToken(u32, s)`.

### Portal backend `org.freedesktop.impl.portal.desktop.notihub`

Path `/org/freedesktop/portal/desktop`, interface
`org.freedesktop.impl.portal.Notification`.

* Direct mode (default; notifications served by this daemon and `Portal=true`):
  `version:u = 2`, `SupportedOptions = {"category": ["im.received"],
  "button-purpose": ["im.reply-with-text"]}`; methods
  `AddNotification(app_id, id, props)`, `RemoveNotification(app_id, id)`;
  signal `ActionInvoked(app_id, id, action, params)`; only the live owner of
  `org.freedesktop.portal.Desktop` may call (else `AccessDenied`); portal ids
  carry bit 31 (`0x8000_0000`); `show-as-new`, `tray`, `persistent`,
  `hide-on-lockscreen`/`hide-content-on-lockscreen`, `default-action[-target]`,
  `buttons` with collision remapping `action#N` (N from 2) and
  `purpose=im.reply-with-text` inline reply; icon kinds `themed`/`bytes`/
  `file-descriptor` (≤8 MiB, stored ≤512 px); sounds cached under
  `$XDG_CACHE_HOME/notihub/portal-sounds` (newest 64 kept); `app.*` actions are
  forwarded to `org.freedesktop.Application.ActivateAction` on the app bus name.
* Relay mode (started with `[Modules] Notifications=false` or
  `[Notifications] Enabled=false`): daemon does **not** own
  `org.freedesktop.Notifications`; the portal backend exposes v1 and forwards
  calls to the current desktop notification service, translating
  `ActionInvoked`/`ActivationToken`/`NotificationClosed` back.
* `Portal=false` disables the direct backend (no portal name is acquired).

### Control `org.notihub.Daemon` at `/Control`, interface `org.notihub.Control`

`Version() -> s` (`1.0.0`), `DismissAll() -> i`, `ToggleHistory()`,
`ShowHistory()`, `Search(s)`, `HideHistory()`, `ToggleDoNotDisturb() -> b`,
`SetDoNotDisturb(b)`, `DoNotDisturb() -> b`, `VolumeChanged(i,i)`,
`MicrophoneVolumeChanged(i)`, `BrightnessChanged(i)`,
`KeyboardBrightnessChanged(i)`, `ShowText(s,s)`, `ShowProgress(s,i,i)`,
`Hide()`, `Reload()`. `org.glassosd.*` names are not provided. The old
`glassosdctl` command set maps 1:1; config editing remains a local CLI operation
(edit `notihubrc`, then `Reload`).

## Config, modules and paths

* User config `~/.config/notihubrc` (legacy `~/.config/glassosdrc` is only read
  during migration); system config `/etc/xdg/notihubrc`.
* Data: `~/.local/share/notihub/{history.json,snoozed.json,themes/}`; cache
  `~/.cache/notihub/`; log `~/.cache/notihub/notihub.log`.
* Startup-only `[Modules]`: `Notifications`, `NotificationCentre`, `Osd`,
  `LockKeys`, plus `[Notifications] Enabled`; changing them requires a restart.
* `[Notifications]` keys parsed: `Limit`, `IndicateHidden`, `IdleThresholdMs`,
  `CoalesceThreshold`, `CoalesceWindowMs`, `DoNotDisturb`, `TimeoutLow`,
  `Timeout` (normal), `TimeoutCritical`, `HoverPause`, `AutoCollapseOver`,
  `HistoryLength`, `NewestFirst` (default `false`), `QuietWhileBusy`,
  `LockscreenPrivacy` (`hide`/`hide-content`), `SnoozeMinutes`, `JobProgress`,
  `AppProgress`, `Portal`, `Language`, `Focus`; `[Sounds]` `Enabled`, `Osd`,
  `OsdSound`.
* Migration: one-time on startup via `notihub_core::migration::migrate_current`
  (copy, never overwrite, old files untouched). Failures are logged with
  source/destination paths and never block startup; summaries contain counts and
  paths only, never notification bodies, rules or config contents.
* Legacy notices (`/etc/xdg/glassosdrc`, legacy portals routing) are returned
  in `UISnapshot.legacy_hints`; dismissal persists in
  `~/.config/notihub/legacy-hints.json` and never writes system/old paths.

## Logging and privacy

`log.rs` writes stderr and `~/.cache/notihub/notihub.log` (rotated at 2 MiB to
`notihub.log.1`). Level follows `NOTIHUB_LOG` (default `info`); `zbus` INFO spans
can be noisy, so `NOTIHUB_LOG=warn` is recommended for production. Daemon code
never logs notification bodies, rule commands or config values; migration logs
paths and counts only. Tests assert this.

## Tests and verification

All integration tests spawn a **private** `dbus-daemon` and use temporary
`HOME`/`XDG_CONFIG_HOME`/`XDG_DATA_HOME`/`XDG_CACHE_HOME`/`XDG_RUNTIME_DIR`.
They never connect to the real session bus, never read/write the user's real
config, and never signal any existing `glassosd`/`notihub` process. Each test
owns its daemon(s) through `Daemon::shutdown`/Drop, which also kills test child
bus processes.

Recorded runs (2026-01-01, workspace `/home/ziogn/vsprojects/glassosd`):

```text
$ cargo test -p notihub-daemon
EXIT 0
  control_state.rs: 7 passed; 0 failed   (control/DND/history/legacy hints,
    Inhibit ownership+PropertiesChanged, snooze rule/handle/past wake, OSD +
    auto-hide, rule env+args, lock/busy watchers, Send+Sync assertion)
  dbus_notify.rs:   4 passed; 0 failed   (server info/capabilities/notify+close,
    actions/activation token/inline reply/signals, hints/markup/limits/replaces,
    Inhibit/UnInhibit/property + service-owner cleanup)
  migration.rs:     1 passed; 0 failed   (copy-once, old files kept, failure does
    not block startup, no private content in log)
  portal.rs:        3 passed; 0 failed   (v2 direct translation/caller gate/
    signals, v1 relay via fake desktop service, notifications disabled)
  doc tests:        1 passed

$ cargo build -p notihub-daemon
EXIT 0
```

Focused reruns used during development: `cargo test -p notihub-daemon --test portal`
(3 passed), `--test control_state` (7 passed), `--test dbus_notify` (4 passed),
`--test migration` (1 passed). The binary smoke test in a private bus verified
`GetServerInformation`, `GetCapabilities`, `Notify`, `Control.Version`,
`DismissAll`, `ToggleDoNotDisturb`, portal v2 property and `Inhibit`; see
`tests/dbus_notify.rs` and `tests/control_state.rs` for the automated versions.

## Known limitations / unverified

* **KJobViewer / Unity LauncherEntry**: `jobs.rs` implements the monitor and
  tracker (job request/reply/update/terminate, launcher entry updates), but no
  test covers it end-to-end against real KJobViewer/Unity services; it degrades
  quietly when no service or monitoring permission is available. Job summaries
  are fixed English strings in the daemon bridge.
* **Sound**: notification/OSD sound selection and player spawning use
  `notihub_core::sound` and cached `canberra-gtk-play`/`paplay`/`pw-play`; no
  automated test asserts audible output or real device playback. Missing
  players/files are silent, and `DaemonConfig.enable_sound=false` disables it.
* **Idle**: Wayland ext-idle-notify is not consumed by the daemon;
  `snapshot.user_idle` stays false unless the UI/compositor calls
  `DaemonHandle::set_user_idle(true)`.
* **Watchers**: tested against fake `org.freedesktop.ScreenSaver` and
  `org.freedesktop.PowerManagement.Inhibit` services on the private bus, not
  against real Plasma/desktop implementations. Absent services log a one-time
  info/degradation message.
* **Portal relay mode**: tested with a fake `org.freedesktop.Notifications`
  owner on the private bus; not tested with a real xdg-desktop-portal.
* **Out of scope (not implemented)**: MPRIS, SNI/StatusNotifier tray,
  KGlobalAccel hotkeys, lock-key OSD, KDE ScreenBrightness, listening for
  external OSD sources, `org.kde.NotificationItem` extras beyond
  `Inhibit`/`UnInhibit`/`Inhibited`, control-centre system data (volume/
  brightness/network/power/rfkill/tray), and `org.glassosd.*` names.

## Deviations from notihub-core / C++ noted during implementation

* `notihub_core::rules::rule_environment` returns `NOTIHUB_APP` plus bare
  `SUMMARY/BODY/CATEGORY/URGENCY/ID/DESKTOP_ENTRY` (core bug). The daemon
  normalises every key to the `NOTIHUB_*` namespace in `handle::spawn_plan`;
  core was not modified.
* `[Notifications] NewestFirst` defaults to `false` (matches PRD E8 and core
  `notifyconfig`), whereas the C++ source default was `true`.
* Server info is rebranded to `notiHub/notihub/1.0.0`; caps list matches C++.
* Notification sound/rule commands use the `NOTIHUB_*` environment and
  notihub-prefixed paths instead of `GLASSOSD_*` / glassosd paths.
