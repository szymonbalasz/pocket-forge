# MCP example inputs

One file per MCP tool (`<tool>.json`): an example `arguments` object (mcp-endpoint §13, OQ-MCP-07).
`crates/pf-mcp/tests/fixtures.rs` checks each against the tool's schema and runs it on a real core
(fake provider), so a mapping that no longer fits a core command's `Input` fails.

- `"$open_project_id"` is replaced with the id of the project the test opens.
- Slices that add tools add their files here (append-only).
