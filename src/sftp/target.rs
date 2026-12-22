//! 접속 대상 문자열 파서와 ssh 인자 구성. 검증은 ssh를 실행하기 전에 끝낸다.
use crate::config::RemoteConfig;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

pub const INVALID_TARGET: &str = "접속 대상 형식이 올바르지 않습니다";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub user: Option<String>,
    /// 대괄호 없는 호스트(IPv6는 `::1` 형태)
    pub host: String,
    pub port: Option<u16>,
    pub path: Option<PathBuf>,
}

fn name_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn host_ok(s: &str) -> bool {
    name_ok(s) && s.as_bytes()[0].is_ascii_alphanumeric()
}

fn ipv6_ok(s: &str) -> bool {
    s.contains(':')
        && s.len() <= 45
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() || matches!(b, b':' | b'.'))
}

impl Target {
    /// `[ssh://|sftp://][user@]host[:port][/path]`를 검증하며 분해한다.
    pub fn parse(input: &str) -> Result<Self, &'static str> {
        let bad = Err(crate::i18n::message(INVALID_TARGET));
        if input.chars().any(char::is_control) {
            return bad;
        }
        let rest = input
            .strip_prefix("sftp://")
            .or_else(|| input.strip_prefix("ssh://"))
            .unwrap_or(input);
        let (authority, path) = match rest.find('/') {
            Some(i) => (&rest[..i], Some(&rest[i..])),
            None => (rest, None),
        };
        if authority.is_empty() || authority.contains(char::is_whitespace) {
            return bad;
        }
        let (user, hostport) = match authority.split_once('@') {
            Some((u, h)) => {
                if h.contains('@') || !name_ok(u) || u.starts_with('-') {
                    return bad;
                }
                (Some(u.to_owned()), h)
            }
            None => (None, authority),
        };
        let (host, port) = if let Some(inner) = hostport.strip_prefix('[') {
            let Some((h, after)) = inner.split_once(']') else {
                return bad;
            };
            if !ipv6_ok(h) {
                return bad;
            }
            (h.to_owned(), after.strip_prefix(':').map(str::to_owned))
        } else {
            match hostport.split_once(':') {
                Some((h, p)) => (h.to_owned(), Some(p.to_owned())),
                None => (hostport.to_owned(), None),
            }
        };
        if !hostport.starts_with('[') && !host_ok(&host) {
            return bad;
        }
        if hostport.starts_with('[') {
            // `]` 뒤에는 `:포트`만 올 수 있다.
            let after = hostport.split_once(']').map_or("", |(_, a)| a);
            if !after.is_empty() && !after.starts_with(':') {
                return bad;
            }
        }
        let port = match port {
            None => None,
            Some(p) => match p.parse::<u16>() {
                Ok(n) if n > 0 && p.bytes().all(|b| b.is_ascii_digit()) => Some(n),
                _ => return bad,
            },
        };
        let path = match path {
            Some(p) if p.len() > 4096 => return bad,
            Some(p) => Some(PathBuf::from(p)),
            None => None,
        };
        Ok(Self {
            user,
            host,
            port,
            path,
        })
    }
    /// ssh를 실행하기 직전에 한 번 더 확인한다(필드를 직접 만든 경우 대비).
    pub fn validate(&self) -> Result<(), &'static str> {
        let host_valid = host_ok(&self.host) || ipv6_ok(&self.host);
        let user_valid = self
            .user
            .as_deref()
            .is_none_or(|u| name_ok(u) && !u.starts_with('-'));
        let path_valid = self
            .path
            .as_ref()
            .is_none_or(|p| !p.to_string_lossy().chars().any(char::is_control));
        if host_valid && user_valid && path_valid && self.port != Some(0) {
            Ok(())
        } else {
            Err(crate::i18n::message(INVALID_TARGET))
        }
    }
    /// 연결 공유 키. 시작 경로는 포함하지 않는다.
    pub fn key(&self, identity: Option<&Path>) -> String {
        format!(
            "{}@{}:{}|{}",
            self.user.as_deref().unwrap_or(""),
            self.host,
            self.port.unwrap_or(0),
            identity.map(|p| p.to_string_lossy()).unwrap_or_default()
        )
    }
    /// 패널 제목 앞부분: `user@host` 또는 `host`(포트가 있으면 `:포트`).
    pub fn display(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let mut s = match &self.user {
            Some(u) => format!("{u}@{host}"),
            None => host,
        };
        if let Some(p) = self.port {
            s.push_str(&format!(":{p}"))
        }
        s
    }
    /// ssh 인자(프로그램 이름 제외). 셸을 거치지 않고 호스트는 `--` 뒤에 둔다.
    pub fn ssh_args(&self, cfg: &RemoteConfig, identity: Option<&Path>) -> Vec<OsString> {
        let mut a: Vec<OsString> = vec![];
        if let Some(f) = &cfg.ssh_config {
            a.extend(["-F".into(), f.clone().into_os_string()]);
        }
        // 대화형 인증이 꺼져 있으면 지금까지와 같은 BatchMode 인자다.
        let auth: &[&str] = if cfg.interactive_auth {
            &["NumberOfPasswordPrompts=3"]
        } else {
            &["BatchMode=yes", "NumberOfPasswordPrompts=0"]
        };
        for opt in auth.iter().map(|s| (*s).to_owned()).chain([
            format!("ConnectTimeout={}", cfg.connect_timeout_secs),
            "ServerAliveInterval=15".to_owned(),
            "ServerAliveCountMax=3".to_owned(),
            "ClearAllForwardings=yes".to_owned(),
            "LogLevel=ERROR".to_owned(),
        ]) {
            a.extend(["-o".into(), opt.into()]);
        }
        if let Some(id) = identity {
            a.extend(["-i".into(), id.as_os_str().to_owned()]);
            a.extend(["-o".into(), "IdentitiesOnly=yes".into()]);
        }
        if let Some(p) = self.port {
            a.extend(["-p".into(), p.to_string().into()]);
        }
        if let Some(u) = &self.user {
            a.extend(["-l".into(), u.clone().into()]);
        }
        a.extend([
            "-s".into(),
            "--".into(),
            self.host.clone().into(),
            "sftp".into(),
        ]);
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_common_forms() {
        let t = Target::parse("sftp://me@example.com:2222/home/me/한글 폴더").unwrap();
        assert_eq!(t.user.as_deref(), Some("me"));
        assert_eq!(t.port, Some(2222));
        assert_eq!(t.path.as_deref(), Some(Path::new("/home/me/한글 폴더")));
        assert!(Target::parse("alias").unwrap().path.is_none());
        let v6 = Target::parse("u@[::1]:22/x").unwrap();
        assert_eq!((v6.host.as_str(), v6.port), ("::1", Some(22)));
    }
    #[test]
    fn rejects_injection_forms() {
        for bad in [
            "-oProxyCommand=touch /tmp/x",
            "-v@host",
            "-oProxyCommand=x@host",
            "host -oFoo=1",
            "a b@host",
            "host\n",
            "ho\0st",
            "u@@host",
            "u@ho st",
            "@host",
            "",
            "host:0",
            "host:99999",
            "host:12a",
            "[::1]x",
            "[zz]",
            "ho$(id)st",
            "user@-host",
            "ho\u{7f}st",
        ] {
            assert!(Target::parse(bad).is_err(), "{bad:?}");
        }
    }
    #[test]
    fn args_put_host_after_double_dash() {
        let t = Target::parse("me@host:2200").unwrap();
        let args = t.ssh_args(&RemoteConfig::default(), Some(Path::new("/k/id")));
        let s: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let dd = s.iter().position(|a| a == "--").unwrap();
        assert_eq!(s[dd + 1], "host");
        assert_eq!(s[dd + 2], "sftp");
        assert!(s.windows(2).any(|w| w == ["-p", "2200"]));
        assert!(s.windows(2).any(|w| w == ["-l", "me"]));
        assert!(s.contains(&"IdentitiesOnly=yes".to_string()));
        assert!(!s.contains(&"BatchMode=yes".to_string()));
        assert!(s.contains(&"NumberOfPasswordPrompts=3".to_string()));
    }
}
