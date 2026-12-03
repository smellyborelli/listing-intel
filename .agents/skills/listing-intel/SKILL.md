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
bin/listing-intel report --address "<address>" --town "<town>" --desktop \
  [--sqft <living area>] [--list-price <price>] [--year <year>] \
  [--beds <n>] [--baths <n>] [--acres <acres>] \
  [--listing-url <url>] [--mls-id <id>] \
  [--assessed <grand-list value>] [--owner <owner>] [--span <span>] \
  [--tax <annual tax>] [--last-sale-date <date>] [--last-sale-price <price>] \
  [--book <book>] [--page <page>] \
  [--town-record-url <url>] [--town-record-label <name>] \
  [--tax-source-label <name>] [--tax-source-url <url>] \
  [--sale-source-label <name>] [--sale-source-url <url>] \
  [--deed-source-label <name>] [--deed-source-url <url>] \
  [--tax-estimated] [--tax-basis <text>] \
  [--cama-note <text>] [--cama-source-url <url>] \
  [--deed-date <date>] [--deed-book <book>] [--deed-page <page>]
bin/listing-intel cards --address "<address>" --town "<town>"
```

Always pass `--town <town>`, the town segment before the state and ZIP
(`Montpelier` in `248 Test Lane, Montpelier, VT 05602`). The CLI reads that
segment itself; `--town` overrides it. Passing both is the safe habit.

When you read the listing page, record the page URL and the MLS id, then pass
both flags: `--listing-url <url> --mls-id <id>`. Pass the listing values the
page gives (`--sqft`, `--list-price`, `--year`, `--beds`, `--baths`,
`--acres`). The Build table uses them and prints only the known rows. The deal
sheet adds a `Listing: MLS id, list price` row with source `listing` when
either is present, and `sources.csv` gains one `listing` row with the page URL
and the same figures, so the row traces inside the pack. Do not pass an empty
flag.

When the report names a public town record, read it. A town record is usually
several documents, not one page. Copy each fact from the document that actually
contains it and rerun with `--assessed`, `--owner`, `--tax`, `--last-sale-date`,
`--last-sale-price`, `--book`, `--page`, `--deed-date`, `--deed-book`, and
`--deed-page`.

Cite the document that carries the fact. Never cite a document as the source of
a fact it does not contain — including a deed reference in a sales report:

- Last sale: the latest transfer with consideration (a positive price and no
  exemption), cited to the city or town sales report, not the grand list and
  not a listing page. A manual sale read from the PTT archive or a sales
  report is a row in the Sale history table, beside the transfer rows, with
  its own source and retrieved date.
- Current deed: the VCGI transfer layer or the land-records index, not the
  sales report. A $0 or exempt transfer is a deed, not a sale: keep it in the
  Sale history table and name its exemption on the `Current deed` row. Never
  label a $0 or exempt row last sale.
- Annual tax and its rate: the tax rate card. Pass that page with
  `--tax-source-label` and `--tax-source-url`; it is the tax source, distinct
  from the grand-list page (`--town-record-url` and `--town-record-label`)
  that carries the assessed value and owner. Name its water/sewer/CSO
  composition when the card shows one.
- Assessed value and owner: the grand list. Pass that page with
  `--town-record-url` and `--town-record-label`; `sources.csv` gains one
  grand-list row carrying the assessed value, owner, and year, and the deal
  sheet's `Assessed value` row cites it. Never label a sale, deed, or tax
  figure with the grand-list page: those keep their own labels.
- CAMA or property-card values: the `## Assessor card (CAMA)` section in the
  report and the `Property record card (CAMA)` row in `sources.csv`. Link it
  when the chat cites those values, and name a stale CAMA value as stale.

Pass the page with each fact: `--tax-source-label` and `--tax-source-url`
(the rate page), `--sale-source-label` and `--sale-source-url` (the manual
sale's page), `--deed-source-label` and `--deed-source-url`. The grand-list
page (`--town-record-url` and `--town-record-label`) covers the assessed value,
owner, and year only; it does not stand in for the tax, sale, or deed. When one
page carries the tax, sale, and current deed, pass that page with the per-fact
flags. The deal sheet and `sources.csv` then name each fact's own page, one row
per distinct URL; do not leave the facts only in the chat. The Sale history
table lists the manual sale as a row beside the transfer rows, each with its
own source and retrieved date.

When the tax is grand list value times rate, pass `--tax-estimated`. Split
homestead and nonhomestead when the record gives both. The deal sheet row then
reads `Estimated annual tax`, and the chat says "estimated annual tax", never
"tax bill". Name the rate composition (water, sewer, CSO) when the rate card
states it.

Read the parcel's tax class before quoting a rate. VCGI `HSDECL=Y` marks a
homestead-declared parcel: use the homestead (resident) rate. When `HSDECL` is
absent, the prior grand-list CAT decides (CAT 1 nonresident, CAT 2 resident).
Show both estimates only when neither source names the class. The deal sheet
tax row, the `Tax basis:` line, and the chat must quote the same class and
rate; never put the nonresident estimate beside a homestead basis.

Pass the estimate's basis with `--tax-basis "<split, rates, benefit charges>"`:
the homestead/nonhomestead split, each rate, and any water, sewer, CSO, or
other benefit charge the rate card states. The report prints it on the
`Tax basis:` line under the Deal sheet tax row.

Say whether the *rate* carries a water/sewer/CSO component; never write that
the parcel has no sewer or no water. A separate district assessment can exist
outside the rate. Check the town's utility pages and warrants; when one bills
the parcel, name it in the tax basis. "The rate has no sewer component" is
true; "no sewer" is not.

Pass the property-card note on every run, whether or not you could read the
card: `--cama-note "<the portal, and what the card shows or why it was not
read>"`. When the card is unread, the note names the portal and the exact failing
request you saw (Brattleboro: `AxisGIS property card: the card search API
returned 403 for this parcel; the card was not read.`), not a visible symptom
you did not confirm. So `## Assessor card (CAMA)` carries the attempt instead
of silence.
Add `--cama-source-url "<the exact card URL>"` when you have it; otherwise the
registry's card page stands in, and `sources.csv` cites that URL on the
`Property record card (CAMA)` row. Both facts live in the report; the chat
points at the section, never at a chat-only note.

When the CAMA or assessor card and the listing disagree on owner, last sale,
beds, or baths, use the newer source (usually the listing for beds and baths,
the town record for owner and sale) and name the CAMA values as stale. Never
silently overwrite one with the other.

## Address resolution

The town in the address is a hard filter, not a preference. `248 Test Lane,
Montpelier, VT 05602` resolves to the Montpelier parcel even when another town
stores the same street. The CLI reads the segment before the state and ZIP as
the town, passes it into the VCGI parcel and E911 queries, and refuses a parcel
in another town. With a town and no matching parcel the resolver returns a
named error; the pack records it as a Subject gap and never carries a parcel
from another town. A bare `248 Test Lane` with no town is ambiguous when two
towns carry it.

Pass `--town <town>` on every run; it overrides the parsed town. After a run,
check the Subject SPAN and town before trusting the pack.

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

Name every missing record in the chat, not a subset. `records/manifest.csv`
lists each present and missing slot; read it before the answer. A missing
category the pack never checked is a gap, not a negative.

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
bin/listing-intel report --address "<address>" --town "<town>" --records-dir records/ --desktop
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
bin/listing-intel report --address "<address>" --town "<town>" \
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
**Sale & deed:** last sale <date> <price> [sale record]; deed <book>/<page> [deed record]; current deed <date> <book>/<page> [deed record]
**Assessment & tax:** <assessed> · <annual tax or estimated annual tax> [town]
**Flood:** <zone> · SFHA <yes/no> [FEMA]
**Comps:** <N> sold · median <$> · <$/sqft> · range <$low>–<$high>; <N> active · median list <$> [MLS]
**Market:** <county> HPI <index> (<yoy>) · 30-yr <rate>% · ZIP home value <$> (<yoy>) · for-sale <N> (<yoy>) [FRED/Zillow]
**Public records:** <N> saved — <permits, plans, deed, town files>; missing rows and the pack's links
**Gaps:** <the three facts that would most improve the pack>
```

The `Sale & deed` line tags each fact with the document that carries it. When
one record holds the sale, the deed, and the current deed, one tag covers all
three.

The CAMA note and the tax estimate basis are printed in the report: the
`## Assessor card (CAMA)` section and the `Tax basis:` line under the Deal
sheet tax row. The CAMA note is there even when the card was unread. The chat
points at those report lines; it does not restate them as a chat-only fact.

Quote the record file when a town value comes from a saved document. Quote the
listing when a spec comes from the listing page. The MLS id in that first line
is the id passed with `--mls-id`; `sources.csv` carries it with the listing
URL, so the id traces to the pack. If the listing page is not available, say
so; do not invent price, beds, baths, or square footage.

## Fact check

Before the chat answer, check the pack:

- Every figure in the chat traces to the pack or the listing page.
- Every fact is cited to the document that contains it: sale to the sales
  report, deed to the transfer layer or index, rate to the rate card, value to
  the grand list, CAMA values to the property-card page. The deal sheet agrees
  with the assessor card and grand-list text, and every town-record fact it
  carries has its own `sources.csv` row.
- The `## Assessor card (CAMA)` section carries the property-card note even
  when the card was unread; the note names the portal and the reason. An
  unread card with no note is a gap, not silence.
- The deal sheet last sale is a transfer with consideration and no exemption.
  A $0 or exempt row is the current deed, named with its exemption; it is
  never the last sale. The Build `Last sale $/sqft` divides that deal-sheet
  sale, so a $0 transfer never supplies a build $/sqft.
- The Sale history table lists the manual sale as a row beside the transfer
  rows, each with its own source and retrieved date.
- The deal sheet tax row, the `Tax basis:` line, and the chat name the same
  class and rate. `HSDECL=Y` means homestead (resident); the prior CAT is only
  the fallback when `HSDECL` is absent. The tax row cites the rate page
  (`--tax-source-label`/`--tax-source-url`), not the grand-list page that
  carries the assessed value and owner.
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

bin/listing-intel report --address "<address>" --town "<town>" --csv solds.csv \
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
