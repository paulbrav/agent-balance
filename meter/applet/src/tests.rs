use crate::Input;
use crate::panel::{Panel, Signal};
use crate::snapshot::{self, HEALTHY, MIXED, OFFLINE};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink};

const NOW: u64 = 1_800_000_000;

fn render(data: &[u8], now: u64) -> Panel {
    Panel::render(snapshot::parse(data), now)
}

fn changed(update: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(HEALTHY).unwrap();
    update(&mut value);
    serde_json::to_vec(&value).unwrap()
}

#[test]
fn quiet_panel_keeps_all_unequal_windows_and_plans() {
    let view = render(HEALTHY, NOW);
    assert_eq!(view.signal, Signal::Normal);
    let accounts = &view.accounts;
    assert_eq!(accounts.len(), 3);
    assert_eq!(accounts[0].title, "Claude · Account 01");
    assert_eq!(accounts[0].plan, "Standard");
    assert_eq!(accounts[0].windows[0].label, "All · 5h");
    assert_eq!(accounts[0].windows[0].value, "80%");
    assert_eq!(accounts[0].windows[1].label, "All · 7d");
    assert_eq!(accounts[0].windows[1].value, "58%");
    assert_eq!(accounts[1].plan, "Large");
    assert_eq!(accounts[1].windows[0].value, "68%");
    assert_eq!(accounts[2].windows[0].label, "Gemini · 3h");
    assert_eq!(accounts[2].windows[0].value, "88%");
}

#[test]
fn model_and_routing_state_do_not_override_other_limits() {
    let view = render(MIXED, NOW);
    assert_eq!(view.signal, Signal::Attention);
    let accounts = &view.accounts;
    assert_eq!(accounts.len(), 6);
    assert_eq!(accounts[0].windows[0].value, "65%");
    assert_eq!(accounts[0].windows[2].label, "Opus · 7d");
    assert_eq!(accounts[0].windows[2].value, "0%");
    assert_eq!(accounts[0].routing, "All ready · Opus cooldown 21m");
    assert_eq!(accounts[1].windows[0].value, "Last 90%");
    assert!(accounts[1].windows[0].detail.starts_with("Stale"));
    assert_eq!(accounts[2].windows[0].value, "0%");
    assert_eq!(accounts[2].routing, "All ready");
    assert_eq!(accounts[3].windows[0].value, "Unknown");
    assert_eq!(accounts[3].routing, "Gemini cooldown 10m");
    assert_eq!(accounts[4].problem, Some("Authentication failed"));
    assert_eq!(accounts[5].windows[0].value, "Conflict");
}

#[test]
fn age_reset_and_cooldown_expire_without_refetch() {
    let data = changed(|doc| {
        doc["accounts"][0]["routing"][0] = json!({
            "scope": "opus", "state": "cooldown", "observed_at": NOW, "until": NOW + 45
        });
    });
    let initial = render(&data, NOW);
    assert_eq!(initial.signal, Signal::Attention);
    assert_eq!(initial.accounts[0].routing, "Opus cooldown 45s");
    assert!(initial.accounts[0].windows[0].detail.ends_with("52m"));
    let later = render(&data, NOW + 70);
    assert_eq!(later.accounts[0].routing, "Opus unknown");
    assert!(later.accounts[0].windows[0].detail.ends_with("51m"));
    assert_eq!(later.accounts[0].windows[0].value, "80%");
    assert!(later.accounts[0].windows[0].detail.starts_with("Fresh 90s"));
    let stale = render(&data, NOW + 71);
    assert_eq!(stale.accounts[0].windows[0].value, "Last 80%");
    assert!(stale.accounts[0].windows[0].detail.starts_with("Stale 91s"));
    let expired = render(&data, NOW + 3150);
    assert_eq!(expired.signal, Signal::Unavailable);
    assert_eq!(expired.accounts[0].windows[0].value, "Unknown");
    assert_eq!(expired.accounts[0].windows[0].detail, "Reset passed");
    assert_eq!(expired.accounts[0].windows[1].value, "Last 58%");
}

#[test]
fn disconnection_and_parse_failures_cannot_invent_exhaustion() {
    let offline = render(OFFLINE, NOW);
    assert_eq!(offline.signal, Signal::Unavailable);
    assert_eq!(offline.accounts[0].windows[0].value, "Last 80%");
    assert_eq!(offline.accounts[0].routing, "All unknown");
    assert!(
        offline
            .accounts
            .iter()
            .flat_map(|a| &a.windows)
            .all(|w| w.fraction.is_none())
    );
    for view in [
        render(b"", NOW),
        render(b"{", NOW),
        render(HEALTHY, NOW - 1),
    ] {
        assert!(view.accounts.is_empty());
        assert_eq!(view.signal, Signal::Unavailable);
    }
    let tiny = changed(|d| d["accounts"][0]["windows"][0]["remaining_pct"] = json!(0.05));
    assert_eq!(render(&tiny, NOW).accounts[0].windows[0].value, "<1%");
}

#[test]
fn malformed_or_identifying_payloads_never_reach_the_view() {
    for bad in [
        changed(|v| v["schema"] = json!(2)),
        changed(|v| v["stale_after_s"] = json!(999)),
        changed(|v| v["token"] = json!("private-sentinel")),
        changed(|v| v["accounts"][0]["email"] = json!("private-sentinel")),
        changed(|v| v["accounts"][0]["label"] = json!("private-sentinel")),
        changed(|v| v["accounts"][0]["windows"][0]["remaining_pct"] = json!(100.1)),
        changed(|v| v["accounts"][0]["windows"][0]["scope"] = json!("gemini")),
        changed(|v| v["accounts"][0]["routing"][0]["observed_at"] = json!(NOW + 1)),
        changed(|v| v["accounts"][0]["windows"][0]["reset_at"] = json!(NOW + 86400)),
        changed(|v| v["accounts"][0]["windows"][1]["duration_s"] = json!(18000)),
    ] {
        assert!(snapshot::parse(&bad).is_none());
    }
}

#[test]
fn only_private_regular_snapshots_are_read_and_no_cache_is_written() {
    let dir = std::env::temp_dir().join(format!("Meter fixture {}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("meter.json");
    assert!(snapshot::read(&path).is_none());
    assert!(snapshot::read(&dir).is_none());
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .unwrap();
    file.write_all(HEALTHY).unwrap();
    for _ in 0..5 {
        assert!(snapshot::read(&path).is_some());
    }
    assert_eq!(fs::read(&path).unwrap(), HEALTHY);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    let link = dir.join("link");
    symlink(&path, &link).unwrap();
    assert!(snapshot::read(&link).is_none());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(snapshot::read(&path).is_none());
    fs::remove_file(link).unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn preview_only_takes_named_synthetic_examples() {
    for name in ["healthy", "mixed", "offline", "missing"] {
        let input = Input::parse(&["--preview".into(), name.into()]).unwrap();
        assert!(matches!(input, Input::Preview(..)));
        let demo = Input::parse(&["--demo".into(), name.into()]).unwrap();
        assert!(matches!(demo, Input::Demo(_)));
        assert!(demo.panel().summary.starts_with("Demo · "));
        assert_eq!(input.panel().accounts.len(), demo.panel().accounts.len());
        assert_eq!(input.panel().accounts.is_empty(), name == "missing");
    }
    assert!(Input::parse(&["--preview".into(), "arbitrary.json".into()]).is_none());
}

#[test]
fn popup_sizes_are_bounded_and_fit_single_account_feeds() {
    let small = changed(|v| v["accounts"].as_array_mut().unwrap().truncate(1));
    assert!(render(b"", NOW).popup_height() < render(&small, NOW).popup_height());
    assert!(render(&small, NOW).popup_height() < render(HEALTHY, NOW).popup_height());
    assert_eq!(render(MIXED, NOW).popup_height(), 584);
}

#[test]
fn tiny_positive_values_never_become_exhaustion_and_distinct_windows_keep_their_units() {
    let small = changed(|v| {
        let windows = &mut v["accounts"][0]["windows"];
        for (i, d) in [61, 119].into_iter().enumerate() {
            windows[i]["remaining_pct"] = json!(1.0e-200);
            windows[i]["duration_s"] = json!(d);
            windows[i]["reset_at"] = json!(NOW + 30);
        }
    });
    let panel = render(&small, NOW);
    assert_eq!(panel.signal, Signal::Normal);
    let windows = &panel.accounts[0].windows;
    assert_eq!(windows[0].value, "<1%");
    assert_ne!(windows[0].label, windows[1].label);
}
