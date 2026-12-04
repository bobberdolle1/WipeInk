# ADR 0003: Start with a portable Windows x64 ZIP

**Status:** Accepted

## Context

A native desktop release needs a checkable package, not just a successful compile. Installing services, requesting elevation, or provisioning a runtime adds failure modes without helping the basic local studio workflow.

## Decision

Distribute the initial Windows x64 build as a ZIP with third-party notices, an SPDX SBOM, build metadata, and the approved license. Use the x64 MSVC target with a static C runtime and verify the checksum and launch of the extracted package before publishing a release. The initial package is unsigned; a checksum can detect a mismatch against a trusted digest but does not establish publisher identity. Do not advertise a binary before the checks run for that artifact. See [compatibility](../COMPATIBILITY.md) for user-facing instructions.

Defer an installer. A possible future per-user installer could use Inno Setup at `%LOCALAPPDATA%\Programs\WipeInk`, request no elevation, and make shortcuts opt-in. If pursued, test installing, upgrading, and uninstalling without deleting user art or projects. This proposal is not an installer shipped by the project.

## Consequences

Users extract and start the application themselves; they manage shortcuts and removal. ZIP packaging has fewer machine-wide effects and can be verified without installing another tool. No Windows version, architecture, or clean-machine test is considered verified just because the package builds.
