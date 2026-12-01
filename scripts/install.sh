#!/usr/bin/env bash
set -euo pipefail

dest="${1:-.}"
bin_dir="${dest%/}/bin"
bin="${bin_dir}/listing-intel"
url="https://github.com/smellyborelli/listing-intel/releases/latest/download/listing-intel-universal-apple-darwin"

mkdir -p "${bin_dir}"
curl -fsSL -o "${bin}" "${url}"
chmod +x "${bin}"

if ! "${bin}" --version; then
  echo "The version check failed. If macOS quarantined the download, clear it with:" >&2
  echo "  xattr -d com.apple.quarantine ${bin}" >&2
  exit 1
fi
