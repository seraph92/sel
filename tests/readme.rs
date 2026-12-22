use sel::{action::Action, input::profile};

#[test]
fn documented_keys_match_profiles() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let maps = ["classic", "mac", "remote", "remote-win", "remote-mac"]
        .map(|name| profile::load(Some(name.into())).unwrap());
    let doc = include_str!("../README.ko.md");
    for &a in Action::ALL.iter().skip_while(|a| **a != Action::SwapPanels) {
        let cells = maps.each_ref().map(|map| {
            let labels = map.labels(a);
            if labels.is_empty() {
                "—".into()
            } else {
                labels
                    .split(", ")
                    .map(|key| format!("`{key}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        });
        let row = format!("| {} | {} |", a.label(), cells.join(" | "));
        assert!(doc.lines().any(|line| line == row), "키 표 확인 필요 {row}");
    }
}
