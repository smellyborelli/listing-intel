# Comps CSV columns

`listing-intel comps --csv FILE` reads the sold-listing export the agent
creates from PrimeMLS. Names are matched case-insensitively; spaces and
underscores are ignored, so `Close Price`, `close_price`, and `CLOSEPRICE` are
the same column.

## Required

| Canonical | Accepted aliases |
|---|---|
| `address` | `property_address`, `street_address` |
| `status` | `listing_status`, `sale_status` |
| `close_date` | `sold_date`, `sale_date`, `close date` |
| `close_price` | `sold_price`, `sale_price`, `close price` |

A missing required column exits 2 and names every missing column.

## Optional

| Canonical | Accepted aliases | Stat it feeds |
|---|---|---|
| `list_price` | `asking_price` | median list-to-sale ratio |
| `dom` | `days_on_market`, `days on market` | median days on market |
| `beds` | `bedrooms`, `bd` | comp table only |
| `baths` | `bathrooms`, `ba` | comp table only |
| `sqft` | `living_area`, `living area`, `square_feet` | median $/sqft, quartiles, size adjustment |
| `year_built` | `year built`, `yr_built` | comp table only |
| `lot_acres` | `acres`, `lot_size`, `lot size` | comp table only |
| `property_type` | `type`, `prop_type` | recognized, not surfaced in v0.1 |
| `mls_id` | `listing_id`, `mls_number` | recognized, not surfaced in v0.1 |

A missing optional column is reported once as a gap. A stat that depends on it
is omitted, never filled with a zero.

## Values

- Prices: `$`, commas, and whitespace are stripped before parsing.
- Dates: `YYYY-MM-DD`, `MM/DD/YYYY`, and `MM/DD/YY` are normalized to
  `YYYY-MM-DD`.
- Status: trimmed and lowercased. A sold row contains `sold`, contains
  `closed`, or equals `sld` or `c`.
- Blank optional cells stay missing. A blank `sqft` cell leaves that row out of
  the $/sqft stats and leaves it unadjusted.

## Filters

1. Keep sold rows.
2. Drop close price at or below 0.
3. Deduplicate on normalized address, close date, and price.
4. Apply the months window to the remaining rows.

Every row lands in one count: `kept`, `excluded_status`,
`excluded_zero_price`, `dropped_duplicate`, or `excluded_out_of_window`.
`read` is the total data rows in the file. A row matched by
`--subject-address` is removed before these counters and reported as the
subject.

## Size adjustment

When `--subject-sqft N` is given:

```
size_adjusted_price = close_price * N / comp_sqft
```

This is a `size-only naive adjustment`. It does not adjust for condition,
garage, view, lot, or time. A comp without living area is reported unadjusted.
