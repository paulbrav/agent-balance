"""Read one supplied cache document from stdin. Emit only Meter v1 public fields."""

from __future__ import annotations

import argparse
import json
import math
import sys
import time

STALE_AFTER_S = 90  # Mirrors the tray's age threshold. Never extend on redraw.
MAX_BYTES = 1 << 20
SCOPES = {
    "claude": ("all", "opus", "sonnet"),
    "codex": ("all", "gpt"),
    "antigravity": ("all", "gemini", "opus", "sonnet"),
}
STATUSES = ("ok", "auth_failed", "rate_limited", "offline", "unknown", "conflict")
LEGACY = {
    "expired": "auth_failed",
    "nologin": "auth_failed",
    "limited": "rate_limited",
    "no data yet": "unknown",
    "error": "unknown",
}


def _epoch(value: object) -> int | None:
    if (type(value) is int or type(value) is float) and 0 < value < 253402300800:
        return int(value) or None
    return None


def _percent(value: object) -> float | None:
    if (type(value) is int or type(value) is float) and 0 <= value <= 100:
        return float(value)
    return None


def _rows(value: object) -> list[dict]:
    if not isinstance(value, list) or len(value) > 128:
        raise ValueError
    rows: list[dict] = []
    for item in value:
        if not isinstance(item, dict):
            raise ValueError
        rows.append(item)
    return rows


def _legacy(row: dict) -> dict:
    """Project a cached Claude status row. Ignore names, paths and fleet metrics."""
    usage, word = row.get("usage"), row.get("status")
    if usage is None:
        status = LEGACY.get(word, "unknown")
        usage = {}
    elif isinstance(usage, dict) and word is None:
        status = "ok"
    else:
        usage, status = {}, "conflict"
    windows = []
    for key, reset, duration in (("five", "r5", 18000), ("seven", "r7", 604800)):
        used = usage.get(key)
        at = usage.get(reset)
        # A missing utilization is flattened to zero even with a reset time.
        # Only an independently present window can establish full capacity.
        if at == 0:
            at = None
        if used == 0:
            used = None
        windows.append(
            dict(
                scope="all",
                duration_s=duration,
                used_pct=used,
                reset_at=at,
                observed_at=usage.get("asof"),
            )
        )
    return dict(provider="claude", status=status, windows=windows)


def _window(row: dict, now: int, available: bool) -> dict:
    duration = row.get("duration_s")
    if type(duration) is not int or not 0 < duration <= 31 * 86400:
        raise ValueError
    seen = _epoch(row.get("observed_at"))
    reset = _epoch(row.get("reset_at"))
    used = _percent(row.get("used_pct"))
    remaining = _percent(row.get("remaining_pct"))
    state = "unknown"
    if "used_pct" in row and "remaining_pct" in row:
        if used is None or remaining is None or not math.isclose(used + remaining, 100):
            state = "conflict"
    elif used is not None:
        remaining = 100 - used
    if seen is None or seen > now:
        seen = None
    if (
        state != "conflict"
        and remaining is not None
        and seen is not None
        and (row.get("reset_at") is None or (reset and now < reset <= seen + duration))
    ):
        state = "fresh" if available and now - seen <= STALE_AFTER_S else "stale"
    return dict(
        scope=row["scope"],
        duration_s=duration,
        remaining_pct=remaining if state in ("fresh", "stale") else None,
        reset_at=reset if seen and reset and now < reset <= seen + duration else None,
        observed_at=seen,
        state=state,
    )


def _route(row: dict, now: int, connected: bool) -> dict:
    seen = _epoch(row.get("observed_at"))
    until = _epoch(row.get("until"))
    state = "unknown"
    if seen and connected and 0 <= now - seen <= STALE_AFTER_S:
        if row.get("state") == "cooldown" and until and until > now:
            state = "cooldown"
        elif row.get("state") == "ready" and row.get("until") is None:
            state = "ready"
    return dict(
        scope=row["scope"],
        state=state,
        until=until if state == "cooldown" else None,
        observed_at=seen if seen and seen <= now else None,
    )


def _account(index: int, row: dict, now: int, connected: bool) -> dict:
    provider = row.get("provider")
    plan = row.get("plan", "unknown")
    status = row.get("status", "unknown")
    if provider not in SCOPES:
        raise ValueError
    if plan not in ("standard", "large"):
        plan = "unknown"
    if status not in STATUSES:
        status = "unknown"

    windows: dict[tuple[str, int], dict] = {}
    for raw in _rows(row.get("windows", [])):
        if raw.get("scope") not in SCOPES[provider]:
            raise ValueError
        window = _window(raw, now, connected and status == "ok")
        key = window["scope"], window["duration_s"]
        if key in windows and windows[key] != window:
            window.update(
                state="conflict", remaining_pct=None, reset_at=None, observed_at=None
            )
        windows[key] = window

    routes: dict[str, dict] = {}
    for raw in _rows(row.get("routing", [])):
        if raw.get("scope") not in SCOPES[provider]:
            raise ValueError
        route = _route(raw, now, connected and status != "offline")
        scope = route["scope"]
        if scope in routes and routes[scope] != route:
            route.update(state="unknown", until=None, observed_at=None)
        routes[scope] = route

    if status == "ok" and any(w["state"] == "conflict" for w in windows.values()):
        status = "conflict"
    elif status == "ok" and not any(
        w["remaining_pct"] is not None for w in windows.values()
    ):
        status = "unknown"
    return dict(
        label=f"Account {index:02d}",
        provider=provider,
        plan=plan,
        status=status,
        windows=list(windows.values()),
        routing=list(routes.values()),
    )


def snapshot(document: dict, *, kind: str, now: int) -> dict:
    """Pure projection. No imports from the collector, account discovery or probes."""
    if not isinstance(document, dict) or type(now) is not int or _epoch(now) is None:
        raise ValueError
    source = "connected"
    if kind == "status":
        accounts = [_legacy(r) for r in _rows(document.get("accounts"))]
    elif kind == "cache":
        # Single agent-balance usage_to_cache() record, already supplied by caller.
        if "epoch" not in document or not {"five", "seven"} & document.keys():
            raise ValueError
        accounts = [_legacy(dict(usage={**document, "asof": document["epoch"]}))]
    elif kind == "observations":
        source = document.get("source")
        if source not in ("connected", "offline", "unknown"):
            raise ValueError
        accounts = _rows(document.get("accounts"))
    else:
        raise ValueError
    return dict(
        schema=1,
        generated_at=now,
        stale_after_s=STALE_AFTER_S,
        source=source,
        accounts=[
            _account(i, row, now, source == "connected")
            for i, row in enumerate(accounts, 1)
        ],
    )


def _unique(pairs: list[tuple[str, object]]) -> dict:
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--input", required=True, choices=("status", "cache", "observations")
    )
    args = parser.parse_args()
    try:
        data = sys.stdin.buffer.read(MAX_BYTES + 1)
    except OSError:
        data = b""
    now = int(time.time())
    try:
        if len(data) > MAX_BYTES:
            raise ValueError
        doc = json.loads(data.decode("utf-8"), object_pairs_hook=_unique)
        result = snapshot(doc, kind=args.input, now=now)
        code = 0
    except (TypeError, ValueError, RecursionError):
        # Never forward parser errors, raw account data or a fabricated zero.
        offline = len(data) <= MAX_BYTES and not data.strip()
        result = snapshot(
            {"source": "offline" if offline else "unknown", "accounts": []},
            kind="observations",
            now=now,
        )
        code = 1 if offline else 2
    print(json.dumps(result, allow_nan=False))
    return code


if __name__ == "__main__":
    sys.exit(main())
