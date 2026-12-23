# ADR 0008: Exports keep transparency

> Status: **accepted** 2026-12-23 (#79). Changes one line of [ADR 0004](0004-large-image-strategy.md): the pixel format of exports. Everything else there stays.

## Context

- ADR 0004 says "RGB8 for originals and exports (battlemaps are opaque)". Since #60 a project's base image can be a transparent token.
- So a token exported from its project gets a mid-grey background. Only Export as on a single file keeps its transparency (FR-EXP-32), and that leaves out accepted edits and the target size.
- The provider only ever sees the token over mid grey, so a patch carries grey where the token was transparent. A patch can't say what should be transparent.

## Options

| Option | Tradeoff |
|---|---|
| **A. RGBA8 exports when the base image has transparency, alpha from the base alone (pick)** | Tokens work in a VTT. An edit can't change the outline. More memory, for those exports only. |
| B. Keep RGB8 | Nothing to build. A finished token needs its background removed in another tool. |
| C. As A, but patches can add to the outline | An edit could grow a token, but the grey around it would become visible too. It needs a background-removal step first. |

## Decision

- **Exports are RGB8, or RGBA8 straight alpha** when the base image has at least one pixel that isn't fully opaque, the format is PNG or WebP, and the user hasn't turned **Keep transparency** off.
- **Alpha comes from the base image alone.** Patches change colour inside the outline only.
- **Rescaling uses premultiplied colour.**
- Unchanged: opaque projects and JPEG, the RGB8 decoded original, and mid grey on the canvas, in thumbnails, region crops and the chat overview.

## Consequences

- An open project needs no more memory. The export reads the base file again: a PNG in strips, a WebP or interlaced PNG whole.
- Full-buffer exports (WebP, or any rescale) use 4 bytes per px instead of 3. A WebP or interlaced base needs one more RGBA copy while it is flattened. The export plan counts both.
- `COMPOSE_VERSION` stays: the RGB8 flatten doesn't change.
- An edit that draws outside the outline is cut off there. The plan warns about it before the export. For that it reads the patches, and a WebP or interlaced base, once each time the layers change.
