#!/usr/bin/env bash
set -euo pipefail

REPO_OWNER="seraph92"
REPO_NAME="sel"
BIN_NAME="sel"
RELEASES_LATEST_URL="https://github.com/${REPO_OWNER}/${REPO_NAME}/releases/latest/download"
VERSION_API_URL="https://api.github.com/repos/${REPO_OWNER}/${REPO_NAME}/releases/latest"
TMP_DIR=""

log() {
  printf '%s\n' "$*" >&2
}

die() {
  log "오류: $*"
  exit 1
}

detect_target() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"

  case "${os}" in
    Linux)
      case "${arch}" in
        x86_64|amd64)   printf 'x86_64-unknown-linux-gnu\n' ;;
        aarch64|arm64)  printf 'aarch64-unknown-linux-gnu\n' ;;
        *) die "지원하지 않는 Linux 아키텍처입니다: ${arch}" ;;
      esac
      ;;
    Darwin)
      case "${arch}" in
        arm64|aarch64)  printf 'aarch64-apple-darwin\n' ;;
        x86_64|amd64)   printf 'x86_64-apple-darwin\n' ;;
        *) die "지원하지 않는 macOS 아키텍처입니다: ${arch}" ;;
      esac
      ;;
    *)
      die "지원하지 않는 운영체제입니다: ${os}"
      ;;
  esac
}

verify_sha256() {
  local file="$1"
  local sha_file="$2"
  local expected actual

  expected="$(awk 'NR==1 { print tolower($1) }' "${sha_file}")"
  [[ "${expected}" =~ ^[0-9a-f]{64}$ ]] || die "체크섬 파일 형식이 올바르지 않습니다: ${sha_file}"

  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "${file}" | awk '{ print tolower($1) }')"
  elif command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 "${file}" | awk '{ print tolower($1) }')"
  else
    die "SHA-256 검증을 위해 sha256sum 또는 shasum이 필요합니다."
  fi

  if [[ "${actual}" != "${expected}" ]]; then
    die "SHA-256 검증 실패 (기대: ${expected}, 실제: ${actual})"
  fi
  log "SHA-256 검증 통과."
}

ensure_profile_path() {
  local dir="$1"
  local profile="${HOME}/.profile"
  local export_line='export PATH="$HOME/.local/bin:$PATH"'

  case ":${PATH:-}:" in
    *":${dir}:"*) return 0 ;;
  esac

  if [[ "${dir}" == "${HOME}/.local/bin" ]]; then
    touch "${profile}"
    if ! grep -Fqx "${export_line}" "${profile}" 2>/dev/null; then
      printf '\n%s\n' "${export_line}" >> "${profile}"
      log "${profile}에 PATH 설정을 추가했습니다: ${export_line}"
    fi
    log "현재 셸에 바로 적용하려면 다음을 실행하세요:"
    log "  export PATH=\"\$HOME/.local/bin:\$PATH\""
  else
    log "${dir}이(가) PATH에 없습니다. 셸 설정 파일에 추가하세요:"
    log "  export PATH=\"${dir}:\$PATH\""
  fi
}

install_to_dir() {
  local src="$1"
  local target_dir="$2"
  local use_sudo="${3:-0}"

  if [[ "${use_sudo}" == "1" ]]; then
    sudo install -d -m 755 "${target_dir}" && sudo install -m 755 "${src}" "${target_dir}/${BIN_NAME}"
  else
    install -d -m 755 "${target_dir}" && install -m 755 "${src}" "${target_dir}/${BIN_NAME}"
  fi
}

choose_and_install() {
  local src="$1"
  local explicit_dir="${2:-}"

  if [[ -n "${explicit_dir}" ]]; then
    if [[ -w "${explicit_dir}" ]] || [[ ! -e "${explicit_dir}" && -w "$(dirname "${explicit_dir}")" ]] || [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
      install_to_dir "${src}" "${explicit_dir}" 0
    elif command -v sudo >/dev/null 2>&1; then
      install_to_dir "${src}" "${explicit_dir}" 1 || die "지정한 경로에 설치하지 못했습니다: ${explicit_dir}"
    else
      die "지정한 경로에 쓰기 권한이 없습니다: ${explicit_dir}"
    fi
    INSTALLED_DIR="${explicit_dir}"
    return 0
  fi

  local system_dir="/usr/local/bin"
  if [[ "${EUID:-$(id -u)}" -eq 0 ]] || [[ -d "${system_dir}" && -w "${system_dir}" ]]; then
    install_to_dir "${src}" "${system_dir}" 0
    INSTALLED_DIR="${system_dir}"
    return 0
  fi

  if command -v sudo >/dev/null 2>&1 && sudo -n true >/dev/null 2>&1; then
    if install_to_dir "${src}" "${system_dir}" 1; then
      INSTALLED_DIR="${system_dir}"
      return 0
    fi
    log "sudo 설치에 실패해 사용자 경로로 폴백합니다."
  elif command -v sudo >/dev/null 2>&1 && [[ -t 0 ]]; then
    if install_to_dir "${src}" "${system_dir}" 1; then
      INSTALLED_DIR="${system_dir}"
      return 0
    fi
    log "sudo 설치에 실패해 사용자 경로로 폴백합니다."
  fi

  local user_dir="${HOME}/.local/bin"
  install_to_dir "${src}" "${user_dir}" 0
  INSTALLED_DIR="${user_dir}"
  ensure_profile_path "${user_dir}"
}

create_alias_if_requested() {
  local alias_name="${SEL_ALIAS:-}"
  [[ -n "${alias_name}" ]] || return 0
  [[ "${alias_name}" != "${BIN_NAME}" ]] || return 0
  local target_dir="$1"
  ln -sfn "${BIN_NAME}" "${target_dir}/${alias_name}"
  log "별칭 링크 생성: ${target_dir}/${alias_name} -> ${BIN_NAME}"
}

is_local_repo() {
  local src="${BASH_SOURCE[0]:-}"
  [[ -n "${src}" ]] || return 1
  local dir
  dir="$(cd "$(dirname "${src}")" && pwd)"
  [[ -f "${dir}/Cargo.toml" && -d "${dir}/src" ]] || return 1
  grep -q '^name = "sel"' "${dir}/Cargo.toml" 2>/dev/null
}

fetch_latest_tag() {
  local json
  json="$(curl -fsSL --connect-timeout 5 --max-time 15 \
    -H "Accept: application/vnd.github+json" \
    -H "User-Agent: sel-installer" \
    "${VERSION_API_URL}")"
  printf '%s' "${json}" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1
}

install_from_release() {
  local explicit_dir="$1"
  local target tag asset archive_url sha_url extracted_bin

  command -v curl >/dev/null 2>&1 || die "curl이 필요합니다."
  command -v tar >/dev/null 2>&1 || die "tar가 필요합니다."

  target="$(detect_target)"
  tag="$(fetch_latest_tag)"
  [[ -n "${tag}" ]] || die "GitHub에서 최신 릴리즈 버전을 찾지 못했습니다. 릴리즈가 아직 게시되지 않았을 수 있습니다."

  asset="${BIN_NAME}-${tag}-${target}.tar.gz"
  archive_url="${RELEASES_LATEST_URL}/${asset}"
  sha_url="${archive_url}.sha256"

  TMP_DIR="$(mktemp -d)"
  trap '[[ -n "${TMP_DIR:-}" ]] && rm -rf "${TMP_DIR}"' EXIT

  log "${BIN_NAME} ${tag} (${target}) 다운로드 중..."
  curl -fsSL --connect-timeout 10 --max-time 120 -o "${TMP_DIR}/${asset}" "${archive_url}"
  curl -fsSL --connect-timeout 10 --max-time 30 -o "${TMP_DIR}/${asset}.sha256" "${sha_url}"

  verify_sha256 "${TMP_DIR}/${asset}" "${TMP_DIR}/${asset}.sha256"

  mkdir -p "${TMP_DIR}/extract"
  tar -xzf "${TMP_DIR}/${asset}" -C "${TMP_DIR}/extract"

  extracted_bin="$(find "${TMP_DIR}/extract" -type f -name "${BIN_NAME}" | head -n 1)"
  [[ -n "${extracted_bin}" ]] || die "아카이브 안에서 ${BIN_NAME} 바이너리를 찾지 못했습니다."

  chmod 755 "${extracted_bin}"
  choose_and_install "${extracted_bin}" "${explicit_dir}"
  create_alias_if_requested "${INSTALLED_DIR}"
  log "설치 완료: ${INSTALLED_DIR}/${BIN_NAME}"
}

install_from_source() {
  local explicit_dir="$1"
  local src_dir
  src_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

  command -v cargo >/dev/null 2>&1 || die "소스 빌드를 위해 Rust/Cargo가 필요합니다."
  log "로컬 클론에서 ${BIN_NAME} 소스 빌드 중 (${src_dir})..."
  (cd "${src_dir}" && cargo build --release --locked)

  local built_bin="${src_dir}/target/release/${BIN_NAME}"
  [[ -f "${built_bin}" ]] || die "빌드 산출물을 찾지 못했습니다: ${built_bin}"

  choose_and_install "${built_bin}" "${explicit_dir}"
  create_alias_if_requested "${INSTALLED_DIR}"
  log "설치 완료: ${INSTALLED_DIR}/${BIN_NAME}"
}

main() {
  local explicit_dir="${1:-${SEL_INSTALL_DIR:-${INSTALL_DIR:-}}}"
  INSTALLED_DIR=""

  if is_local_repo; then
    install_from_source "${explicit_dir}"
  else
    install_from_release "${explicit_dir}"
  fi
}

main "$@"
