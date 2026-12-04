# Roadmap

WipeInk's priority is a reliable standalone tattoo studio. This document describes intended outcomes and release gates, not shipped status or dates.

## Private review

- Confirm the local workflow from original art import through processing, body placement, manual guidance, simulation, save/reopen, PNG export, and Tattoo Pack sharing. Review visible clipping and whether difficulty and progress labels make sense to a user.
- Review synthetic vision against fixtures with known geometry and colors. Include difficult but supported layouts and verify the ambiguity or manual-correction path. Report the fixture family, platform, and actual measurements; do not infer game accuracy or add game screenshots.
- Test local persistence boundaries: recovery and overwrites, reopening without the original source files, unsupported versions, large or damaged inputs, and sharing a pack that contains only the intended design.
- Check the Windows x64 build and native launch, then verify the exact ZIP and its checksum, notices, SBOM, build metadata, and launch after extraction once license terms are approved. Document confirmed OS, architecture, scaling, and graphics caveats; do not extend results to untested environments.

## Before public distribution

- Owners approve license terms for WipeInk code and original assets, confirm contributor and dependency provenance, and approve notices. For a simple permissive code release, **MIT is a recommendation**, not a license grant or permission to redistribute any third-party material.
- Complete a more thorough review of the WipeInk name; the [initial query](RESEARCH.md#name-review) is not clearance. Use only original branding and reviewed examples. Set up a private reporting channel and verify it is reachable before directing users to it.
- Review the [draft notices](release/ANNOUNCEMENTS.md) against the actual artifact and the [draft permission request](release/FACEPUNCH-PERMISSION-REQUEST.md) as a separate outreach decision. Never imply that a draft was sent or a response granted approval.

## After feedback

Prioritize shortcuts and accessibility, clearer clipping and palette feedback, confidence and manual correction in synthetic vision, project portability, and stability across desktop and monitor layouts. Consider an installer or more supported platforms only when there is a concrete benefit and a way to test each one.

## Possible future creative studios

- **Canvas Studio:** review sign, painting, and frame workflows; reuse artwork, palette, and surface-planning components where they fit.
- **Music Studio:** consider local MIDI management and arranging after evaluating supported game interfaces and permissions.
- **Community Hub:** consider opt-in sharing once there is a clear moderation, licensing, and privacy model.

None of these is part of the Tattoo Studio release. Do not add a plugin system or empty UI for them.

## Out of scope

No game-input dispatch, automation script export, game hooks, anti-cheat interaction, or game screenshot dataset, training, or evaluation. No automatic artwork transfer, exact body mesh or palette claims, or game compatibility promises. Any future discussion of a Facepunch-supported integration or game-derived material would need a new review, the appropriate written authorization, and independently documented evidence. It is not on the standalone release path.
