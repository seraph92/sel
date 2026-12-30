use anyhow::{Context, Result, bail};
use std::cmp::Ordering;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const REPO_OWNER: &str = "seraph92";
pub const REPO_NAME: &str = "sel";
pub const BIN_NAME: &str = "sel";

const API_BASE: &str = "https://api.github.com/repos/seraph92/sel/releases";
const DOWNLOAD_BASE: &str = "https://github.com/seraph92/sel/releases/download";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl Version {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let stripped = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        // 빌드 메타데이터(+...)는 비교에서 무시한다.
        let without_build = stripped.split('+').next()?;
        let (core, pre) = match without_build.split_once('-') {
            Some((c, p)) if !p.is_empty() => (c, Some(p.to_string())),
            Some(_) => return None,
            None => (without_build, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("CARGO_PKG_VERSION must be valid semver")
    }

    pub fn tag(&self) -> String {
        match &self.pre {
            Some(pre) => format!("v{}.{}.{}-{pre}", self.major, self.minor, self.patch),
            None => format!("v{}.{}.{}", self.major, self.minor, self.patch),
        }
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => cmp_prerelease(a, b),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn cmp_prerelease(a: &str, b: &str) -> Ordering {
    let mut ai = a.split('.');
    let mut bi = b.split('.');
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(xn), Ok(yn)) => xn.cmp(&yn),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: Version,
    pub published_at: String,
    pub draft: bool,
    pub prerelease: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateOptions {
    pub check_only: bool,
    pub list: bool,
    pub force: bool,
    pub target: Option<String>,
}

/// CLI 인자(`sel update ...`)를 파싱한다.
pub fn parse_args(args: &[std::ffi::OsString]) -> Result<UpdateOptions> {
    let mut opts = UpdateOptions::default();
    for arg in args {
        let s = arg.to_str().context(crate::i18n::pick(
            "인자를 UTF-8로 읽을 수 없습니다",
            "Argument is not UTF-8",
        ))?;
        match s {
            "--check" => opts.check_only = true,
            "--list" | "-l" => opts.list = true,
            "--force" => opts.force = true,
            "-h" | "--help" => {
                crate::localized!(
                    println,
                    "사용법: {BIN_NAME} update [옵션] [버전]\n\
                     \n옵션:\n\
                     \x20 --check          업데이트 가능 여부만 확인\n\
                     \x20 --list, -l       GitHub 릴리즈 버전 목록 출력\n\
                     \x20 --force          동일 버전이어도 강제 재설치\n\
                     \x20 <VERSION>        특정 버전(예: v0.2.1 또는 0.2.1)으로 교체/롤백\n\
                     \x20 -h, --help       도움말",
                    "Usage: {BIN_NAME} update [OPTIONS] [VERSION]\n  --check       Check for updates\n  --list, -l    List published releases\n  --force       Reinstall the same version\n  VERSION       Install a specific version (e.g. v0.2.1)\n  -h, --help    Show help"
                );
                std::process::exit(0);
            }
            s if s.starts_with('-') => crate::localized!(
                bail,
                "알 수 없는 update 옵션: {s}",
                "Unknown update option: {s}"
            ),
            _ if opts.target.is_none() => opts.target = Some(s.to_string()),
            _ => crate::localized!(
                bail,
                "버전은 하나만 지정하세요: {s}",
                "Specify only one version: {s}"
            ),
        }
    }
    Ok(opts)
}

/// 현재 또는 지정된 OS/아키텍처에 맞는 릴리즈 아카이브 파일 이름을 반환한다.
pub fn asset_name_for(os: &str, arch: &str, version_tag: &str) -> Option<String> {
    let target = match (os, arch) {
        ("windows", "x86_64" | "amd64") => "x86_64-pc-windows-msvc",
        ("linux", "x86_64" | "amd64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64" | "arm64") => "aarch64-unknown-linux-gnu",
        ("macos" | "darwin", "aarch64" | "arm64") => "aarch64-apple-darwin",
        ("macos" | "darwin", "x86_64" | "amd64") => "x86_64-apple-darwin",
        _ => return None,
    };
    let ver = version_tag
        .strip_prefix('v')
        .or_else(|| version_tag.strip_prefix('V'))
        .unwrap_or(version_tag);
    let ext = if os == "windows" { "zip" } else { "tar.gz" };
    Some(format!("{BIN_NAME}-v{ver}-{target}.{ext}"))
}

pub fn current_asset_name(version_tag: &str) -> Result<String> {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    asset_name_for(os, arch, version_tag).ok_or_else(|| {
        crate::localized!(
            anyhow::anyhow,
            "지원하지 않는 플랫폼입니다: {os}/{arch}",
            "Unsupported platform: {os}/{arch}"
        )
    })
}

/// 사용자 입력 버전 문자열을 `vX.Y.Z` 태그 형식으로 정규화한다.
pub fn normalize_tag(raw: &str) -> Result<String> {
    let v = Version::parse(raw).ok_or_else(|| {
        crate::localized!(
            anyhow::anyhow,
            "올바른 버전 형식이 아닙니다: {raw} (예: v0.2.1)",
            "Invalid version: {raw} (example: v0.2.1)"
        )
    })?;
    Ok(v.tag())
}

/// GitHub Releases JSON 응답(배열 또는 단일 객체)에서 릴리즈 목록을 추출한다.
pub fn parse_releases_json(json: &str) -> Result<Vec<ReleaseInfo>> {
    let trimmed = json.trim();
    if trimmed.is_empty() {
        crate::localized!(
            bail,
            "GitHub Releases API 응답이 비어 있습니다",
            "Empty GitHub Releases API response"
        );
    }
    let objects = if trimmed.starts_with('[') {
        split_top_level_objects(trimmed)?
    } else if trimmed.starts_with('{') {
        vec![trimmed]
    } else {
        crate::localized!(
            bail,
            "예상하지 못한 GitHub Releases API 응답 형식입니다",
            "Unexpected GitHub Releases API response"
        );
    };
    let mut out = Vec::new();
    for obj in objects {
        let Some(tag) = json_string_field(obj, "tag_name") else {
            continue;
        };
        let Some(version) = Version::parse(&tag) else {
            continue;
        };
        let published_at = json_string_field(obj, "published_at").unwrap_or_default();
        let draft = json_bool_field(obj, "draft").unwrap_or(false);
        let prerelease = json_bool_field(obj, "prerelease").unwrap_or(false);
        out.push(ReleaseInfo {
            tag,
            version,
            published_at,
            draft,
            prerelease,
        });
    }
    Ok(out)
}

/// 최상위 JSON 배열 안의 객체 `{...}` 슬라이스 목록을 반환한다.
fn split_top_level_objects(input: &str) -> Result<Vec<&str>> {
    let bytes = input.as_bytes();
    let mut objects = Vec::new();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    let mut obj_start = None;

    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => {
                depth += 1;
                if depth == 1 {
                    obj_start = Some(i);
                }
            }
            b'}' => {
                if depth == 0 {
                    crate::localized!(bail, "잘못된 JSON 형식입니다", "Invalid JSON");
                }
                depth -= 1;
                if depth == 0
                    && let Some(start) = obj_start.take()
                {
                    objects.push(&input[start..=i]);
                }
            }
            _ => (),
        }
    }
    Ok(objects)
}

/// 단일 JSON 객체 최상위(depth 1)에서 문자열 필드 값을 추출한다.
fn json_string_field(obj: &str, key: &str) -> Option<String> {
    let rest = find_top_level_field_value(obj, key)?;
    let rest = rest.trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = rest[1..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let code = u32::from_str_radix(&hex, 16).ok()?;
                    out.push(char::from_u32(code)?);
                }
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    None
}

fn json_bool_field(obj: &str, key: &str) -> Option<bool> {
    let rest = find_top_level_field_value(obj, key)?;
    let rest = rest.trim_start();
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

/// JSON 객체의 depth 1에서 `"key":` 뒤의 슬라이스를 반환한다.
fn find_top_level_field_value<'a>(obj: &'a str, key: &str) -> Option<&'a str> {
    let bytes = obj.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    let mut str_start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
                if depth == 1 && &obj[str_start..i] == key {
                    let after = obj[i + 1..].trim_start();
                    if let Some(val) = after.strip_prefix(':') {
                        return Some(val);
                    }
                }
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => {
                in_str = true;
                str_start = i + 1;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => (),
        }
        i += 1;
    }
    None
}

fn curl_fetch_text(url: &str, connect_timeout: u64, max_time: u64) -> Result<String> {
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            &connect_timeout.to_string(),
            "--max-time",
            &max_time.to_string(),
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: sel-updater",
            url,
        ])
        .stdin(Stdio::null())
        .output()
        .context(crate::i18n::pick(
            "curl 실행에 실패했습니다. curl이 설치되어 있는지 확인하세요",
            "Cannot start curl. Check that curl is installed.",
        ))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if err.is_empty() {
            crate::localized!(
                bail,
                "다운로드 실패 ({url}): 종료 코드 {:?}",
                "Download failed ({url}): exit code {:?}",
                output.status.code()
            );
        }
        crate::localized!(bail, "다운로드 실패: {err}", "Download failed: {err}");
    }
    String::from_utf8(output.stdout).context(crate::i18n::pick(
        "응답을 UTF-8로 해석할 수 없습니다",
        "Response is not UTF-8",
    ))
}

fn curl_download_file(url: &str, dest: &Path) -> Result<()> {
    let status = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "10",
            "--max-time",
            "120",
            "-o",
            dest.to_str().context(crate::i18n::pick(
                "임시 경로가 유효한 UTF-8이 아닙니다",
                "Temporary path is not valid UTF-8",
            ))?,
            url,
        ])
        .stdin(Stdio::null())
        .status()
        .context(crate::i18n::pick(
            "curl 실행에 실패했습니다",
            "Failed to run curl",
        ))?;
    if !status.success() {
        crate::localized!(
            bail,
            "파일 다운로드에 실패했습니다: {url}",
            "Download failed: {url}"
        );
    }
    Ok(())
}

/// 최신 릴리즈 태그를 짧은 타임아웃으로 조회한다(TUI 시작 백그라운드 확인용).
pub fn fetch_latest_tag_quick() -> Option<String> {
    let url = format!("{API_BASE}/latest");
    let body = curl_fetch_text(&url, 2, 4).ok()?;
    let releases = parse_releases_json(&body).ok()?;
    let latest = releases.into_iter().find(|r| !r.draft && !r.prerelease)?;
    if latest.version > Version::current() {
        Some(latest.tag)
    } else {
        None
    }
}

/// 최신 릴리즈 정보를 조회한다.
pub fn fetch_latest() -> Result<ReleaseInfo> {
    let url = format!("{API_BASE}/latest");
    let body = curl_fetch_text(&url, 5, 15)?;
    let releases = parse_releases_json(&body)?;
    releases
        .into_iter()
        .find(|r| !r.draft && !r.prerelease)
        .ok_or_else(|| {
            crate::localized!(
                anyhow::anyhow,
                "게시된 최신 릴리즈를 찾지 못했습니다",
                "No published release found"
            )
        })
}

/// 게시된 릴리즈 목록을 조회한다.
pub fn fetch_releases() -> Result<Vec<ReleaseInfo>> {
    let url = format!("{API_BASE}?per_page=30");
    let body = curl_fetch_text(&url, 5, 15)?;
    let mut releases: Vec<_> = parse_releases_json(&body)?
        .into_iter()
        .filter(|r| !r.draft)
        .collect();
    releases.sort_by(|a, b| b.version.cmp(&a.version));
    Ok(releases)
}

/// SHA-256 체크섬을 `sha256sum` 또는 `shasum -a 256`으로 계산한다.
pub(crate) fn compute_sha256(file: &Path) -> Result<String> {
    #[cfg(unix)]
    let path_str = file.to_str().context(crate::i18n::pick(
        "임시 경로가 유효한 UTF-8이 아닙니다",
        "Temporary path is not valid UTF-8",
    ))?;
    #[cfg(windows)]
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-FileHash -Algorithm SHA256 -LiteralPath $env:SEL_HASH_INPUT).Hash",
        ])
        .env("SEL_HASH_INPUT", file)
        .output()?;
    #[cfg(unix)]
    let output = if let Ok(out) = Command::new("sha256sum").arg(path_str).output()
        && out.status.success()
    {
        out
    } else {
        Command::new("shasum")
            .args(["-a", "256", path_str])
            .output()
            .context(crate::i18n::pick(
                "sha256sum 또는 shasum이 필요합니다",
                "Requires sha256sum or shasum",
            ))?
    };
    if !output.status.success() {
        crate::localized!(
            bail,
            "SHA-256 체크섬 계산에 실패했습니다",
            "SHA-256 calculation failed"
        );
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let hash = text.split_whitespace().next().ok_or_else(|| {
        crate::localized!(
            anyhow::anyhow,
            "SHA-256 출력 형식이 올바르지 않습니다",
            "Invalid SHA-256 output"
        )
    })?;
    Ok(hash.to_ascii_lowercase())
}

/// `.sha256` 파일 내용에서 첫 번째 해시 토큰을 파싱한다.
pub fn parse_sha256_file(content: &str) -> Option<String> {
    let hash = content.split_whitespace().next()?;
    if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hash.to_ascii_lowercase())
    } else {
        None
    }
}

#[cfg(unix)]
fn dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".sel-write-probe-{}", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(unix)]
fn install_binary(src: &Path, dst: &Path) -> Result<()> {
    let parent = dst.parent().ok_or_else(|| {
        crate::localized!(
            anyhow::anyhow,
            "설치 대상 디렉터리를 알 수 없습니다",
            "Cannot determine installation directory"
        )
    })?;
    let use_sudo = !dir_writable(parent);
    let mut cmd = if use_sudo {
        crate::localized!(
            eprintln,
            "권한이 필요해 sudo로 {}에 설치합니다...",
            "Installing to {} with sudo...",
            dst.display()
        );
        let mut c = Command::new("sudo");
        c.args(["install", "-m", "755"]);
        c
    } else {
        let mut c = Command::new("install");
        c.args(["-m", "755"]);
        c
    };
    cmd.arg(src).arg(dst);
    let status = cmd.status().context(crate::i18n::pick(
        "install 명령 실행에 실패했습니다",
        "Cannot run install",
    ))?;
    if !status.success() {
        crate::localized!(
            bail,
            "바이너리 교체에 실패했습니다: {}",
            "Cannot replace binary: {}",
            dst.display()
        );
    }
    Ok(())
}

// Windows는 실행 중인 파일에 덮어쓸 수 없어 동일 폴더에서 이름을 바꾼다.
#[cfg(windows)]
fn install_binary(src: &Path, dst: &Path) -> Result<()> {
    let pid = std::process::id();
    let next = dst.with_extension(format!("exe.{pid}.new"));
    let backup = dst.with_extension(format!("exe.{pid}.old"));
    let mut input = fs::File::open(src)?;
    let mut output = fs::File::create_new(&next)?;
    let result = (|| -> std::io::Result<()> {
        std::io::copy(&mut input, &mut output)?;
        output.sync_all()?;
        drop(output);
        if backup.exists() {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        fs::rename(dst, &backup)?;
        if let Err(e) = fs::rename(&next, dst) {
            fs::rename(&backup, dst)?;
            return Err(e);
        }
        let _ = fs::remove_file(backup);
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&next);
    }
    Ok(result?)
}

/// 지정된 태그의 릴리즈를 다운로드·검증하고 현재 실행 파일(`current_exe`)을 교체한다.
pub fn download_and_install(tag: &str) -> Result<PathBuf> {
    let asset = current_asset_name(tag)?;
    let archive_url = format!("{DOWNLOAD_BASE}/{tag}/{asset}");
    let sha_url = format!("{archive_url}.sha256");

    let tmp_dir = make_temp_dir()?;
    let cleanup = TempDirGuard(tmp_dir.clone());
    let archive_path = tmp_dir.join(&asset);
    let sha_path = tmp_dir.join(format!("{asset}.sha256"));

    crate::localized!(
        eprintln,
        "{tag} ({asset}) 다운로드 중...",
        "Downloading {tag} ({asset})..."
    );
    curl_download_file(&archive_url, &archive_path)?;
    curl_download_file(&sha_url, &sha_path)?;

    let expected_raw = fs::read_to_string(&sha_path).context(crate::i18n::pick(
        "체크섬 파일을 읽지 못했습니다",
        "Cannot read checksum file",
    ))?;
    let expected = parse_sha256_file(&expected_raw).ok_or_else(|| {
        crate::localized!(
            anyhow::anyhow,
            "체크섬 파일 형식이 올바르지 않습니다",
            "Invalid checksum file"
        )
    })?;
    let actual = compute_sha256(&archive_path)?;
    if actual != expected {
        crate::localized!(
            bail,
            "SHA-256 검증 실패 (기대: {expected}, 실제: {actual})",
            "SHA-256 verification failed (expected {expected}, got {actual})"
        );
    }
    crate::localized!(eprintln, "SHA-256 검증 통과.", "SHA-256 verified.");

    #[cfg(windows)]
    let extracted_bin = {
        let mut zip = zip::ZipArchive::new(fs::File::open(&archive_path)?)?;
        let mut entry = zip.by_name("sel.exe")?;
        let path = tmp_dir.join("sel.exe");
        let mut file = fs::File::create_new(&path)?;
        std::io::copy(&mut entry, &mut file)?;
        file.sync_all()?;
        path
    };
    #[cfg(unix)]
    let extracted_bin = {
        let extract_dir = tmp_dir.join("extract");
        fs::create_dir_all(&extract_dir)?;
        let status = Command::new("tar")
            .args(["-xzf"])
            .arg(&archive_path)
            .arg("-C")
            .arg(&extract_dir)
            .status()
            .context(crate::i18n::pick(
                "tar 압축 해제에 실패했습니다",
                "Cannot extract tar archive",
            ))?;
        if !status.success() {
            crate::localized!(
                bail,
                "아카이브 압축 해제에 실패했습니다",
                "Cannot extract archive"
            );
        }

        let extracted_bin = find_binary(&extract_dir, BIN_NAME).ok_or_else(|| {
            crate::localized!(
                anyhow::anyhow,
                "아카이브 안에서 '{BIN_NAME}' 바이너리를 찾지 못했습니다",
                "Binary '{BIN_NAME}' not found in archive"
            )
        })?;
        let mut perms = fs::metadata(&extracted_bin)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&extracted_bin, perms)?;

        extracted_bin
    };
    let exe = std::env::current_exe().context(crate::i18n::pick(
        "현재 실행 파일 경로를 알 수 없습니다",
        "Cannot determine executable path",
    ))?;
    install_binary(&extracted_bin, &exe)?;
    drop(cleanup);
    Ok(exe)
}

#[cfg(unix)]
fn find_binary(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let p = entry.path();
        if p.is_dir()
            && let Some(found) = find_binary(&p, name)
        {
            return Some(found);
        }
    }
    None
}

fn make_temp_dir() -> Result<PathBuf> {
    let base = std::env::temp_dir();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = base.join(format!("sel-update-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// CLI `sel update` 명령을 실행한다.
pub fn run_cli(opts: UpdateOptions) -> Result<()> {
    let current = Version::current();
    if opts.list {
        let releases = fetch_releases()?;
        if releases.is_empty() {
            crate::localized!(
                println,
                "게시된 릴리즈가 없습니다.",
                "No published releases."
            );
            return Ok(());
        }
        crate::localized!(
            println,
            "게시된 릴리즈 (현재: {}):",
            "Published releases (current: {}):",
            current.tag()
        );
        for r in releases {
            let date = r.published_at.get(..10).unwrap_or("");
            let marker = if r.version == current {
                crate::i18n::pick(" (현재)", " (current)")
            } else {
                ""
            };
            let pre = if r.prerelease { " [prerelease]" } else { "" };
            println!("  {:<12} {date}{marker}{pre}", r.tag);
        }
        return Ok(());
    }

    if let Some(raw_target) = opts.target {
        let tag = normalize_tag(&raw_target)?;
        let target_ver = Version::parse(&tag).expect("normalized tag must parse");
        if target_ver == current && !opts.force {
            crate::localized!(
                println,
                "이미 {tag} 버전을 사용 중입니다. 강제 재설치는 --force를 사용하세요.",
                "Already using {tag}. Use --force to reinstall."
            );
            return Ok(());
        }
        let exe = download_and_install(&tag)?;
        crate::localized!(
            println,
            "{BIN_NAME} 버전을 {}에서 {tag}(으)로 교체했습니다: {}",
            "Switched {BIN_NAME} from {} to {tag}: {}",
            current.tag(),
            exe.display()
        );
        return Ok(());
    }

    let latest = fetch_latest()?;
    if opts.check_only {
        if latest.version > current {
            crate::localized!(
                println,
                "새 버전이 있습니다: {} → {} (`{BIN_NAME} update`로 업데이트)",
                "Update available: {} → {} (run `{BIN_NAME} update`)",
                current.tag(),
                latest.tag
            );
        } else {
            crate::localized!(
                println,
                "최신 버전입니다 ({}).",
                "Up to date ({}).",
                current.tag()
            );
        }
        return Ok(());
    }

    if latest.version <= current && !opts.force {
        crate::localized!(
            println,
            "이미 최신 버전입니다 ({}).",
            "Already up to date ({}).",
            current.tag()
        );
        return Ok(());
    }

    let exe = download_and_install(&latest.tag)?;
    crate::localized!(
        println,
        "{BIN_NAME}을(를) {}에서 {}(으)로 업데이트했습니다: {}",
        "Updated {BIN_NAME} from {} to {}: {}",
        current.tag(),
        latest.tag,
        exe.display()
    );
    Ok(())
}

/// 업데이트 후 현재 프로세스를 새 바이너리로 `exec()` 재시작한다(성공 시 반환되지 않음).
pub fn exec_restart(exe: &Path, args: &[std::ffi::OsString]) -> std::io::Error {
    let mut cmd = Command::new(exe);
    cmd.args(args.iter().map(OsStr::new));
    let _ = std::io::stdout().flush();
    #[cfg(unix)]
    {
        cmd.exec()
    }
    #[cfg(windows)]
    match cmd.spawn() {
        Ok(_) => std::process::exit(0),
        Err(e) => e,
    }
}
