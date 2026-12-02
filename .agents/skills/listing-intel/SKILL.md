---
name: listing-intel
description: Use when given a Vermont property address or asked for a listing pack.
metadata:
  version: 0.5.4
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
  [--beds <n>] [--baths <n>]
bin/listing-intel cards --address "<address>"
```

Pass the listing values the listing page gives (`--sqft`, `--list-price`,
`--year`, `--beds`, `--baths`). The Build table uses them and prints only the
known rows.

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
3. VGSI: browser, parcel page, save the card.
4. Town clerk: download the deed index or land-records page.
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

If the town has no VGSI card or no RECORDhub tenant, search the official town
site for the lister's property card and the clerk's land records, and save
those with a direct download. If a site needs a login or payment, ask the
person for the file and name the blocker in the pack.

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
**Parcel:** SPAN <span> · <owner> · last sale <date> <price> [VCGI]
**Assessment & tax:** <assessed> · <annual tax> [town]
**Flood:** <zone> · SFHA <yes/no> [FEMA]
**Comps:** <N> sold · median <$> · <$/sqft> · range <$low>–<$high>; <N> active · median list <$> [MLS]
**Market:** 30-yr <rate>% · ZIP home value <$> (<yoy>) · for-sale <N> (<yoy>) [FRED/Zillow]
**Public records:** <N> saved — <permits, plans, deed, town files>; pull links in the pack
**Gaps:** <the three facts that would most improve the pack>
```

Quote the record file when a town value comes from a saved document. Quote the
listing when a spec comes from the listing page. If the listing page is not
available, say so; do not invent price, beds, baths, or square footage.

## Fact check

Before the chat answer, check the pack:

- Every figure in the chat traces to the pack or the listing page.
- The deal sheet agrees with the assessor card and grand-list text.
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
