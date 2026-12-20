"""No real accounts, user files, proxy, histories or network are used here."""

import json
import socket
import subprocess
import sys
from pathlib import Path

import pytest

import agent_balance as ab
import agent_balance_meter as meter
from meter.examples import EXAMPLES, NOW, account, route, window

ROOT = Path(__file__).resolve().parents[1]


def observations(*accounts, now=NOW, source="connected"):
    return meter.snapshot(
        {"source": source, "accounts": list(accounts)}, kind="observations", now=now
    )


def one(windows, routes=(), status="ok", **kwargs):
    return observations(
        account("claude", "standard", windows, list(routes), status), **kwargs
    )["accounts"][0]


@pytest.mark.parametrize("name", EXAMPLES)
def test_panel_contract(name):
    fixture = ROOT / "meter" / "fixtures" / f"{name}.json"
    snapshot = meter.snapshot(EXAMPLES[name], kind="observations", now=NOW)
    assert snapshot == json.loads(fixture.read_text())


def test_project_actual_cache_shape_and_uncertain_zero():
    usage = ab.Usage(35.5, 0, NOW + 200, 0, NOW - 2)
    projected = meter.snapshot(ab.usage_to_cache(usage), kind="cache", now=NOW)
    short, week = projected["accounts"][0]["windows"]
    assert short == {
        "scope": "all",
        "duration_s": 18000,
        "remaining_pct": 64.5,
        "reset_at": NOW + 200,
        "observed_at": NOW - 2,
        "state": "fresh",
    }
    assert week["state"] == "unknown"
    assert week["remaining_pct"] is None
    assert week["reset_at"] is None


def test_project_status_contract_without_names_ids_or_fleet_signals():
    sentinel = "PRIVATE-SENTINEL"
    status = ab.StatusSnapshot(
        now=NOW,
        root=Path(sentinel),
        accounts=[
            ab.StatusAccount(
                sentinel, sentinel, True, ab.Usage(0, 100, NOW + 300, NOW + 600, NOW)
            )
        ],
        pool=Path(sentinel),
        pool_exists=True,
        installed=sentinel,
        last_swap_epoch=NOW,
        timer=sentinel,
        recent_swaps=[sentinel],
        claude_version=ab.ClaudeVersion(sentinel, sentinel, False),
        metrics={"throttle_events": {"recent": 4}, "secret": sentinel},
    )
    document = ab.snapshot_to_json(status)
    # PR #11 health describes fleet throttling. It never supplies a quota.
    document["health"] = {"state": "throttled", "label": sentinel}
    document["accounts"][0]["token"] = sentinel
    projected = meter.snapshot(document, kind="status", now=NOW)
    assert sentinel not in json.dumps(projected)
    (row,) = projected["accounts"]
    assert row["label"] == "Account 01"
    assert row["plan"] == "unknown"
    assert row["routing"] == []
    assert [w["remaining_pct"] for w in row["windows"]] == [None, 0]


@pytest.mark.parametrize(
    ("word", "expected"),
    [
        ("expired", "auth_failed"),
        ("nologin", "auth_failed"),
        ("limited", "rate_limited"),
        ("error", "unknown"),
        ("no data yet", "unknown"),
        ("private data", "unknown"),
    ],
)
def test_legacy_unavailable_is_not_exhaustion(word, expected):
    data = {"accounts": [{"status": word, "usage": None}]}
    row = meter.snapshot(data, kind="status", now=NOW)["accounts"][0]
    assert row["status"] == expected
    assert all(w["remaining_pct"] is None for w in row["windows"])
    assert "private data" not in json.dumps(row)


def test_conflicting_status_and_usage_never_look_healthy():
    data = {"accounts": [{"status": "limited", "usage": {"five": 100, "asof": NOW}}]}
    row = meter.snapshot(data, kind="status", now=NOW)["accounts"][0]
    assert row["status"] == "conflict"
    assert not any(w["remaining_pct"] is not None for w in row["windows"])


@pytest.mark.parametrize(
    ("provider", "scope"),
    [
        ("claude", "sonnet"),
        ("codex", "gpt"),
        ("antigravity", "gemini"),
    ],
)
def test_multiple_windows_and_model_only_cooldown(provider, scope):
    inputs = [
        window(5, 3000),
        window(80, 20000, 168),
        window(100, 1700, 3, scope),
        window(0, 50000, 168, scope),
    ]
    other = account(provider, "large", [window(51, 4000, 2)], [])
    first, second = observations(
        account(provider, "standard", inputs, [route(), route(scope, 360)]), other
    )["accounts"]
    assert first["provider"] == second["provider"] == provider
    assert first["plan"] != second["plan"]
    assert first["label"] != second["label"]
    assert [w["remaining_pct"] for w in first["windows"]] == [95, 20, 0, 100]
    assert second["windows"][0]["remaining_pct"] == 49
    assert first["routing"][0]["state"] == "ready"
    assert first["routing"][1] == {
        "state": "cooldown",
        "scope": scope,
        "until": NOW + 360,
        "observed_at": NOW - 12,
    }


def test_reported_remaining_is_compared_to_cached_utilization():
    explicit = window(20, 1000)
    assert one([explicit | {"remaining_pct": 80}])["windows"][0]["remaining_pct"] == 80
    for samples in (
        [explicit | {"remaining_pct": 20}],
        [explicit, window(21, 1000)],
        [explicit, window(20, 1001)],
    ):
        result = one(samples)
        assert result["status"] == "conflict"
        assert result["windows"][0]["state"] == "conflict"
        assert result["windows"][0]["remaining_pct"] is None
    assert len(one([explicit, explicit])["windows"]) == 1


def test_status_and_routing_do_not_create_or_spend_capacity():
    window_ok = [window(0, 3600)]
    limited = one(window_ok, [route("opus", 30)])
    assert limited["windows"][0]["remaining_pct"] == 100
    assert limited["routing"][0]["state"] == "cooldown"
    spent = one([window(100, 3600)], [route()])
    assert spent["windows"][0]["remaining_pct"] == 0
    assert spent["routing"][0]["state"] == "ready"
    assert one([], [route()])["status"] == "unknown"
    assert one([], [route(), route("all", 30)])["routing"][0]["state"] == "unknown"


@pytest.mark.parametrize("age,state", [(90, "fresh"), (91, "stale"), (-1, "unknown")])
def test_staleness_and_future_clock(age, state):
    entry = one([window(80, 3000, age=age)])["windows"][0]
    assert entry["state"] == state
    assert entry["remaining_pct"] == (20 if age >= 0 else None)


@pytest.mark.parametrize("bad", [True, None, -1, 101, "50", float("inf"), float("nan")])
def test_invalid_capacity_is_unknown(bad):
    row = one([window(bad, 3000)])
    assert row["windows"][0]["remaining_pct"] is None
    assert row["status"] == "unknown"


def test_redraw_is_passive_and_does_not_replenish_or_extend_validity(monkeypatch):
    def forbidden(*args, **kwargs):
        pytest.fail("passive redraw attempted I/O")

    for obj, name in (
        (socket, "socket"),
        (subprocess, "Popen"),
        (Path, "open"),
        (ab, "gather_status"),
        (ab, "fetch_usage"),
        (ab, "read_oauth"),
        (ab, "gather_metrics"),
        (ab, "tick"),
    ):
        monkeypatch.setattr(obj, name, forbidden)
    rows = [window(100, 100)]
    routes = [route("opus", 20)]
    for delta in range(0, 120):
        data = one(rows, routes, now=NOW + delta)
        usage = data["windows"][0]
        assert usage["observed_at"] == NOW - 20
        assert usage["remaining_pct"] == (0 if delta < 100 else None)
        expected = "fresh" if delta <= 70 else "stale" if delta < 100 else "unknown"
        assert usage["state"] == expected
        assert data["routing"][0]["state"] == ("cooldown" if delta < 20 else "unknown")


def test_offline_source_can_only_show_last_known_capacity():
    row = one([window(16, 1000)], [route()], source="offline")
    assert row["windows"][0]["state"] == "stale"
    assert row["windows"][0]["remaining_pct"] == 84
    assert row["routing"][0]["state"] == "unknown"
    assert observations(source="offline")["accounts"] == []


def cli(raw):
    return subprocess.run(
        [
            sys.executable,
            "-I",
            "-B",
            str(ROOT / "agent_balance_meter.py"),
            "--input",
            "observations",
        ],
        input=raw,
        capture_output=True,
        check=False,
    )


@pytest.mark.parametrize(
    "raw,code,source",
    [
        (b"", 1, "offline"),
        (b"private sentinel", 2, "unknown"),
        (b'{"source":"connected","accounts":[],"accounts":[]}', 2, "unknown"),
        pytest.param(b"x" * (meter.MAX_BYTES + 1), 2, "unknown", id="oversized"),
        pytest.param(b" " * (meter.MAX_BYTES + 1), 2, "unknown", id="large-spaces"),
        (
            b'{"source":"connected","accounts":[{"provider":"private sentinel"}]}',
            2,
            "unknown",
        ),
    ],
)
def test_cli_failure_output_is_sanitized(raw, code, source):
    result = cli(raw)
    assert result.returncode == code
    assert not result.stderr
    assert b"private sentinel" not in result.stdout
    doc = json.loads(result.stdout)
    assert doc["source"] == source and doc["accounts"] == []


def test_cli_discards_all_unapproved_fields():
    secret = "private sentinel"
    sample = account("codex", secret, [window(30, 300) | {"token": secret}], [])
    raw = {
        "source": "connected",
        "accounts": [sample | {"label": secret, "email": secret}],
    }
    result = cli(json.dumps(raw).encode())
    assert result.returncode == 0
    assert secret not in result.stdout.decode()
    assert json.loads(result.stdout)["accounts"][0]["plan"] == "unknown"


@pytest.mark.parametrize(
    "change",
    [
        {"scope": "private sentinel"},
        {"duration_s": 0},
        {"duration_s": True},
        {"duration_s": 32 * 86400},
    ],
)
def test_reject_unrecognized_dimensions(change):
    with pytest.raises(ValueError):
        one([window(40, 600) | change])


def test_future_or_expired_reset_does_not_imply_replenishment():
    for delta in (-10, 3600 * 6):
        sample = one([window(50, delta)])["windows"][0]
        assert sample["state"] == "unknown"
        assert sample["remaining_pct"] is None


def test_redraw_cannot_extend_a_route_past_observation_age():
    result = one([window(20, 300)], [route("opus", 500)], now=NOW + 80)
    assert result["routing"][0]["state"] == "unknown"
    assert result["routing"][0]["until"] is None
