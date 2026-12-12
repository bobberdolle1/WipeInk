# ADR 0002: Develop and evaluate vision on original synthetic scenes

**Status:** Accepted

## Context

An image-processing feature needs fixtures with known ground truth. Blog visuals illustrate the feature they announce; they are not a controlled corpus. The [Facepunch ToS §3.1(xi)](https://facepunch.com/legal/tos) also restricts how Facepunch Property and derived material may be used for AI or machine learning. See the [research notes](../RESEARCH.md).

## Decision

For development and evaluation, use original synthetic scenes with known geometry and colors. Compare detected regions or sample colors against the generator's ground truth. Do not submit Facepunch material, player game screenshots, recordings or derivatives as fixtures, demos, benchmarks, calibration data or training material. Document what generated scenes vary and what results actually cover. This evidence policy is distinct from [live window capture](../VISION.md) in the Windows app.

Prefer a reviewable suggestion over a silent guess. No automatic detection is required to use the ordinary art and body preview workflow. Reject copying official UI assets, collecting screenshots from players, or treating visual plausibility as real-game accuracy.

## Consequences

Synthetic fixes remain reproducible and shareable without collecting player material, but successful detection does not validate any PC game layout, patch, body model, or display configuration. An authorized dataset or game-specific evaluation, if ever considered, needs a separate scope and prior written permission; it is not an implied next step.
