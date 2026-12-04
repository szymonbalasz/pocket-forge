# MCP example inputs

One file per MCP tool (`<tool>.json`): an example `arguments` object (mcp-endpoint §13, OQ-MCP-07).
`crates/pf-mcp/tests/fixtures.rs` checks each against the tool's schema and runs it on a real core
(fake provider), so a mapping that no longer fits a core command's `Input` fails.

- `"$open_project_id"` is replaced with the id of the project the test opens.
- Slices that add tools add their files here (append-only).
- Slice 6 (library tools) also uses `"$project_dir"` (the open project's folder), `"$image"` (a
  generated fixture image outside the library) and `"$image_in_project"` (the open project's
  image). The shared round trip leaves them as they are, so those tools refuse them as relative
  paths; `crates/pf-mcp/tests/library.rs` replaces them and runs each example on a real core.
