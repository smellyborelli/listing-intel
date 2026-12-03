# listing-intel

One Vermont address in, one property research pack out.

Give it an address. It writes a folder on your Desktop with the public record:
the parcel and owner, acreage, recorded sales, the FEMA flood zone, the
existing building facts, and the town assessment and tax. Add your MLS sold and
active exports and it adds comps. Every figure carries a source and a date.

## Install

1. Download the ZIP and unzip it.
2. In Terminal, from the unzipped folder:

   ```sh
   bash scripts/install-skill.sh
   ```

3. Restart Antigravity.

The installer puts the skill in `~/.agents/skills/listing-intel` with the CLI
and the OCR helper in its `bin/`. Antigravity loads it by name.

Or paste this into Antigravity and let it install the skill for you:

```text
Install the listing-intel skill on this Mac.

Download https://github.com/smellyborelli/listing-intel/archive/refs/heads/main.zip,
unzip it, and run `bash scripts/install-skill.sh` from the unzipped folder.

Check that `~/.agents/skills/listing-intel/bin/listing-intel --version` and
`~/.agents/skills/listing-intel/bin/listing-intel-ocr --version` each print a
version. If macOS blocks either binary, run
`xattr -d com.apple.quarantine` on it.

Then tell me to restart Antigravity and start a new chat.
```

## Use

Start a new chat and paste:

```text
Use the listing-intel skill. Ask me for one Vermont property address, then run
its workflow. Present the chat snapshot, not the deal-sheet table. Show the
pack path and open it. Do not stop at the report: run the Records loop for the
assessor card, the town files, the WWDocs permits and plans, and the deed
index, then rerun with --records-dir.

After the first report, ask me for the PrimeMLS sold and active CSV exports and
give me the export steps. Rerun with --csv, --active-csv, and --subject-sqft.
```

The first run asks for one address. The pack lands on your Desktop and the
report opens in the browser.

## What you get

- `report.html` and `report.md`: the property, the deal sheet, the town text,
  the sales, the records, the market, and the building facts.
- `data.json` and `sources.csv`: the same facts for a machine.
- `records/`: the PDFs and images you saved, filed by category, with a
  manifest.
- A links blip for the records that need a person: the assessor card, the town
  files, the WWDocs permits and plans, and the deed index.

## What it is not

- Not an appraisal. Public-record research for planning.
- Free public sources. No paid data key, no scraping of portals that forbid it.
- The MLS exports are licensed. Keep them local.
- A missing value is named, never filled with a zero.

## More

- Commands: [docs/commands.md](docs/commands.md)
- Records, filenames, and the manifest: [docs/records.md](docs/records.md)
- Adding a town: [docs/towns.md](docs/towns.md)
- Manual install: [docs/manual-install.md](docs/manual-install.md)
- MLS export steps: [docs/mls-export.md](docs/mls-export.md)
- CSV columns: [docs/csv-columns.md](docs/csv-columns.md)
