---
name: listing-intel
description: Use when given a Vermont property address or asked for a listing pack.
metadata:
  version: 0.5.7
---

# listing-intel

One address becomes a folder: report, data, sources, and the saved public
records.

## Rules

- The CLI is the source for parcel, owner, transfers, town values, flood,
  market, comps, and the build stack. Run it; do not invent a value.
- The three restricted sites — `gis.vgsi.com`, `anrweb.vt.gov`,
  `recordhub.cottsystems.com` — are opened in the browser and saved as a person
  would. Never write a fetch loop, a headless crawl, or a login bypass. If a
  login or payment blocks the file, ask the person for it.
- The CLI itself never requests those three hosts.
- The MLS/listing page is allowed for price, status, MLS id, beds, baths, sqft,
  year, and lot. Label it `listing`. It is not a source for owner, assessment,
  tax, deed, permits, or flood.
- The MLS export is licensed. Keep the CSV and the comps inside the agent's
  licensed workspace. Never commit or publish them.
- A web search may find the listing page and the official town site. Copy a
  value from the page, never from a search snippet.
- Browser pages are the expensive part. Use the browser only when the page
  needs a form, a login, or live JavaScript. Static pages and PDFs: direct page
  read or download; no browser tab.
- No screenshots unless the file cannot be saved as PDF or HTML. Never
  screenshot a list, a search result, or a PDF. Close the tab when saved.
- A missing value is a gap. Never fill it.

## Install

From the downloaded folder:

```sh
bash scripts/install-skill.sh
```

The skill lands in `~/.agents/skills/listing-intel` with both binaries in
`bin/`. Restart Antigravity. Run the commands below from that folder; if your
shell is elsewhere, use the absolute path.

The first run asks for two PrimeMLS CSVs: the sold export and the active
export. Steps are in `## CMA`; the files stay local.

## One address

```sh
cd ~/.agents/skills/listing-intel
bin/listing-intel report --address "<address>" --desktop \
  [--sqft <living area>] [--list-price <price>] [--year <year>] \
  [--beds <n>] [--baths <n>] [--acres <acres>] \
  [--listing-url <url>] [--mls-id <id>] \
  [--tax <annual tax>] [--last-sale-date <date>] [--last-sale-price <price>] \
  [--book <book>] [--page <page>] \
  [--town-record-url <url>] [--town-record-label <name>] \
  [--deed-date <date>] [--deed-book <book>] [--deed-page <page>]
bin/listing-intel cards --address "<address>"
```

When you read the listing page, record the page URL and the MLS id, then pass
both flags: `--listing-url <url> --mls-id <id>`. Pass the listing values the
page gives (`--sqft`, `--list-price`, `--year`, `--beds`, `--baths`,
`--acres`). The Build table uses them and prints only the known rows. The deal
sheet adds a `Listing: MLS id, list price` row with source `listing` when
either is present, and `sources.csv` gains one `listing` row with the page URL
and the same figures, so the row traces inside the pack. Do not pass an empty
flag.

When the report names a public town record, read it. Copy its annual tax, last
sale, and current deed, then rerun with `--tax`, `--last-sale-date`,
`--last-sale-price`, `--book`, `--page`, `--town-record-url`, and
`--deed-date`, `--deed-book`, `--deed-page`. Name the page with
`--town-record-label` when its own name is clearer than "town record". The deal
sheet and `sources.csv` then carry the facts and the page they came from; do
not leave them only in the chat.

The report's last line is `Pack: <path>`. Open that folder. Read the sections
that exist in `report.md`; empty sections are omitted. Do not read the full
text files, the OCR text, or the PDFs.

The first report is the public record. If no MLS export was passed, the chat
answer ends with the Full CMA block and asks for the two CSVs; the report does
not carry instructions.

## Records

Attempt every source for every address. Save what exists. A pack with zero
saved records is acceptable when the sources were tried; the report keeps the
Pull these yourself links.

- Static town, lister, clerk, planning, and MLS pages and PDFs: direct page
  read or download. No browser. One search for the official page; take the
  latest file; stop.
- The three restricted hosts: one browser subagent per page. Exact URL; fill
  the form; save the result; stop. No screenshots, no site exploration.
- A RECORDhub login or payment is the person's; ask and name the blocker.

1. Town site: download the latest grand list, tax rates, tax bill, zoning, and
   lister card.
2. WWDocs: browser, SPAN search, save the project page and the plan PDFs.
3. Assessor: open the link the report gives in Pull these yourself; save the
   card or record page.
4. Land records: open the report's land-records link; save the deed index.
5. Put the files in `records/` with these names, then rerun.

```sh
bin/listing-intel report --address "<address>" --records-dir records/ --desktop
```

```
assessor-card.pdf
wwdocs-project.pdf
plans/*.pdf
deed-index.pdf
grand-list.pdf
tax-rates.pdf
tax-bill.pdf
tax-warrant/*
zoning.pdf
certificate-of-occupancy.pdf
road-class.pdf
utilities.pdf
survey.pdf
site-plan.pdf
bids.pdf
```

The report's links are town-specific. Use the assessor, land-records, and tax
links it gives. The three restricted hosts still need a browser save. If a site
needs a login or payment, ask the person and name the blocker in the pack.

Read the saved lister card or tax bill. Pass its annual tax, last sale, and
deed facts with the report flags. Cite the record in the chat.

## CMA

The public record is not a CMA. The sold comps, active competition, and
size-only range come from two licensed PrimeMLS exports:

- Sold/closed, last 12–24 months, CSV.
- Active, pending, or coming soon, CSV.

In PrimeMLS, search the town, set the status, and use the export/save control
on the results grid; choose CSV. The default headers are fine: the tool matches
`Sold Price`, `sold_price`, and `SOLDPRICE` the same. Keep both files local;
they are licensed.

```sh
bin/listing-intel report --address "<address>" \
  --csv solds.csv --active-csv actives.csv \
  --subject-sqft <sqft> --desktop
```

The tool produces the sold table, metrics, active table, and size-only range.
It does not adjust for condition, view, water, lot, or time; the agent reviews
those. A CMA is the agent's report, not the tool's. Full steps:
`docs/mls-export.md`.

## Chat

Open with the pack path, then the snapshot. Short labelled lines; not the
deal-sheet table.

```
## <address>

**<price/status>** · MLS <id> [listing]
**Specs:** <beds> bd · <baths> ba · <sqft> sqft · built <year> · <acres> ac [listing/pack]
**Parcel:** SPAN <span> · parcel <id> · <owner> [VCGI]
**Sale & deed:** last sale <date> <price>, deed <book/page>; current deed <date> <book/page> [town]
**Assessment & tax:** <assessed> · <annual tax> [town]
**Flood:** <zone> · SFHA <yes/no> [FEMA]
**Comps:** <N> sold · median <$> · <$/sqft> · range <$low>–<$high>; <N> active · median list <$> [MLS]
**Market:** <county> HPI <index> (<yoy>) · 30-yr <rate>% · ZIP home value <$> (<yoy>) · for-sale <N> (<yoy>) [FRED/Zillow]
**Public records:** <N> saved — <permits, plans, deed, town files>; missing rows and the pack's links
**Gaps:** <the three facts that would most improve the pack>
```

Quote the record file when a town value comes from a saved document. Quote the
listing when a spec comes from the listing page. The MLS id in that first line
is the id passed with `--mls-id`; `sources.csv` carries it with the listing
URL, so the id traces to the pack. If the listing page is not available, say
so; do not invent price, beds, baths, or square footage.

## Fact check

Before the chat answer, check the pack:

- Every figure in the chat traces to the pack or the listing page.
- The deal sheet agrees with the assessor card and grand-list text, and every
  town-record fact it carries has its `sources.csv` row.
- The Market header county matches the town's county. Never infer the county
  from the ZIP.
- A source that was not queried is not a negative. Do not write "no recorded
  transfers" when the deed index was not queried.
- Do not claim a link the pack does not have. Name the gap.
- When you name a missing $/sqft, say sold $/sqft; the list $/sqft is in the pack.
- Each town-text excerpt contains the matched owner or address line; drop
  every excerpt that does not.
- No section is a placeholder; a section with no data is absent.
- The record count matches the deduped files.

Missing stays missing; do not fill it.

When the pack has no sold CSV or no active CSV, end the first output with:

```
## Full CMA

The public record is not a CMA. If you want a full CMA, here is what I need:

- PrimeMLS sold export, last 12–24 months, CSV.
- PrimeMLS active/pending export, CSV.
- Subject: beds, baths, sqft, year, lot; condition and updates;
  view, water, frontage; any comps to exclude.
- PrimeMLS → Search → Sold/Active → Export CSV. Keep the files local.

Then rerun:

bin/listing-intel report --address "<address>" --csv solds.csv \
  --active-csv actives.csv --subject-sqft <sqft> --desktop
```

## Output

```
<pack>/report.md      the full pack
<pack>/report.html    print-friendly
<pack>/data.json      structured blocks
<pack>/sources.csv    source, figure, url, retrieved_at
<pack>/records/       saved PDFs and text extracts
```

The records are the originals the agent saved. `records/manifest.csv` lists
every one and every missing one.

## Limits

Not an appraisal. Public-record research for planning. The comps and range are
a draft; the agent's review and adjustments make the CMA. MLS data is licensed;
keep it local. Free public data has gaps; name them.
