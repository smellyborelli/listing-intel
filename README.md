# listing-intel

listing-intel builds a property research pack for a Vermont listing or buyer. Give it an address. It collects the public record: parcel, owner, acreage, recorded transfers, market history, the FEMA flood zone, a build cost stack, and the facts that are not on the internet. It adds comps from your own MLS CSV export. It writes Markdown, HTML, JSON, and a source table. Every figure carries a source and a retrieval date. The public layers are Vermont. The comps and build stack work in any state.

## For the friend

1. Download the ZIP.
2. Unzip it.
3. Open the folder in Google Antigravity.
4. Paste the setup prompt below into a new chat.

The prompt installs the binary and starts the skill. Then one address makes a
property pack.

## Setup prompt

Copy this whole block into Antigravity after opening the folder:

```text
Work in this folder. Read .agents/skills/listing-intel/SKILL.md and follow it.

If `bin/listing-intel --version` does not print `listing-intel 0.5.0` or newer, run:

mkdir -p bin
curl -fsSL -o bin/listing-intel https://github.com/smellyborelli/listing-intel/releases/latest/download/listing-intel-universal-apple-darwin
curl -fsSL -o bin/listing-intel-ocr https://github.com/smellyborelli/listing-intel/releases/latest/download/listing-intel-ocr-universal-apple-darwin
chmod +x bin/listing-intel bin/listing-intel-ocr
bin/listing-intel --version
bin/listing-intel-ocr --version

The version check covers the CLI. A missing OCR helper is a soft gap. The pack
still builds, and documents are indexed without text.

Do not use Tavily, Firecrawl, web search, or a browser to look up property data.
The local CLI does the network work. Never fetch gis.vgsi.com, anrweb.vt.gov, or
recordhub.cottsystems.com.

Ask me for one Vermont property address. Then run:

bin/listing-intel report --address "<address>" --desktop

Read the report and give me the deal sheet first, then the named gaps.

Then run:

bin/listing-intel cards --address "<address>"

Give me the links and tell me exactly which PDFs to save. When I give you the
files, rerun report with --assessor-pdf, --permits-pdf, --plans-dir, and
--deed-pdf. Never invent comps, rents, prices, or square footage. A missing
value is a gap.
```

## Manual install

Run these commands in the workspace folder:

```sh
mkdir -p bin
curl -fsSL -o bin/listing-intel https://github.com/smellyborelli/listing-intel/releases/latest/download/listing-intel-universal-apple-darwin
curl -fsSL -o bin/listing-intel-ocr https://github.com/smellyborelli/listing-intel/releases/latest/download/listing-intel-ocr-universal-apple-darwin
chmod +x bin/listing-intel bin/listing-intel-ocr
bin/listing-intel --version
bin/listing-intel-ocr --version
```

Or run `bash scripts/install.sh [DIR]`. The script downloads the latest CLI and
OCR helper into `DIR/bin` and checks both.

If macOS blocks a binary, clear the quarantine flag:

```sh
xattr -d com.apple.quarantine bin/listing-intel bin/listing-intel-ocr
```

## Commands

| Command | Purpose |
|---|---|
| `listing-intel parcel --address ADDR` | Resolve the parcel, owner, acreage, values, and transfers |
| `listing-intel ptt --span SPAN --year YYYY` | Read one year of the state Property Transfer Tax archive |
| `listing-intel comps --csv FILE` | Filter and summarize the MLS CSV export |
| `listing-intel rentals --csv FILE` | Summarize the rental CSV export |
| `listing-intel market --zip <zip>` | Read ZHVI, inventory, median sale, HPI, and mortgage history |
| `listing-intel build --sqft N --tier custom` | Show the cost stack and all-in planning ranges |
| `listing-intel offline --address ADDR` | List the 15 facts that are not on the net, with a route for each |
| `listing-intel town --address ADDR` | Read the town grand list assessment and current tax rates |
| `listing-intel cards --address ADDR` | Print the VGSI, WWDocs, and RECORDhub query cards |
| `listing-intel report --address ADDR --desktop` | Write the pack to `~/Desktop/listing-intel-<slug>/` |
| `listing-intel report --address ADDR --csv FILE --out DIR` | Assemble `report.md`, `report.html`, `data.json`, and `sources.csv` |
| `listing-intel report --assessor-paste FILE` | Attach a saved VGSI assessor parcel page to the pack |
| `listing-intel report --permits-paste FILE` | Attach a saved VTDEC WWDocs results or project page |
| `listing-intel report --deed-paste FILE` | Attach RECORDhub deed index rows copied into a TSV or CSV |
| `listing-intel report --records-dir DIR` | Copy saved records into the category tree |
| `listing-intel report --no-ocr` | Skip text extraction for saved PDFs and images |
| `listing-intel report --assessor-pdf FILE` | Copy a saved VGSI card to `records/assessor/assessor-card.pdf` |
| `listing-intel report --permits-pdf FILE` | Copy a saved WWDocs project page to `records/permits/wwdocs-project.pdf` |
| `listing-intel report --plans-dir DIR` | Copy every PDF in the folder to `records/permits/plans/` |
| `listing-intel report --deed-pdf FILE` | Copy a saved RECORDhub index to `records/deed/deed-index.pdf` |
| `listing-intel doctor` | Check the VCGI endpoints, plus all sources with `--full` |

The report also takes `--rentals-csv`, `--town`, `--zip`, `--subject-sqft`, `--sqft`, `--tier`, and `--ptt-year`. Without `--out` or `--desktop`, it writes to `reports/<address-slug>/`.

The PDF flags and `--records-dir` copy files a person already saved. The tool never fetches `gis.vgsi.com`, `anrweb.vt.gov`, or `recordhub.cottsystems.com`. Every pack writes `records/manifest.csv`; an unsupplied canonical record is a `missing` row with a save instruction. The Markdown and HTML open with an eleven-row deal sheet and carry a Records section with the category table, the missing list, and the applicable parcel, permit, deed, and survey links. The eleventh deal-sheet row gives the rental count, the median rent, and the median rent per square foot from the rental CSV. It reads `not in the pack` when no rental CSV was passed.

## Records tree

`report` keeps saved records under `records/` in this tree:

```
records/assessor/assessor-card.pdf
records/permits/wwdocs-project.pdf
records/permits/plans/<file>
records/deed/deed-index.pdf
records/town/grand-list.pdf
records/town/tax-rates.pdf
records/town/tax-bill.pdf
records/town/tax-warrant/<file>
records/town/zoning.pdf
records/town/certificate-of-occupancy.pdf
records/town/road-class.pdf
records/town/utilities.pdf
records/site/survey.pdf
records/site/site-plan.pdf
records/construction/bids.pdf
records/market/rentals.<ext>
records/market/comps.<ext>
records/other/<folder>/<file>
```

Every saved PDF and image is also read, one page at a time. The text lands in
`records/<category>/text/<record-slug>.txt`, starting with `--- page 1 ---`.
Each text file adds a manifest row with source `text extract`, and the Records
section adds `Text extracts: N files`. A scanned tax warrant or a town PDF
becomes text this way. Pass `--no-ocr` to skip extraction. If
`bin/listing-intel-ocr` is missing, the pack keeps the file and names one gap.
The tool does not parse the town from the text. The text is the record. The report shows the lines that match the owner or address, and the full text stays in `records/town/text/`.

Use `--records-dir DIR` to copy one folder of saved files. The walk is recursive. The organizer reads each filename; case, spaces, and underscores do not matter. A top-level subfolder named for a category wins the category. A recognized filename sets the canonical record. One file becomes `records/<category>/<record>.<ext>`. Several files for one record keep their original names in `records/<category>/<record>/`. A file at the top level goes to `other/`. An unknown top-level subfolder goes to `other/<folder>/`. The tool copies only regular files, skips symlinks, and names an unreadable entry as a gap.

| The filename has | Category | Record |
| --- | --- | --- |
| `grandlist`, `grand-list`, `gl` | Town | `grand-list` |
| `rate`, `taxrate`, `tax-rate` | Town | `tax-rates` |
| `warrant`, `delinq`, `book<digits>pg`, `book<digits>page` | Town | `tax-warrant` |
| `taxbill`, `tax-bill`, `bill` | Town | `tax-bill` |
| `zoning` | Town | `zoning` |
| `certificateofoccupancy`, `certificate-occupancy`, `co` | Town | `certificate-of-occupancy` |
| `road` | Town | `road-class` |
| `utility`, `utilities`, `water`, `sewer` | Town | `utilities` |
| `survey`, `plat` | Site | `survey` |
| `siteplan`, `site-plan`, `plotplan`, `plot-plan`, `topo`, `overlay` | Site | `site-plan` |
| `deed`, `recordhub` | Deed | `deed-index` |
| `ww-`, `permit`, `plan` | Permits | `plans` |
| `assessor`, `propertycard`, `property-card`, `vgsi`, `card` | Assessor | `assessor-card` |
| `bid`, `quote`, `contractor`, `buildcost`, `build-cost`, `builder` | Construction | `bids` |
| `rent` | Market | `rentals` |
| `comp`, `mls` | Market | `comps` |

A recognized record fills its slot, so the missing row goes away. A tax warrant counts as present when its folder holds at least one file. Grand-list and tax-rate files add present rows, but they are never required.

The manifest has the columns `category,record,file,source,url,retrieved_at,status`. `record` is the canonical record when the organizer renamed the file, or the original stem when it kept the name. `url` is the known source URL or blank. `retrieved_at` is the pack date. Each required record has a `missing` row when absent: the assessor card, the WWDocs project, the plans, the deed index, the town tax bill, warrant, zoning, certificate of occupancy, road class, and utilities, the site survey and site plan, and the construction bids.

## Adding a town

A town is a `[[towns]]` block in `crates/listing-intel-core/data/towns.toml`. An online permit portal is one optional line:

```toml
permit_portal_url = "<portal URL>"
```

`cards` prints it and the report links it under Records. Omit the line when the town has no portal.

## Free data rule

Every source is free and public. The tool uses no paid data key and no paid model key. It does not scrape portals that forbid scraping. Comps come from the agent's own MLS export, and rentals from the agent's own rental export, which the agent is licensed to use.

## Limits

- This is not an appraisal. It is public-record research for planning.
- The MLS CSV is licensed data. Keep it in the licensed workspace and do not redistribute it.
- Free public data has gaps. The tool names a missing value as a gap. It never fills the gap with a zero.
- Build figures are planning ranges. They are not bids, quotes, or guarantees.
- The pack reports property facts only. It carries no protected-class data and no demographic profile of neighbors.

## Repo layout

```text
Cargo.toml                      workspace and release profile
crates/listing-intel-core/      library: public sources, comps, market, report
crates/listing-intel-cli/       binary: the listing-intel command
.agents/skills/listing-intel/   skill for Google Antigravity
.github/workflows/              CI and release jobs
scripts/install.sh              download the latest release
fixtures/                       offline test data
docs/csv-columns.md             MLS and rental CSV column contract
```
