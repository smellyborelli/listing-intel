# Agent rules

This workspace runs listing-intel as a local CLI. The CLI does all network work
itself. No search tool is part of this pack.

- Do not use Tavily, Firecrawl, web search, or a browser to look up property
  data. Start with `bin/listing-intel report --address "<address>"`.
- Never fetch `gis.vgsi.com`, `anrweb.vt.gov`, or `recordhub.cottsystems.com`.
  Their robots files disallow automated clients.
- The three town cards are for the person. Give them the links; do not crawl
  them.
- If `bin/listing-intel` is missing, follow the Setup section in
  `.agents/skills/listing-intel/SKILL.md`. Do not substitute a web search.
