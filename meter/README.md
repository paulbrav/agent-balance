# Meter v1 · Read-only quota snapshot

[Issue #13](https://github.com/paulbrav/agent-balance/issues/13) separates
cached observations from panel rendering. The
[adapter](../agent_balance_meter.py) consumes one already collected document
on stdin and emits one anonymous JSON snapshot on stdout. It uses Python
3.11+ and the standard library. It has no account discovery, history access,
HTTP client, subprocess launcher, model calls, writes or administrative
commands. It never imports the balancer.

**Give the panel only the output.** An existing trusted producer can pass
the adapter's output over a one-way pipe or provide a private read-only
snapshot. Keep raw status, cached source files and their directories outside
the panel's access. Never pass a token, login file, proxy configuration or
history to the adapter. A separate file or process on the same user account
alone cannot enforce OS isolation.

The optional [COSMIC applet](applet/README.md) renders these snapshots with a quiet panel indicator. Its synthetic preview works without a collector.

## Try a synthetic example

From the repository root run

```sh
python3 -I -B -c 'import time,json; t=int(time.time()); print(json.dumps(dict(epoch=t, five=20, seven=100, r5=t+300, r7=t+600)))' |
  python3 -I -B agent_balance_meter.py --input cache
```

The example reports 80% remaining in five hours and 0% in the weekly window.
The account label is `Account 01`. The adapter cannot infer model quotas or
routing from those two numbers. The wheel also exposes `agent-balance-meter`.
The existing shell installer and tray are unchanged.

Use the checked-in [healthy](fixtures/healthy.json), [mixed](fixtures/mixed.json)
and [offline](fixtures/offline.json) snapshots directly in a viewer. Start the
demo clock at `generated_at`. [Synthetic inputs](examples.py) use a fixed
clock so the [tests](../tests/test_meter.py) can verify all three outputs.

## Producer contract

| Input mode | Already collected evidence |
| --- | --- |
| `cache` | One Claude usage record with `epoch`, `five`, `seven`, `r5`, `r7` from `usage_to_cache`. |
| `status` | Existing Claude `status --json` shape. Reads only account `usage` and `status`. Uses the measurement's `asof`, never the export time. |
| `observations` | `source` and `accounts` with the field names below. Each window supplies `used_pct` or `remaining_pct`. When both exist they must agree. |

Never run the existing status command from the panel. Its collector
can read account files and histories even on the cache-only path. Ignore
the fleet-level throttle signal proposed in [PR #11](https://github.com/paulbrav/agent-balance/pull/11)
when interpreting individual quotas. A rate-limited probe provides no evidence
that a quota is exhausted.

Claude cache and status conversion are exercised against the actual serializers
with synthetic objects. Legacy collection can flatten absent utilization to zero
even when a reset exists. Treat any legacy zero used as unknown. Normalized
observations may report a genuine measured zero. An expired
or absent login yields `auth_failed`. A limited probe yields `rate_limited`.
Other errors stay `unknown`. Only an explicit disconnected observation or
absent input establishes offline status.

Codex, Antigravity and model-specific observations are **synthetic examples**
of the normalized input. Live provider parity is unverified for all providers.
Do not infer that any provider offers a particular plan, model or window.
Before trusting a real integration, compare contemporaneous cached and
provider-reported percentages, reset times, durations and scopes privately.
Keep any discrepancy visible. No live collection or billing estimate is included.

## Consumer contract

- `schema` is 1. `generated_at`, `observed_at`, `reset_at` and `until` are
  Unix seconds. `source` is `connected`, `offline` or `unknown`. Connected
  means a document was supplied, independent of account health.
- `accounts` contains positional labels `Account 01` through `Account 128`.
  Labels can change when the producer reorders rows. Never use them as
  persistent IDs. `plan` is `standard`, `large` or `unknown`. `status` is
  `ok`, `auth_failed`, `rate_limited`, `offline`, `unknown` or `conflict`.
- Each window identifies `scope`, `duration_s` (positive, up to 31 days),
  `remaining_pct` (0–100 or null), `reset_at`, `observed_at` and `state`.
  Preserve each window separately. Never add or average percentages across
  accounts, plans, models or durations. Equal scope and duration with
  contradictory measurements yields `conflict` and no percentage.
- `fresh` expires when age exceeds `stale_after_s` (90). Disconnected or
  failed observations can show at most a `stale` last-known value. A passed
  reset, missing measurement or invalid percentage gives `unknown`. Null
  means unmeasured. Only a measured zero means exhausted.
- `routing` contains independent entries with `scope`, `observed_at`, `state`
  (`ready`, `cooldown` or `unknown`) and nullable `until`. Missing routing is
  unknown. An expired cooldown gives unknown until a fresh observation.
  A blocked model need not consume the rest of the subscription.
- All three providers allow `all` scope. Additional allowed scopes are
  `opus` and `sonnet` for `claude`, `gpt` for `codex`, and `gemini`, `opus`
  and `sonnet` for `antigravity`. Unavailable scopes stay absent.
- Recompute countdowns, age and expiry locally. Never refresh a timestamp by
  redrawing. The panel must not call the collector or start inference.
  Keep stale estimates visibly marked. When a reset passes, hide the old
  percentage until fresh data arrives.

The CLI accepts at most 1 MiB, 128 accounts, 128 windows per account and
128 routing rows per account. Exit 0 means the projection succeeded. Empty
input returns 1 with an empty offline snapshot. Invalid structure, duplicate
JSON keys or unsupported scopes return 2 with an empty unknown snapshot.
The parser never echoes the input.
