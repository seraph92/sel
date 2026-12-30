use super::*;
use std::fs;
use std::path::Path;

fn render(name: &str, n: usize, rule: &str) -> String {
    if let Some(expr) = rule.strip_prefix("replace:")
        && let Some((old, new)) = expr.split_once("=>")
        && !old.is_empty()
    {
        return name.replace(old, new);
    }
    let path = Path::new(name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    let mut result = String::new();
    let mut rest = rule;
    while let Some((before, token)) = rest.split_once('{') {
        result.push_str(before);
        let Some((key, after)) = token.split_once('}') else {
            result.push('{');
            result.push_str(token);
            return result;
        };
        match key {
            "date" => result.push_str(&chrono::Local::now().format("%Y-%m-%d").to_string()),
            "time" => result.push_str(&chrono::Local::now().format("%H%M%S").to_string()),
            "name" => result.push_str(stem),
            "ext" => result.push_str(ext),
            "lower" => result.push_str(&stem.to_lowercase()),
            "upper" => result.push_str(&stem.to_uppercase()),
            "n" => result.push_str(&n.to_string()),
            "counter:003" | "003" => result.push_str(&format!("{n:03}")),
            _ => result.push_str(&format!("{{{key}}}")),
        }
        rest = after;
    }
    result.push_str(rest);
    if ext.is_empty() && rule.ends_with(".{ext}") {
        result.pop();
    }
    result
}
pub(super) fn preview(names: &[String], rule: &str) -> Vec<String> {
    if rule.starts_with("re:") {
        return vec![pick("Enter로 정규식 결과 확인", "Press Enter to preview regex").into()];
    }
    names
        .iter()
        .enumerate()
        .map(|(i, n)| format!("{n} → {}", render(n, i + 1, rule)))
        .collect()
}
// 다른 프로세스가 경로를 교체한 경우 새 파일을 지우지 않는다.
fn unlink_pair(remove: &Path, keep: &Path) -> std::io::Result<()> {
    let v = VfsRef::local();
    let (a, left) = v.stat_id(remove)?;
    let (b, right) = v.stat_id(keep)?;
    if !matches!(a.kind, EntryKind::File)
        || !matches!(b.kind, EntryKind::File)
        || left != right
        || a.size != b.size
        || a.modified != b.modified
    {
        return Err(std::io::Error::other(pick(
            "작업 중 파일 변경",
            "File changed during rename",
        )));
    }
    fs::remove_file(remove)
}

#[cfg(test)]
fn run(dir: &Path, names: &[String], rule: &str) -> Result<Vec<String>, String> {
    let result = plan(names, rule, &Cancel::new())?;
    apply(dir, names, result)
}
pub(super) fn plan(names: &[String], rule: &str, c: &Cancel) -> Result<Vec<String>, String> {
    let invalid = pick(
        "치환식 오류 · re:패턴=>치환 또는 replace:찾기=>치환",
        "Use re:pattern=>replacement or replace:find=>replacement",
    );
    if let Some(expr) = rule.strip_prefix("re:") {
        let (pattern, repl) = expr.split_once("=>").ok_or(invalid)?;
        if pattern.is_empty() {
            return Err(invalid.into());
        }
        let input = format!("{pattern}\0{repl}\0{}", names.join("\0"));
        let script = r#"import re,sys
p,r,*names=sys.stdin.buffer.read().decode('utf8').split('\0')
regex=re.compile(p)
for name in names:
 value=regex.sub(r,name)
 if not value or '\0' in value: raise ValueError()
 sys.stdout.buffer.write(value.encode('utf8')+b'\0')
"#;
        let result = crate::helper::python(script, input.into_bytes(), c)
            .map_err(|e| format!("{invalid} · {e}"))?;
        return Ok(String::from_utf8(result)
            .map_err(|e| e.to_string())?
            .split_terminator('\0')
            .map(String::from)
            .collect());
    }
    if let Some(expr) = rule.strip_prefix("replace:")
        && expr.split_once("=>").is_none_or(|(a, _)| a.is_empty())
    {
        return Err(invalid.into());
    }
    Ok(names
        .iter()
        .enumerate()
        .map(|(i, n)| render(n, i + 1, rule))
        .collect())
}
pub(super) fn apply(
    dir: &Path,
    names: &[String],
    results: Vec<String>,
) -> Result<Vec<String>, String> {
    if results.len() != names.len() {
        return Err(pick("개수 불일치", "Count mismatch").into());
    }
    let mut targets = HashSet::new();
    let mut changes = vec![];
    for (name, new) in names.iter().zip(results) {
        if !crate::ops::valid_name(new.as_ref()) || !targets.insert(new.clone()) {
            return Err(format!(
                "{} {new}",
                pick("중복되거나 잘못된 이름", "Duplicate or invalid name")
            ));
        }
        if new == *name {
            continue;
        }
        let src = dir.join(name);
        let dst = dir.join(&new);
        if !src.symlink_metadata().is_ok_and(|m| m.is_file())
            || !matches!(dst.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
        {
            return Err(format!(
                "{} {name} → {new}",
                pick("충돌 또는 원본 변경", "Conflict or changed source")
            ));
        }
        changes.push((src, dst));
    }
    for (i, (src, dst)) in changes.iter().enumerate() {
        if let Err(e) = fs::hard_link(src, dst) {
            let mut issues = vec![format!("{} {e}", dst.display())];
            for (original, created) in &changes[..i] {
                if let Err(e) = unlink_pair(created, original) {
                    issues.push(format!("{} {e}", created.display()))
                }
            }
            return Err(issues.join(" · "));
        }
    }
    for (i, (src, dst)) in changes.iter().enumerate() {
        if let Err(e) = unlink_pair(src, dst) {
            return Err(format!(
                "{} {i}/{} · {} {e}",
                pick("기존 이름 제거 중단", "Stopped removing old names"),
                changes.len(),
                src.display()
            ));
        }
    }
    Ok(vec![crate::localized!(
        format,
        "{}개 변경 완료",
        "{} renamed",
        changes.len()
    )])
}

#[test]
fn rename_validates_all_before_writing() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let names = vec!["a.txt".into(), "b.txt".into()];
    for n in &names {
        fs::write(dir.join(n), n).unwrap()
    }
    for rule in ["same", "../{n}", "b.txt", "{n}/file"] {
        assert!(run(dir, &names, rule).is_err());
        assert!(dir.join("a.txt").exists())
    }
    run(dir, &names, "한글_{counter:003}.{ext}").unwrap();
    assert_eq!(fs::read(dir.join("한글_002.txt")).unwrap(), b"b.txt");
    assert!(!dir.join("b.txt").exists());
}

#[test]
fn replacement_date_regex_rules() {
    let names = vec!["가123.txt".to_string()];
    assert_eq!(
        plan(&names, "replace:123=>456", &Cancel::new()).unwrap(),
        ["가456.txt"]
    );
    let date = render("x.txt", 1, "{date}-{time}.{ext}");
    assert!(date.ends_with(".txt") && !date.contains('{'));
    if std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok()
    {
        assert_eq!(
            plan(&names, r"re:(\d+)=>[\1]", &Cancel::new()).unwrap(),
            ["가[123].txt"]
        );
        assert!(plan(&names, "re:(=>bad", &Cancel::new()).is_err());
    }
}
