# Records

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
The tool does not parse the town from the text. The text is the record. The
report shows the lines that match the owner or address, and the full text stays
in `records/town/text/`.

Use `--records-dir DIR` to copy one folder of saved files. The walk is
recursive. The organizer reads each filename; case, spaces, and underscores do
not matter. A top-level subfolder named for a category wins the category. A
recognized filename sets the canonical record. One file becomes
`records/<category>/<record>.<ext>`. Several files for one record keep their
original names in `records/<category>/<record>/`. A file at the top level goes
to `other/`. An unknown top-level subfolder goes to `other/<folder>/`. The tool
copies only regular files, skips symlinks, and names an unreadable entry as a
gap.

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
| exact stem `wwdocs-project` (case, spaces, underscores ignored) | Permits | `wwdocs-project` |
| `ww-`, `permit`, `plan` | Permits | `plans` |
| `assessor`, `propertycard`, `property-card`, `vgsi`, `card` | Assessor | `assessor-card` |
| `bid`, `quote`, `contractor`, `buildcost`, `build-cost`, `builder` | Construction | `bids` |
| `rent` | Market | `rentals` |
| `comp`, `mls` | Market | `comps` |

A recognized record fills its slot, so the missing row goes away. A tax warrant
counts as present when its folder holds at least one file. Grand-list and
tax-rate files add present rows, but they are never required.

The manifest has the columns
`category,record,file,source,url,retrieved_at,status`. `record` is the canonical
record when the organizer renamed the file, or the original stem when it kept
the name. `url` is the known source URL or blank. `retrieved_at` is the pack
date. Each required record has a `missing` row when absent: the assessor card,
the WWDocs project, the plans, the deed index, the town tax bill, warrant,
zoning, certificate of occupancy, road class, and utilities, the site survey
and site plan, and the construction bids.
