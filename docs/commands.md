# Commands

| Command | Purpose |
|---|---|
| `listing-intel parcel --address ADDR` | Resolve the parcel, owner, acreage, values, and transfers |
| `listing-intel ptt --span SPAN --year YYYY` | Read one year of the state Property Transfer Tax archive |
| `listing-intel comps --csv FILE --active-csv FILE` | Filter and summarize the sold and active MLS exports |
| `listing-intel rentals --csv FILE` | Summarize the rental CSV export |
| `listing-intel market --zip <zip>` | Read ZHVI, inventory, median sale, HPI, and mortgage history |
| `listing-intel build --sqft N --tier custom` | Show the cost stack and all-in planning ranges |
| `listing-intel offline --address ADDR` | List the 15 facts that are not on the net, with a route for each |
| `listing-intel town --address ADDR` | Read the town grand list assessment and current tax rates |
| `listing-intel cards --address ADDR` | Print the VGSI, WWDocs, and RECORDhub query cards |
| `listing-intel report --address ADDR --desktop` | Write the pack to `~/Desktop/listing-intel-<slug>/` |
| `listing-intel report --address ADDR --csv FILE --active-csv FILE --out DIR` | Assemble `report.md`, `report.html`, `data.json`, and `sources.csv` |
| `listing-intel report --assessor-paste FILE` | Attach a saved VGSI assessor parcel page to the pack |
| `listing-intel report --permits-paste FILE` | Attach a saved VTDEC WWDocs results or project page |
| `listing-intel report --deed-paste FILE` | Attach RECORDhub deed index rows copied into a TSV or CSV |
| `listing-intel report --records-dir DIR` | Copy saved records into the category tree |
| `listing-intel report --no-ocr` | Skip text extraction for saved PDFs and images |
| `listing-intel report --assessor-pdf FILE` | Copy a saved VGSI card to `records/assessor/assessor-card.pdf` |
| `listing-intel report --permits-pdf FILE` | Copy a saved WWDocs project page to `records/permits/wwdocs-project.pdf` |
| `listing-intel report --plans-dir DIR` | Copy every PDF in the folder to `records/permits/plans/` |
| `listing-intel report --deed-pdf FILE` | Copy a saved RECORDhub index to `records/deed/deed-index.pdf` |
| `listing-intel report --tax N --last-sale-date D --last-sale-price N` | Put town-record tax and sale facts on the deal sheet |
| `listing-intel report --town-record-url URL` | Attribute the assessed value, owner, and grand-list year to that town grand-list page |
| `listing-intel report --tax-source-label NAME --tax-source-url URL` | Name the page the annual tax came from; the grand-list page is not the tax source |
| `listing-intel report --sale-source-label NAME --sale-source-url URL` | Name the page the last sale came from; the grand-list page is not the sale source |
| `listing-intel report --deed-source-label NAME --deed-source-url URL` | Name the page the current deed came from; the grand-list page is not the deed source |
| `listing-intel report --tax-estimated` | Label the deal-sheet tax row `Estimated annual tax`, not `Annual tax` |
| `listing-intel report --listing-url URL --mls-id ID` | Attribute the listing price and building rows to that page and MLS id |
| `listing-intel report --deed-date D --deed-book B --deed-page P` | Add the current deed row |
| `listing-intel doctor` | Check the VCGI endpoints, plus all sources with `--full` |

The report also takes `--active-csv`, `--rentals-csv`, `--town`, `--zip`,
`--subject-sqft`, `--sqft`, `--tier`, and `--ptt-year`. Without `--out` or
`--desktop`, it writes to `reports/<address-slug>/`.

The PDF flags and `--records-dir` copy files a person already saved. The tool
never fetches `gis.vgsi.com`, `anrweb.vt.gov`, or `recordhub.cottsystems.com`.
Every pack writes `records/manifest.csv`; an unsupplied canonical record is a
`missing` row with a save instruction. The Markdown and HTML open with a
twelve-row deal sheet and carry a Records section with the category table, the
missing list, and the applicable parcel, permit, deed, and survey links. The
listing flags add a `Listing: MLS id, list price` row. The rental row gives the
rental count, the median rent, and the median rent per square foot from the
rental CSV. It reads `not in the pack` when no rental CSV was passed.
