#!/usr/bin/env bash
set -euo pipefail

# Build OpenLark Rust native library (libopenlark_hosts.so / libopenlark_hosts.a)
# for HarmonyOS NEXT (aarch64-unknown-linux-ohos) and stage artifacts into mobile/ohos.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"

PROFILE="release"
CARGO_FLAGS="--release"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --debug)
      PROFILE="debug"
      CARGO_FLAGS=""
      shift
      ;;
    --release)
      PROFILE="release"
      CARGO_FLAGS="--release"
      shift
      ;;
    -h|--help)
      echo "Usage: $0 [--release|--debug]"
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

detect_ohos_ndk() {
  if [[ -n "${OHOS_NDK_HOME:-}" && -d "${OHOS_NDK_HOME}/llvm/bin" ]]; then
    echo "${OHOS_NDK_HOME}"
    return 0
  fi

  local candidates=(
    "/Applications/DevEco-Studio.app/Contents/sdk/default/openharmony/native"
    "${HOME}/Library/OpenHarmony/Sdk/12/native"
    "${HOME}/Library/Huawei/Sdk/openharmony/12/native"
    "/opt/ohos-sdk/native"
  )
  for dir in "${candidates[@]}"; do
    if [[ -d "${dir}/llvm/bin" ]]; then
      echo "${dir}"
      return 0
    fi
  done

  return 1
}

NDK_HOME="$(detect_ohos_ndk || true)"
if [[ -z "${NDK_HOME}" ]]; then
  echo "ERROR: OpenHarmony NDK not found." >&2
  echo "Install DevEco Studio or set OHOS_NDK_HOME=/path/to/openharmony/native" >&2
  exit 1
fi

TARGET="aarch64-unknown-linux-ohos"
LLVM_BIN="${NDK_HOME}/llvm/bin"
SYSROOT="${NDK_HOME}/sysroot"

CC_BIN="${LLVM_BIN}/aarch64-unknown-linux-ohos-clang"
CXX_BIN="${LLVM_BIN}/aarch64-unknown-linux-ohos-clang++"
AR_BIN="${LLVM_BIN}/llvm-ar"
RANLIB_BIN="${LLVM_BIN}/llvm-ranlib"

if [[ ! -x "${CC_BIN}" ]]; then
  echo "ERROR: Expected OHOS clang wrapper at ${CC_BIN}" >&2
  exit 1
fi

if ! rustup target list --installed | grep -qx "${TARGET}"; then
  echo "Installing Rust target ${TARGET}..."
  rustup target add "${TARGET}"
fi

export OHOS_NDK_HOME="${NDK_HOME}"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_LINKER="${CC_BIN}"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_AR="${AR_BIN}"
export CC_aarch64_unknown_linux_ohos="${CC_BIN}"
export CXX_aarch64_unknown_linux_ohos="${CXX_BIN}"
export AR_aarch64_unknown_linux_ohos="${AR_BIN}"
export RANLIB_aarch64_unknown_linux_ohos="${RANLIB_BIN}"
export CFLAGS_aarch64_unknown_linux_ohos="--sysroot=${SYSROOT} -D__MUSL__"
export CXXFLAGS_aarch64_unknown_linux_ohos="--sysroot=${SYSROOT} -D__MUSL__"

echo "[openlark-ohos] NDK:     ${NDK_HOME}"
echo "[openlark-ohos] Target:  ${TARGET}"
echo "[openlark-ohos] Profile: ${PROFILE}"

cd "${REPO_ROOT}"
# shellcheck disable=SC2086
cargo build --target "${TARGET}" -p openlark-hosts ${CARGO_FLAGS}

OUT_DIR="${REPO_ROOT}/target/${TARGET}/${PROFILE}"
SO_SRC="${OUT_DIR}/libopenlark_hosts.so"
A_SRC="${OUT_DIR}/libopenlark_hosts.a"

if [[ ! -f "${SO_SRC}" ]]; then
  echo "ERROR: Expected shared library not found at ${SO_SRC}" >&2
  exit 1
fi

LIBS_DST="${SCRIPT_DIR}/entry/libs/arm64-v8a"
INC_DST="${SCRIPT_DIR}/entry/src/main/cpp/include"
mkdir -p "${LIBS_DST}" "${INC_DST}"

cp -f "${SO_SRC}" "${LIBS_DST}/libopenlark_hosts.so"
cp -f "${REPO_ROOT}/mobile/include/openlark_mobile.h" "${INC_DST}/openlark_mobile.h"

echo "[openlark-ohos] Staged shared library: ${LIBS_DST}/libopenlark_hosts.so"
if [[ -f "${A_SRC}" ]]; then
  echo "[openlark-ohos] Built static library:  ${A_SRC}"
fi
echo "[openlark-ohos] Staged C FFI header:   ${INC_DST}/openlark_mobile.h"

if command -v file >/dev/null 2>&1; then
  file "${LIBS_DST}/libopenlark_hosts.so"
fi

if [[ -x "${LLVM_BIN}/llvm-nm" ]]; then
  SYM_COUNT="$("${LLVM_BIN}/llvm-nm" -D --defined-only "${LIBS_DST}/libopenlark_hosts.so" | grep -c ' openlark_mobile_' || true)"
  echo "[openlark-ohos] Exported openlark_mobile_* symbols: ${SYM_COUNT}"
fi
