# Native applet decision and walkthrough

**Build a small viewer on libcosmic.** Both candidates have native panel
interfaces and recent maintenance. The adapter would need to replace their
data acquisition and change how the UI represents uncertainty. A separate
viewer preserves the [v1 feed](../../README.md) and leaves the tray and
[its pending health change](https://github.com/paulbrav/agent-balance/pull/11)
alone. A proxy signal never supplies a subscription percentage.

| Reviewed source | Native fit | Input and maintenance cost |
| --- | --- | --- |
| [YapCap at e65937c](https://github.com/TopiCsarno/yapcap/tree/e65937c985941805c65d8f97e473f810b191e830) | COSMIC panel, multiple accounts, model groups and usage bars | Owns provider refresh and [credential storage](https://github.com/TopiCsarno/yapcap/tree/e65937c985941805c65d8f97e473f810b191e830/src/account_storage). Reuse would require bypassing those paths and adapting [runtime state](https://github.com/TopiCsarno/yapcap/blob/e65937c985941805c65d8f97e473f810b191e830/src/shared_state.rs) and its [window model](https://github.com/TopiCsarno/yapcap/blob/e65937c985941805c65d8f97e473f810b191e830/src/model.rs). |
| [COSMIC CodexBar frontend at 406e115](https://github.com/andrew-verde/cosmic-ext-applet-codexbar/tree/406e115f45898519a19ce7d7dd17b621d9aeea2c) | Native popup, account rows, remaining mode and countdowns | Delegates provider access to the [CodexBar CLI](https://github.com/andrew-verde/cosmic-ext-applet-codexbar/blob/406e115f45898519a19ce7d7dd17b621d9aeea2c/src/codexbar.rs). Its usage, configuration and cost commands are outside Meter’s input contract. The three positional windows cannot directly convey all model scopes, independent routes and conflict states. |
| Meter | Native indicator with scrollable details | Maintains one parser and a small popup. Shares neither credential nor account management code. Updating the pinned UI dependency requires repeating this walkthrough. |

## Compatibility check

The comparison exercised the upstream decoders offline in isolation, without
launching either full applet or collecting any provider data. For YapCap the
test used the Serde fields of `SharedRuntimeState` and `AppState`, omitting the
COSMIC settings derive and unrelated UI helpers. For the second frontend it
used the published `parse_usage_json` and payload types. Both accepted a
native control document. Each rejected the same three unmodified fixtures.

- YapCap expected a required `app_state` field.
- CodexBar expected a structured status. Passing only the account array
  still failed. Dropping status from that array yielded 3 healthy, 6 mixed
  and 3 offline rows with **no usage**. Adapting just the wrapper loses
  the values the panel must display.

## Synthetic walkthrough

This is the native preview running in a disposable, headless Wayland
session with an empty home, no live provider state and no network access.
The inputs and timestamps are synthetic. [Build instructions](../README.md)
include the full test command.

![Synthetic Meter preview with separate Claude, Codex and Gemini usage windows](healthy.png)

1. Open `--preview healthy`. The panel button is a single gauge. The first
   account has 80% left for five hours and 58% for seven days. The second
   has a different plan. The third has a three-hour Gemini measurement.
2. Open `--preview mixed`. Opus has 0% and a 21-minute cooldown. The same
   account still shows 65% for its five-hour all-model window. Account 02
   shows stale last-known values. Account 03 has 0% short capacity despite
   its ready route.
3. Scroll down. Gemini capacity is unknown even with a cooldown. Account 05
   reports authentication failure. Account 06 shows conflicting measurements.
4. Open `--preview offline`. Last-known numbers lose their live bars and
   all routes become unknown. Open `--preview missing` for the unavailable
   state with no percentage.

The [tests](../src/tests.rs) advance the clock across freshness, reset and
cooldown boundaries, reject identifying or malformed documents and exercise
private read-only files. No real account, quota operation or inference
request is part of this check.

## Live refresh with a synthetic source

A separate test launched the actual applet entry point under isolated
Sway with a private runtime directory. It used the first healthy example,
changing only the timestamps to put the short window near expiry. Opening
the panel icon created a Wayland popup. One timed redraw changed the short
window to stale while leaving the weekly value fresh. Replacing the input
with malformed JSON produced “Snapshot unavailable” on the next redraw.

A process trace for that run found four read-only opens of the synthetic
file and no IPv4 or IPv6 connection attempts. Desktop appearance and font
helpers ran. No collector, provider CLI or inference worker ran. This
demonstrates the popup and file reader on the test compositor. It does
not certify a production COSMIC session or access controls on a real host.

## COSMIC panel

A separate disposable Pop!_OS 26.04 compositor and cosmic-panel 1.12.0 hosted
the applet directly. The synthetic popup opened from its indicator and
scrolled to all six example accounts. The panel remained usable while another
applet was active. This verifies native panel fit with a fixed demo feed.
The test did not enroll any accounts, read provider histories or modify
a workstation panel.
