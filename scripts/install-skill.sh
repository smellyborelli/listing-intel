#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST="${HOME}/.agents/skills/listing-intel"

mkdir -p "${DEST}/bin"
cp "${ROOT}/.agents/skills/listing-intel/SKILL.md" "${DEST}/SKILL.md"

if [ -x "${ROOT}/bin/listing-intel" ] && [ -x "${ROOT}/bin/listing-intel-ocr" ]; then
  cp "${ROOT}/bin/listing-intel" "${DEST}/bin/listing-intel"
  cp "${ROOT}/bin/listing-intel-ocr" "${DEST}/bin/listing-intel-ocr"
else
  bash "${ROOT}/scripts/install.sh" "${DEST}"
fi

chmod +x "${DEST}/bin/listing-intel" "${DEST}/bin/listing-intel-ocr"
"${DEST}/bin/listing-intel" --version
"${DEST}/bin/listing-intel-ocr" --version
printf 'Installed: %s\n' "${DEST}/SKILL.md"
printf 'Restart Antigravity; the listing-intel skill is loaded.\n'
