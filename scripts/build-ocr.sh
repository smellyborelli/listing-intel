#!/usr/bin/env bash
set -euo pipefail

mkdir -p bin

swiftc -O -target arm64-apple-macosx13.0 scripts/ocr.swift \
  -framework Vision -framework PDFKit -framework AppKit -o /tmp/ocr-arm64
swiftc -O -target x86_64-apple-macosx13.0 scripts/ocr.swift \
  -framework Vision -framework PDFKit -framework AppKit -o /tmp/ocr-x86_64
lipo -create /tmp/ocr-arm64 /tmp/ocr-x86_64 -output bin/listing-intel-ocr
lipo -info bin/listing-intel-ocr
