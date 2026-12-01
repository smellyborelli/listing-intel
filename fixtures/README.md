# Fixtures

Synthetic service responses, shaped like the live JSON, HTML, XLSX, and CSV the
CLI parses. Every owner, address, SPAN, value, and date is invented for tests.
No real parcel data is stored here.

- `vcgi/` — ArcGIS JSON envelopes for parcels, E911 points, and transfers.
- `town/` — grand-list workbooks, a tax-rate page, a VGSI parcel card, two WWDocs
  pages, and a deed index TSV.
- `market/` — Zillow ZHVI and FRED mortgage samples.
- `comps/sample.csv` — an MLS export with mixed column names and formats.
- `rentals/sample.csv` — a rental export with mixed formats and one skipped row.
- `ptt/sample.xml` — one Property Transfer Tax return.

The parsers do not care about the values. Reproduce a parsing question by
editing a fixture, then run `cargo test`.
