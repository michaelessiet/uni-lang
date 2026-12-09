# 0023: Uni builds for Windows, Linux, macOS, iOS and Android from one source

- Status: accepted
- Date: 2026-12-09
- Changes: [docs/proposals/platforms.md](../proposals/platforms.md) (new); the non-goals of
  [docs/proposals/ui.md](../proposals/ui.md); replaces the platform scope of
  [0013](0013-ui-framework-now.md); the pull request that adds this record

## Context

Decision 0013 named macOS, iOS and Android as the targets of the `ui` framework, and the ui
proposal listed Windows and desktop Linux as non-goals ("the platform interface allows them
later; headless Linux exists for tests"). The runtime refuses Windows outright: it is written
for POSIX systems.

A language that is to be used for applications has to reach the machines its users have. A
program written for macOS and Android that cannot be shipped to Windows or a Linux desktop
pushes its authors back to a second toolkit, which is what Uni is meant to spare them. And the
work for two of the three missing platforms is shared: Android, Linux and Windows can all draw
with Vulkan, the API the headless test renderer already uses.

## Decision

Uni supports five platforms, Windows, Linux, macOS, iOS and Android, for command-line programs
and for programs with a `ui` interface. A program builds for any of them from the same source,
with `uni build --app --target ...`, and says what differs between them in `uni.toml`. Where a
platform's own libraries are wanted, a program reaches them through modules for that platform,
chosen when compiling, with a portable fallback for the platforms that do not have them.

How this is done is a proposal, [docs/proposals/platforms.md](../proposals/platforms.md):
choosing code per target (`@target`, `os.TARGET`), the packaging and icons for each platform,
assets read the same way on all of them, the runtime and `ui` work per platform, and the order.
Each part that changes SPEC.md gets its own record.

macOS stays the first platform, for Vitre. The order of the others is in the proposal.

## Alternatives

- **Keep three platforms** (0013's scope). Less work, but Uni would not be a choice for any
  application that must run on Windows, which is most desktop applications.
- **Windows through WSL only**, as `docs/guide/building.md` says today. Fine for servers and
  tools, not for applications people open from the Start menu.
- **Native widgets on each platform** instead of drawing everything. Rejected in 0013 for one
  look and one behaviour everywhere; adding platforms makes that more true, not less.

## Consequences

- The Windows runtime port is the largest single piece of work: threads, an IOCP event loop,
  processes, UTF-16 paths. Command-line programs gain from it before the `ui` layer is written.
- The language gains per-target code (`@target`), and the standard library uses it to hide
  platform differences or to refuse, when compiling, what a platform cannot do.
- Windows needs COM from Uni for DirectWrite, input methods and UI Automation, as macOS needed
  Objective-C.
- macOS and iOS packages still need a Mac: Apple's SDKs and signing tools run only there.
- CI grows a Windows runner and an Android emulator; the scarce macOS runners do only what
  needs a Mac.
