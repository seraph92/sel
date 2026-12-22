#!/usr/bin/env python3
"""src/archive/cp949.rs 의 변환표 부분을 생성한다.

실행 방법(저장소 루트에서):
    python3 tools/gen_cp949.py > src/archive/cp949.rs

선두 바이트 0x81..=0xFE x 후행 바이트 0x41..=0xFE 의 조밀 배열(0 = 매핑 없음, 값 = BMP 유니코드)을
Python 의 cp949 코덱으로 만든다. 결과를 바꾼 뒤에는 `cargo fmt` 를 돌리지 않아도 되도록 직접 정렬해 출력한다.
"""
LEADS = range(0x81, 0xFF)
TRAILS = range(0x41, 0xFF)
TRAIL_N = len(TRAILS)


def entry(lead, trail):
    try:
        s = bytes([lead, trail]).decode("cp949")
    except UnicodeDecodeError:
        return 0
    if len(s) != 1 or ord(s) > 0xFFFF or ord(s) < 0x80:
        return 0
    return ord(s)


TAIL = r"""
/// 매핑이 없으면 0. 선두/후행 바이트가 범위 밖이면 `None`.
fn lookup(lead: u8, trail: u8) -> Option<char> {
    if lead < LEAD_MIN || lead == 0xFF || trail < TRAIL_MIN || trail == 0xFF {
        return None;
    }
    let at = usize::from(lead - LEAD_MIN) * TRAIL_N + usize::from(trail - TRAIL_MIN);
    match TABLE[at] {
        0 => None,
        v => char::from_u32(u32::from(v)),
    }
}

/// CP949 바이트열을 UTF-8 문자열로 바꾼다. ASCII(0x00..=0x7F)는 그대로 둔다.
/// 선두 바이트 뒤에 후행 바이트가 없거나 표에 없는 쌍이 하나라도 있으면 `None`(엄격 모드).
pub fn decode(bytes: &[u8]) -> Option<String> {
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            out.push(char::from(b));
            i += 1;
            continue;
        }
        let trail = *bytes.get(i + 1)?;
        out.push(lookup(b, trail)?);
        i += 2;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_hangul_filename() {
        let raw = [0xC7, 0xD1, 0xB1, 0xDB, 0x2E, 0x74, 0x78, 0x74];
        assert_eq!(decode(&raw).as_deref(), Some("한글.txt"));
        assert_eq!(
            decode(b"plain/ascii.txt").as_deref(),
            Some("plain/ascii.txt")
        );
        assert_eq!(decode(b"").as_deref(), Some(""));
    }

    #[test]
    fn decodes_jamo_hanja_and_symbols() {
        assert_eq!(decode(&[0xA4, 0xA1]).as_deref(), Some("ㄱ"));
        assert_eq!(decode(&[0xF9, 0xD3]).as_deref(), Some("漢"));
        assert_eq!(decode(&[0xA1, 0xE0]).as_deref(), Some("□"));
        // 확장 영역(완성형 밖의 한글)
        assert_eq!(decode(&[0x81, 0x41]).as_deref(), Some("갂"));
    }

    #[test]
    fn rejects_truncated_unmapped_and_lone_high_bytes() {
        assert_eq!(decode(&[0xC7]), None);
        assert_eq!(decode(&[b'a', 0xC7]), None);
        assert_eq!(decode(&[0x80]), None);
        assert_eq!(decode(&[0xFF]), None);
        assert_eq!(decode(&[0xC7, 0x20]), None);
        assert_eq!(decode(&[0xFE, 0xFE]), None);
        assert_eq!(decode(&[0xC7, 0xD1, 0xC7]), None);
    }
}
"""


table = [entry(l, t) for l in LEADS for t in TRAILS]
count = sum(1 for v in table if v)

out = []
out.append("//! CP949(확장 완성형, EUC-KR 상위 호환) 디코더와 정적 변환표.")
out.append("//!")
out.append("//! 자동 생성, 직접 수정 금지. 표 부분은 `tools/gen_cp949.py` 가 Python 의 cp949 코덱으로 만든다.")
out.append("//! 재생성: 저장소 루트에서 `python3 tools/gen_cp949.py > src/archive/cp949.rs` (아래 디코더와")
out.append("//! 시험 부분도 스크립트가 그대로 출력하므로 이 파일은 항상 스크립트 결과와 같아야 한다).")
out.append("")
out.append("/// 선두 바이트 범위 0x81..=0xFE")
out.append("const LEAD_MIN: u8 = 0x81;")
out.append("/// 후행 바이트 범위 0x41..=0xFE")
out.append("const TRAIL_MIN: u8 = 0x41;")
out.append(f"const TRAIL_N: usize = {TRAIL_N};")
out.append(f"/// 매핑이 있는 칸 수(검증용)")
out.append(f"pub const MAPPED: usize = {count};")
out.append("")
out.append("#[rustfmt::skip]")
out.append(f"static TABLE: [u16; {len(LEADS)} * {TRAIL_N}] = [")
for i in range(0, len(table), 12):
    out.append("    " + " ".join(f"0x{v:04X}," for v in table[i : i + 12]))
out.append("];")
out.append(TAIL.rstrip("\n"))
print("\n".join(out))
