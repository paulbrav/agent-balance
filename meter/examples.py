"""Deterministic, entirely synthetic inputs for the passive panel walkthrough."""

NOW = 1_800_000_000


def window(used, reset, hours=5, scope="all", age=20):
    return dict(
        scope=scope,
        duration_s=hours * 3600,
        used_pct=used,
        reset_at=NOW + reset if reset else None,
        observed_at=NOW - age,
    )


def route(scope="all", seconds=None):
    return dict(
        scope=scope,
        state="cooldown" if seconds else "ready",
        until=NOW + seconds if seconds else None,
        observed_at=NOW - 12,
    )


def account(provider, plan, windows, routing, status="ok"):
    return dict(
        provider=provider, plan=plan, windows=windows, routing=routing, status=status
    )


HEALTHY = [
    account(
        "claude",
        "standard",
        [window(20, 3150), window(42, 302400, 168)],
        [route()],
    ),
    account(
        "codex",
        "large",
        [window(32, 7600), window(45, 184000, 168)],
        [route()],
    ),
    account("antigravity", "unknown", [window(12, 2800, 3, "gemini")], [route()]),
]

MIXED = [
    account(
        "claude",
        "standard",
        [window(35, 3150), window(42, 302400, 168), window(100, 48000, 168, "opus")],
        [route(), route("opus", 1260)],
    ),
    account(
        "claude",
        "large",
        [window(10, 4800, age=430), window(25, 150000, 168, age=430)],
        [],
    ),
    account("codex", "large", [window(100, 1800), window(70, 82000, 168)], [route()]),
    account(
        "antigravity",
        "unknown",
        [window(None, None, 3, "gemini")],
        [route("gemini", 600)],
    ),
    account("codex", "standard", [], [], "auth_failed"),
    account("claude", "unknown", [window(25, 3600), window(80, 3600)], []),
]

EXAMPLES = {
    "healthy": {"source": "connected", "accounts": HEALTHY},
    "mixed": {"source": "connected", "accounts": MIXED},
    "offline": {"source": "offline", "accounts": HEALTHY},
}
