# MLS export (PrimeMLS)

The tool never logs in to the MLS. The agent exports two CSVs from the MLS
account and gives the paths to `report`. The data is licensed; it stays on the
agent's machine.

## Sold export

1. Sign in to PrimeMLS.
2. Search **Sold/Closed** in the property's town.
3. Set the property type, and a close date range of 12–24 months.
4. Use the export or save control on the results grid; choose **CSV**.
5. Save as `solds.csv`.

## Active/pending export

1. Same search, status **Active**, **Pending**, **Coming Soon**, or **Under
   Contract**.
2. Export **CSV**; save as `actives.csv`.

The default PrimeMLS headers are fine. The tool matches names
case-insensitively and ignores spaces and underscores; `Sold Price` and
`sold_price` are the same column. `docs/csv-columns.md` lists the accepted
aliases and the required columns.

## Run

```sh
bin/listing-intel report --address "<address>" \
  --csv solds.csv --active-csv actives.csv \
  --subject-sqft <sqft> --desktop
```

`--subject-sqft` turns on the size-only adjustment and the suggested range.
`--subject-address` removes the subject's own row from the comp set.
`--months N` sets the window; the default is every sold row in the file.

To check the export before building the pack:

```sh
bin/listing-intel comps --csv solds.csv --active-csv actives.csv \
  --subject-sqft <sqft>
```

## What the tool produces

- Sold comp table: address, close date, price, list price, sold/list, $/sqft,
  beds, baths, sqft, year, lot, type, DOM.
- Sold metrics: median and mean price, $/sqft quartiles, median DOM, median
  sold/list.
- Active competition: count, median list price, $/sqft, DOM, and a table.
- A size-only suggested range. It does not adjust for condition, view, water,
  lot, or time. The agent makes those adjustments and signs the CMA.

## License

The MLS export is licensed data. Keep it inside the agent's licensed
workspace. Do not commit it, publish it, or include it in the public repo. The
pack folder is local.

## If the export will not parse

The command exits 2 and names every missing required column. Sold requires
`address`, `status`, `close_date`, `close_price`. Active requires `address`,
`status`, `list_price`. Rename the header to one of the accepted aliases in
`docs/csv-columns.md` or add the missing column to the export.
