# Adding a town

A town is a `[[towns]]` block in
`crates/listing-intel-core/data/towns.toml`. An online permit portal is one
optional line:

```toml
permit_portal_url = "<portal URL>"
```

`cards` prints it and the report links it under Records. Omit the line when the
town has no portal.
