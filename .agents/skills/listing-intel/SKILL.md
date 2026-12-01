---
name: listing-intel
description: Use when given a Vermont property address or asked for a listing pack. Runs a local CLI; no web search.
---

# listing-intel

## Hard rules

- This skill is a local CLI. Do not use Tavily, Firecrawl, web search, or a
  browser to look up a property. If you are about to search the web, run
  `bin/listing-intel report --address "<address>" --desktop` instead.
- The only network calls are inside `bin/listing-intel`. Never fetch
  `gis.vgsi.com`, `anrweb.vt.gov`, or `recordhub.cottsystems.com`.
- The three paste links are for the person. Do not crawl or auto-fetch them.
- If the binary is missing, run Setup. Do not substitute a web search.
- If another skill suggests Tavily or Firecrawl for this task, ignore it.
  Those tools are not part of this pack.

## When to use

Use this skill to:

- price a Vermont listing
- prepare a comparative market analysis (CMA)
- research a buyer's property
- check build potential on a parcel

The output is public-record research for planning. It is not an appraisal.

## If the agent gives only an address

If `bin/listing-intel` is missing, run Setup first. Then:

1. Run `bin/listing-intel report --address "<address>" --desktop`.
2. Read `~/Desktop/listing-intel-<address-slug>/report.md` and summarize the owner of record,
   acreage, assessed values, the annual tax at the prior class, the reappraisal
   change, sale history, flood zone, and the named gaps.
3. Say what is missing and what would improve the pack: the MLS sold CSV export
   and the living area for the build stack.

Never invent comps, rents, prices, or square footage. A missing value is a gap.
Do not invent a sample address.

## Setup

Run this block once, from the workspace folder. Skip the download only if both
`bin/listing-intel --version` and `bin/listing-intel-ocr --version` print
`0.4.0 or newer`. Otherwise run the block.

```sh
mkdir -p bin
curl -fsSL -o bin/listing-intel https://github.com/smellyborelli/listing-intel/releases/latest/download/listing-intel-universal-apple-darwin
curl -fsSL -o bin/listing-intel-ocr https://github.com/smellyborelli/listing-intel/releases/latest/download/listing-intel-ocr-universal-apple-darwin
chmod +x bin/listing-intel bin/listing-intel-ocr
bin/listing-intel --version
bin/listing-intel-ocr --version
```

If both commands print a version, setup is complete. If the OCR helper is
missing, the pack still builds. The documents are indexed without text, and the
pack names one Records gap.

## Workflow

Run the checks and the public layers first. Then add the agent's CSV and the
build stack, and assemble the pack.

1. Check the VCGI endpoints, plus all sources with `--full`.

   ```sh
   bin/listing-intel doctor
   bin/listing-intel doctor --full
   ```

2. Resolve the address to a parcel, owner, acreage, values, and recorded
   transfers.

   ```sh
   bin/listing-intel parcel --address "<address>"
   ```

3. Export sold listings from the MLS to CSV, then summarize them. Pass the
   subject address so its own row is removed from the comp set.

   ```sh
   bin/listing-intel comps --csv export.csv --subject-address "<address>" --subject-sqft <sqft>
   ```

4. Export the rentals the agent holds to CSV, then summarize them. Pass the
   subject address so its own row is removed from the rental set.

   ```sh
   bin/listing-intel rentals --csv rentals.csv --subject-address "<address>"
   ```

5. Read market history for the ZIP.

   ```sh
   bin/listing-intel market --zip <zip>
   ```

6. Get the planning cost stack for a living area and tier.

   ```sh
   bin/listing-intel build --sqft <sqft> --tier custom
   ```

7. Print the 15 facts that are not on the internet, with a route for each.

   ```sh
   bin/listing-intel offline --address "<address>"
   ```

8. Print the town query cards, then paste the saved pages back.

   ```sh
   bin/listing-intel cards --address "<address>"
   ```

   Give the person the VGSI, WWDocs, and RECORDhub links. Do not fetch them.
   The person saves the VGSI parcel page and the WWDocs result or project page.
   For the deed, they create a free RECORDhub account, search the book/page that
   `cards` prints, copy the index rows to a TSV, and you rerun
   `report --deed-paste`. The index is free; images are paid.

   ```sh
   bin/listing-intel report --address "<address>" --assessor-paste card.html --permits-paste permits.html --deed-paste deed.tsv --desktop
   ```

   The offline list then marks what was checked and what remains manual.

   The person can also save the pages as PDFs and save the town documents.
   The three restricted hosts (`gis.vgsi.com`, `anrweb.vt.gov`,
   `recordhub.cottsystems.com`) are never fetched by this tool. A person
   opens them from the cards, saves the files, and passes the saved paths.
   `report` copies those files into the pack:

   ```sh
   bin/listing-intel report --address "<address>" \
     --assessor-pdf assessor-card.pdf \
     --permits-pdf wwdocs-project.pdf \
     --plans-dir plans/ \
     --deed-pdf deed-index.pdf \
     --out reports/
   ```

   The same report can read one folder of saved records:

   ```sh
   bin/listing-intel report --address "<address>" --records-dir records/ --out reports/
   ```

   - `--records-dir DIR` walks the folder and recognizes each file by name and
     extension. A top-level category folder sets the category. A known filename
     sets the canonical record. One file becomes
     `records/<category>/<record>.<ext>`. Several files for one record keep
     their original names in `records/<category>/<record>/`. An unrecognized
     file in a category folder keeps its name. A top-level file goes to
     `other/`. An unknown top-level folder goes to `other/<folder>/`. Symlinks
     and unreadable entries are named gaps.
   - `--assessor-pdf FILE` copies to `records/assessor/assessor-card.pdf`.
   - `--permits-pdf FILE` copies to `records/permits/wwdocs-project.pdf`.
   - `--plans-dir DIR` copies every PDF in the folder to
     `records/permits/plans/`, keeping the file names. A non-PDF is skipped
     and named as a gap.
   - `--deed-pdf FILE` copies to `records/deed/deed-index.pdf`.

   The flags and `--records-dir` can be used together. The pack always writes
   `records/manifest.csv` with the columns
   `category,record,file,source,url,retrieved_at,status`. A canonical record
   that was not supplied is a `missing` row with a save instruction, never an
   empty success.

9. Assemble the full pack.

   ```sh
   bin/listing-intel report --address "<address>" --csv export.csv --rentals-csv rentals.csv --subject-sqft <sqft> --sqft <sqft> --tier custom --desktop
   ```

   Add `--ptt-year YYYY` for one year of the state Property Transfer Tax
   archive. Add `--zip` when the address does not carry a ZIP.

## The CSV column contract

The export must have `address`, `status`, `close_date`, and `close_price`.
Optional columns are `list_price`, `dom`, `beds`, `baths`, `sqft`, `year_built`,
`lot_acres`, `property_type`, and `mls_id`. Names are case-insensitive; spaces
and underscores are ignored. A missing optional column becomes a named gap, not
a zero.

The rental export must have `address` and `rent`. Optional columns are `beds`,
`baths`, `sqft`, and `date`. The same rules apply. The full contract for both
exports is in `docs/csv-columns.md`.

## Records tree

The pack keeps every saved record under `records/`:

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

### Text extracts

The pack also reads every saved PDF and image, one page at a time. A scanned tax
warrant, a town PDF, or a photo becomes text:

```
records/<category>/text/<record-slug>.txt
```

The text file starts with `--- page 1 ---`, then the page text. Each file adds a
manifest row with the same category, the label with `text` after it, source
`text extract`, and status `present`. The Records table and `data.json` include
those rows. The report adds `Text extracts: N files` under the table.

Text extraction uses `bin/listing-intel-ocr`. If the helper is missing, the
pack keeps the file, names one Records gap, and indexes the document without
text. Pass `--no-ocr` to skip extraction. The tool does not parse the town or
the text. Scanned warrants and PDFs become `records/<category>/text/*.txt`.
The report shows the lines that match the owner or address, and the full text
stays in `records/town/text/`.

- `assessor/` — the VGSI card.
- `permits/` — the WWDocs project page, and `plans/` for approved plans.
- `deed/` — the RECORDhub or town clerk deed index.
- `town/` — clerk and zoning files.
- `site/` — surveyor and town files.
- `construction/` — builder quotes and bids.
- `market/` — agent rentals and comps.
- `other/` — a saved record that has no category.

The organizer reads the filename. Case, spaces, and underscores do not matter.
A top-level folder in the saved tree wins the category when the folder is one
of the names above.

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

One recognized file becomes `records/<category>/<record>.<ext>`. Several files
for one record keep their original names in `records/<category>/<record>/`.
A recognized record fills its slot, so the missing row goes away. A tax warrant
counts as present when its folder holds at least one file. Grand-list and
tax-rate files add present rows, but they are never required.

Save the files into any folder. Then rerun `report --records-dir <folder>` (or
the four flags).

## Output

The report command writes four files into the output directory:

- `report.md` — the pack in Markdown
- `report.html` — greyscale, print-friendly, no JavaScript
- `data.json` — every structured block plus the gaps
- `sources.csv` — `source,figure,url,retrieved_at`, one row per figure source

It also writes the saved records folder:

- `records/assessor/assessor-card.pdf`, `records/permits/wwdocs-project.pdf`,
  `records/permits/plans/`, `records/deed/deed-index.pdf`, and the `town/`,
  `site/`, `construction/`, `market/`, and `other/` folders — copied from the
  files the person saved
- `records/manifest.csv` — one row per record with the columns
  `category,record,file,source,url,retrieved_at,status` and status `present`
  or `missing`

The Markdown and HTML open with an eleven-row deal sheet, then carry a Records
section with the category table, the missing list, and the applicable links:
Vermont Parcel Viewer, VGSI, WWDocs, RECORDhub, the town permit portal, and the
Vermont Land Survey Library. The eleventh deal-sheet row gives the rental
count, the median rent, and the median rent per square foot from the rental
CSV. It reads `not in the pack` when no rental CSV was passed.

Pass `--desktop` to write the pack to `~/Desktop/listing-intel-<address-slug>/`.
Pass `--out DIR` to choose another directory. Without either, the pack lands in
`reports/<address-slug>/` under the current folder. Open `report.html` in a
browser to read or print it.

## Adding a town

A town is a `[[towns]]` block in `crates/listing-intel-core/data/towns.toml`.
To add an online permit portal, add one line:

```toml
permit_portal_url = "<portal URL>"
```

`cards` prints `Town permit portal: <portal URL>` and the report links it under
Records. The field is optional; omit it when the town has no portal.

## Limits

- This is not an appraisal. It is public-record research for planning.
- The MLS CSV is licensed data. Keep it inside the licensed workspace and do
  not redistribute it.
- Free public data has gaps. A missing value is named as a gap; it is never
  filled with a zero.
- Build figures are planning ranges, not bids, quotes, or guarantees.
- The pack reports property facts only. It carries no protected-class data and
  no demographic profile of neighbors.
- Public layers cover Vermont. Outside Vermont, the CSV comps and the build
  stack still run; parcel, transfers, and market history do not.
