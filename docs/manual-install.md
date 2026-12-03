# Manual install

The one-command install is the supported path. It copies the skill to
`~/.agents/skills/listing-intel` and puts both binaries in that skill's `bin/`.

To install only the binaries into another folder, for a project-local skill:

```sh
bash scripts/install.sh [DIR]
```

The script downloads the latest CLI and OCR helper into `DIR/bin` and checks
both. To work inside a checkout instead, run it with `DIR` set to the repo
root; `bin/listing-intel` then sits next to `.agents/skills`.

If macOS blocks a binary, clear the quarantine flag:

```sh
xattr -d com.apple.quarantine bin/listing-intel bin/listing-intel-ocr
```
