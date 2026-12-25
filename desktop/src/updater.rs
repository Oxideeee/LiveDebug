//! Release version comparator and GitHub Releases payload parser (offline-safe).
use serde_json::{json, Value};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_URL: &str = "https://github.com/Oxideeee/LiveDebug/releases";

pub fn parse_semver(tag: &str) -> Option<(u32, u32, u32)> {
    let trimmed = tag.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

#[allow(dead_code)]
pub fn parse_github_release(payload: &str, current: &str) -> Value {
    let Ok(v) = serde_json::from_str::<Value>(payload) else {
        return json!({"ok": false, "error": "无法解析 Release JSON"});
    };
    let tag = v["tag_name"].as_str().unwrap_or("").trim();
    if tag.is_empty() {
        return json!({"ok": false, "error": "Release 缺少 tag_name"});
    }
    let url = v["html_url"].as_str().unwrap_or(RELEASES_URL);
    let notes = v["body"].as_str().unwrap_or("").chars().take(600).collect::<String>();
    let has_update = is_newer(current, tag);
    json!({
        "ok": true,
        "current": current,
        "latest": tag,
        "has_update": has_update,
        "url": url,
        "notes": notes,
    })
}

pub fn version_summary_json() -> String {
    json!({
        "current": CURRENT_VERSION,
        "releases_url": RELEASES_URL,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_and_parses_release_payload() {
        assert_eq!(parse_semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_semver("2.0.1-beta.1"), Some((2, 0, 1)));
        assert!(is_newer("0.1.0", "v0.2.0"));
        assert!(!is_newer("1.5.0", "v1.4.9"));
        assert!(!is_newer("1.5.0", "1.5.0"));

        let payload = r#"{"tag_name":"v2.1.0","html_url":"https://github.com/Oxideeee/LiveDebug/releases/tag/v2.1.0","body":"Rust QML desktop"}"#;
        let out = parse_github_release(payload, "0.1.0");
        assert_eq!(out["ok"], true);
        assert_eq!(out["has_update"], true);
        assert_eq!(out["latest"], "v2.1.0");
    }
}
