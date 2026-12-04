# ADR 0001: Keep WipeInk a standalone tattoo studio

**Status:** Accepted

## Context

Tattoo art can be prepared, previewed, and shared without a game connection. The reference prototype sent global pointer input and had no verified compatibility or permission. Software that interacts with or affects Facepunch Services raises a separate policy question under [Facepunch ToS §3.1(v)](https://facepunch.com/legal/tos), even when it uses ordinary input rather than process hooks. See the [research notes](../RESEARCH.md).

## Decision

WipeInk works on local art and its own canvases. It does not discover or control game windows, send pointer or keyboard events to other applications, read or modify game memory or files, automate a game client, or interact with anti-cheat. It does not export a script, macro, or desktop-input sequence. Studio interactions are confined to its own UI, and outputs are for people to inspect or reuse as ordinary local documents and images.

Reject a global-input backend, even behind an experimental toggle: it would make the studio an integration tool, with a different authorization and validation burden. If Facepunch publishes a supported import mechanism or offers written authorization for a specific future integration, evaluate that separately. Permission is a prerequisite to review, not a commitment to implement it.

## Consequences

Users can design without launching a game and can recreate artwork by hand elsewhere where rules permit. The body preview is not an in-game result, and a stroke plan is not a set of game coordinates. We do not make game compatibility, anti-cheat, or endorsement claims.
