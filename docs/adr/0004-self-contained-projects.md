# ADR 0004: Keep editable projects and Tattoo Packs self-contained

**Status:** Accepted

## Context

A saved composition should survive moving it to another folder or machine. Linking to source files would break when an original is moved, and sharing an editable file that depends on local paths could disclose those paths without including the art. Repeating UI session history, caches, or build-specific previews in a pack would make it harder to know what is shared.

## Decision

A versioned studio document carries the artwork pixels and the settings needed to reconstruct the composition: color processing, layers and placements, masks, and planner preferences. Save source pixels losslessly and derive previews and plans on load. A Tattoo Pack shares one composition, not preferences, recent paths, history, or recovery data. Read formats directly, without unpacking arbitrary filesystem paths. Enforce size limits and reject unsupported versions rather than partially restoring a different design. Write saved documents by replacing the destination after the replacement is ready; never overwrite a failed load in an attempt to convert it.

A flat PNG is separate from the editable document. Keep application preferences, recent projects, session history, and recovery local to the app rather than embedding them in shares.

## Consequences

Projects and packs can be copied without the original artwork files, but may be larger than path-linked documents and include artwork the recipient can extract or reuse. A sharer must have the rights to redistribute the embedded artwork. Treat the format version and reconstruction behavior as user-visible compatibility, and verify that representative compositions reopen as intended.
