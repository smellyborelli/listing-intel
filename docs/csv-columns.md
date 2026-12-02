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
| `list_price` | `asking_price`, `list price` | median list-to-sale ratio |
| `dom` | `days_on_market`, `days on market` | median days on market |
| `beds` | `bedrooms`, `bd`, `bdrms`, `br` | comp table only |
| `baths` | `bathrooms`, `ba`, `bath`, `baths` | comp table only |
| `sqft` | `living_area`, `living area`, `square_feet`, `sq ft`, `sq. ft.`, `living sq ft` | median $/sqft, quartiles, size adjustment |
| `year_built` | `year built`, `yr_built` | comp table only |
| `lot_acres` | `acres`, `lot_size`, `lot size`, `lot acres`, `lot size acres` | comp table only |
| `property_type` | `type`, `prop_type`, `prop type`, `property class` | comp table |
| `mls_id` | `listing_id`, `mls_number`, `mls #`, `mls#` | carried in the comp JSON |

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

The report also shows the lower and upper quartile of the size-adjusted prices
as a `Suggested range (size-only)`. It is a starting point for the agent's
review, not a valuation.

## Full CMA

The sold export is one half. A full CMA also needs the active/pending export,
the subject's beds, baths, sqft, year, lot, condition, updates, view, water, and
the comps to exclude. `docs/mls-export.md` has the PrimeMLS steps and the
`--active-csv` command.

# Active comps CSV columns

`listing-intel comps --active-csv FILE` and
`listing-intel report --active-csv FILE` read the active/pending export the
agent creates from PrimeMLS. The tool never logs in. Names are matched
case-insensitively; spaces and underscores are ignored.

## Required

| Canonical | Accepted aliases |
|---|---|
| `address` | `property_address`, `street_address` |
| `status` | `listing_status`, `sale_status` |
| `list_price` | `asking_price`, `price` |

A missing required column exits 2 and names every missing column.

## Optional

| Canonical | Accepted aliases | Stat it feeds |
|---|---|---|
| `listing_date` | `list_date`, `listed_date` | table only |
| `dom` | `days_on_market`, `days on market` | median days on market |
| `beds` | `bedrooms`, `bd`, `bdrms`, `br` | table only |
| `baths` | `bathrooms`, `ba`, `bath`, `baths` | table only |
| `sqft` | `living_area`, `square_feet`, `sq ft`, `sq. ft.`, `living sq ft` | median $/sqft |
| `year_built` | `year built`, `yr_built` | table only |
| `lot_acres` | `acres`, `lot_size`, `lot acres` | table only |
| `property_type` | `type`, `prop_type`, `prop type`, `property class` | table only |
| `mls_id` | `listing_id`, `mls_number`, `mls #`, `mls#` | table only |

## Values

- Prices: `$`, commas, and whitespace are stripped before parsing.
- Dates: `YYYY-MM-DD`, `MM/DD/YYYY`, and `MM/DD/YY` normalize to `YYYY-MM-DD`.
- Status: trimmed and lowercased. A row is kept when it contains `active`,
  `pending`, `coming soon`, `backup`, or `under contract`. Sold, closed,
  expired, and withdrawn are excluded.

## Filters

1. Keep active/pending rows.
2. Drop list price at or below 0.
3. Deduplicate on normalized address, list price, and listing date.

## Stats

The active report carries the count, median list price, min/max list price,
median $/sqft, median DOM, and gaps for every missing optional column. It is
rendered as `## Active competition` after the sold comps.

# Rental comps CSV columns

`listing-intel rentals --csv FILE` and `listing-intel report --rentals-csv FILE`
read the rental export the agent creates from its own records. No scrape runs.
Names are matched case-insensitively; spaces and underscores are ignored.

## Required

| Canonical | Accepted aliases |
|---|---|
| `address` | none |
| `rent` | `monthly_rent`, `rent_amount` |

A missing required column exits 2 and names every missing column.

## Optional

| Canonical | Accepted aliases |
|---|---|
| `beds` | `bedrooms` |
| `baths` | `bathrooms` |
| `sqft` | `living_area` |
| `date` | `lease_date`, `listed_date` |

A missing optional column is reported once as a gap. A stat that depends on it
is omitted, never filled with a zero.

## Values

- Rent: `$`, commas, and whitespace are stripped before parsing. A value of
  `2500`, `$2,500`, or `2,500.00` reads as 2500.
- Sqft: commas and whitespace are stripped before parsing. A value of `1200`
  or `1,200` reads as 1200.
- Date: `YYYY-MM-DD` and `MM/DD/YYYY` are normalized to `YYYY-MM-DD`.
- A row without a positive rent is skipped and named as a gap. It is not
  counted as a zero.

## Subject

The row that matches `--subject-address` is removed from the rental set before
the figures are computed, the same way the comps set removes the subject.
