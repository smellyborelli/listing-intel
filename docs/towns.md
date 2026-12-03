# Adding a town

A town is a `[[towns]]` block in
`crates/listing-intel-core/data/towns.toml`. An online permit portal is one
optional line:

```toml
permit_portal_url = "<portal URL>"
```

`cards` prints it and the report links it under Records. Omit the line when the
town has no portal.

A town whose records live outside a VGSI/RECORDhub tenant also gets a
`[[towns]]` block in `crates/listing-intel-core/data/town_sources.toml`. Every
field is optional; an empty URL prints a plain label with no link.

```toml
[[towns]]
name = "MONTPELIER"
assessor_url = "https://www.montpelier-vt.org/149/Assessor"
assessor_label = "City assessor"
property_cards_url = "http://montpeliervt.patriotproperties.com/default.asp"
grand_list_url = "https://www.montpelier-vt.org/DocumentCenter/View/12867"
grand_list_year = 2026
rate_card_url = "https://www.montpelier-vt.org/DocumentCenter/View/12904"
land_records_url = "https://www.montpelier-vt.org/162/City-Clerk"
tax_url = "https://www.montpelier-vt.org/303/Property-Tax-Information"
permit_portal_url = "https://www.montpelier-vt.org/228/Planning-Community-Development"
```

`grand_list_year` overrides the VCGI `GLYEAR` the parcel layer carries, which
lags a town's reappraisal. The report's `Grand list year` row uses it when
present. The VCGI source row keeps the parcel layer's own `GLYEAR`, so the
registry's year never appears on the VCGI row in `sources.csv`.
