# ADR 0002: Develop and evaluate vision on original synthetic scenes

**Status:** Accepted

## Context

An image-processing feature needs fixtures with known ground truth. Blog visuals illustrate the feature they announce; they are not a controlled corpus. The [Facepunch ToS §3.1(xi)](https://facepunch.com/legal/tos) also restricts how Facepunch Property and derived material may be used for AI or machine learning. See the [research notes](../RESEARCH.md).

## Decision

Use original synthetic scenes with known geometry and colors. Use deterministic methods and compare reported regions or sample colors against the generator's ground truth. Keep data local. Do not ingest Facepunch material, player game screenshots, game recordings, or derivatives into vision fixtures, demos, benchmarks, calibration, training, or evaluation. No external model or online inference service is required. Document what the generated scenes vary and label all results with the evidence they actually cover.

Prefer a reviewable suggestion over a silent guess. No automatic detection is required to use the ordinary art and body preview workflow. Reject copying official UI assets, collecting screenshots from players, or treating visual plausibility as real-game accuracy.

## Consequences

Synthetic fixes remain reproducible and shareable without collecting player material, but successful detection does not validate any PC game layout, patch, body model, or display configuration. An authorized dataset or game-specific evaluation, if ever considered, needs a separate scope and prior written permission; it is not an implied next step.
