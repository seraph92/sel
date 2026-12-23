//! SSH 인증 대화상자와 플랫폼별 브리지가 공유하는 자료형.
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool, mpsc::Sender},
};
/// 질문의 종류. 프롬프트 문자열로 판단한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskKind {
    /// 암호·패스프레이즈·인증 코드 등(마스킹 입력)
    Secret,
    /// 예/아니오(호스트 키 확인)
    YesNo,
    /// 안내만(확인 후 계속)
    Info,
}

/// 앱이 돌려주는 답.
pub enum AskAnswer {
    Text(Vec<u8>),
    Yes,
    No,
    /// 인증을 중단한다(연결 시도 전체 취소).
    Abort,
}

/// 앱에 보내는 질문 한 건.
pub struct AskReq {
    /// ssh가 보낸 프롬프트 원문(표시할 때 `sanitize_display`를 거쳐야 한다).
    pub prompt: String,
    pub kind: AskKind,
    pub reply: Sender<AskAnswer>,
    /// 브리지가 끝나면 거짓이 된다(대화상자를 닫아야 한다는 신호).
    pub alive: Arc<AtomicBool>,
}

pub type Prompter = Arc<dyn Fn(AskReq) + Send + Sync>;

/// 접속에 붙일 대화형 인증 설정.
#[derive(Clone)]
pub struct Interactive {
    pub prompter: Prompter,
    /// `SSH_ASKPASS`로 쓸 프로그램. 없으면 현재 실행 파일.
    pub program: Option<PathBuf>,
}

/// 프롬프트 문자열과 ssh의 `SSH_ASKPASS_PROMPT` 힌트로 질문 종류를 정한다.
/// 알 수 없는 프롬프트는 안전하게 마스킹 입력으로 취급한다.
pub fn classify(prompt: &str, hint: &str) -> AskKind {
    let p = prompt.to_lowercase();
    if hint == "none" {
        AskKind::Info
    } else if hint == "confirm" || p.contains("(yes/no") {
        AskKind::YesNo
    } else {
        AskKind::Secret
    }
}

/// 값을 0으로 덮어쓴다(컴파일러가 지우지 못하게 `black_box`를 거친다).
pub fn wipe(v: &mut Vec<u8>) {
    v.iter_mut().for_each(|b| *b = 0);
    std::hint::black_box(&mut *v);
    v.clear();
}
