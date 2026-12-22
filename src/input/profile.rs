use super::keymap::Keymap;
use std::env;
/// 선택 가능한 키 프로파일 이름(대화상자 표시 순서).
pub const NAMES: [&str; 5] = ["classic", "mac", "remote", "remote-win", "remote-mac"];
/// 프로파일 TOML 원문. 알 수 없는 이름이면 `None`.
pub fn source(name: &str) -> Option<&'static str> {
    Some(match name {
        "classic" => include_str!("../../profiles/classic.toml"),
        "mac" => include_str!("../../profiles/mac.toml"),
        "remote" => include_str!("../../profiles/remote.toml"),
        "remote-win" => include_str!("../../profiles/remote-win.toml"),
        "remote-mac" => include_str!("../../profiles/remote-mac.toml"),
        _ => return None,
    })
}
pub fn detect(vars: &[(String, String)], mac: bool) -> &'static str {
    let has = |key: &str, value: &str| vars.iter().any(|(k, v)| k == key && v == value);
    let apple = has("TERM_PROGRAM", "Apple_Terminal") || has("TERM_PROGRAM", "iTerm.app");
    if has("TERM_PROGRAM", "vscode")
        || vars.iter().any(|(k, v)| {
            k.starts_with("VSCODE_")
                || k.starts_with("ANTIGRAVITY_")
                || k == "TERMINAL_EMULATOR" && v.contains("JetBrains")
        })
    {
        "remote"
    } else if !apple && vars.iter().any(|(k, _)| k == "SSH_CONNECTION") {
        "classic"
    } else if apple || mac {
        "mac"
    } else {
        "classic"
    }
}
pub fn environment() -> Vec<(String, String)> {
    env::vars_os()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.to_string_lossy().into_owned(),
            )
        })
        .collect()
}
pub fn load(name: Option<String>) -> anyhow::Result<Keymap> {
    let name = name
        .or_else(|| env::var("SEL_KEYS").ok())
        .unwrap_or_else(|| detect(&environment(), cfg!(target_os = "macos")).into());
    match source(&name) {
        Some(raw) => Keymap::from_toml(raw),
        None => crate::localized!(
            anyhow::bail,
            "알 수 없는 키 프로파일: {name}",
            "Unknown key profile: {name}"
        ),
    }
}
