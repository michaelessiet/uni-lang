# 0007: User interfaces move out of the 1.0 specification into a proposal

- Status: accepted; its timing is replaced by [0013](0013-ui-framework-now.md), which starts the
  work now as an experimental module
- Date: 2026-11-30
- Changes: SPEC.md sections 22 and 24; [docs/proposals/ui.md](../proposals/ui.md)

## Context

Section 22 of SPEC.md described a `ui` module and was marked draft, with its open questions
(module functions or a context value, the layout model, theming, animation) listed under it;
section 24 listed "everything marked draft" as the open questions. Nothing of it was built.
A specification that promises stability (decision [0006](0006-stability-and-editions.md))
cannot contain a section that may still change in any way.

## Decision

The section moved, whole, to docs/proposals/ui.md, marked as a future direction, with the two
example programs that used it (from `examples/draft/`). Section 22 says user interfaces are
not part of the specification and points there. Section 24 says there are no open questions
in the specification: questions are raised as issues or proposals, and decisions recorded
here.

## Alternatives

- **Settle the open questions now.** Each changes the API every interface program is written
  in, and none can be judged without the platform layer built and programs written on it.
- **Keep the section, marked experimental.** The guarantee would then have an exception in the
  middle of the specification, and readers, people and models, would take the draft for the
  language.
- **Delete it.** The direction (immediate mode, one state value, no stored callbacks,
  accessibility required) is agreed and worth keeping.

## Consequences

No program changes: nothing used `ui`. When the questions are settled, the section returns in
a minor release as an addition. Error code range E07xx is now described as the async rules;
the user interface rules would join it.
