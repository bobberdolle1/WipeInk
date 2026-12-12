# Roadmap

See the [download table](../README.md#downloads) for published builds and the [changelog](../CHANGELOG.md) for changes by version. This is a review plan, not a release announcement.

## 0.4.1 — regression checklist

- Check single-view recovery with a matching plan and progress file, a changed target, damaged data and a legacy checkpoint. Compare the restored preview with the original planned strokes. Older checkpoints cannot resume.
- Check that the selected sketch, flat composition and clipped mannequin view produce the intended painting source and PNG. Reopen a Tattoo Pack without the source files and review exactly what is shared.
- Check timelapse memory use and frame selection with wide and tall inputs. Review the current-view ETA label, error messages and local diagnostic information.
- Use [automated and manual checks](VERIFICATION.md) to distinguish verified behavior from assumptions. Record Windows version, scaling, monitor layout and any limitations.

## Before distributing another build

WipeInk includes Windows capture and external mouse input. [Facepunch ToS §3.1(v)](RESEARCH.md#policy-boundary) restricts creating, using and distributing automation. Resolve authorization questions with Facepunch before distributing or promoting Rust automation. The [MIT license](../LICENSE) is not authorization from Facepunch.

Check artifact provenance, license notices, the SPDX inventory, checksums and startup from a fresh ZIP extraction. Keep the stable and pre-release channels distinct and document upgrade limits. Do not infer platform support, game compatibility or anti-cheat safety from a build or launch.

## After feedback

Prioritize reproducible issues with editing, recovery, file portability, accessibility and display scaling. Use original artwork and synthetic fixtures. Do not collect game screenshots or add hooks, anti-cheat bypasses or input-script export.
