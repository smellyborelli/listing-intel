#!/usr/bin/env bash
set -euo pipefail

dest="${1:-.}"
bin_dir="${dest%/}/bin"
bin="${bin_dir}/listing-intel"
ocr="${bin_dir}/listing-intel-ocr"
base="https://github.com/smellyborelli/listing-intel/releases/latest/download"
url="${base}/listing-intel-universal-apple-darwin"
ocr_url="${base}/listing-intel-ocr-universal-apple-darwin"

mkdir -p "${bin_dir}"
curl -fsSL -o "${bin}" "${url}"
curl -fsSL -o "${ocr}" "${ocr_url}"
chmod +x "${bin}" "${ocr}"

if ! "${bin}" --version; then
  echo "The version check failed. If macOS quarantined the download, clear it with:" >&2
  echo "  xattr -d com.apple.quarantine ${bin}" >&2
  exit 1
fi

if ! "${ocr}" --version; then
  echo "The OCR helper check failed. If macOS quarantined the download, clear it with:" >&2
  echo "  xattr -d com.apple.quarantine ${ocr}" >&2
  exit 1
fi
