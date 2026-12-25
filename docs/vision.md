# Vision

**Make CSS predictable.**

Ubis is an engine that analyzes, explains, corrects and verifies CSS. It helps developers and AI coding agents find,
understand, correct and prevent problems, without changing the framework or the styling technology they prefer.

Any CSS. Any framework. Any project.

## The problem

CSS does not fail. A misspelled property is skipped, a class that loses is silent, and a changed rule shows its effect on a
page that nobody opened. So people override instead of correcting, and do not dare to delete.

The information is there: which rule wins, what depends on a class, whether two stylesheets are the same. It is only
hard to see from the source. Ubis answers from the source.

## Principles

1. **Useful in the first minute.** In a project as it is, without configuration or migration.
2. **Right before complete.** A wrong finding costs more than a missing one, because people switch off what they cannot
   trust.
3. **Unknown is an answer.** What cannot be decided is said to be so.
4. **Nothing changes by surprise.** Only what is proven to change nothing is corrected without being asked for.
5. **Evidence, not claims.** Browsers decide what is right. Tests and measurements can be run by anyone, and limits are
   written down.
6. **One engine.** Terminal, editor, CI and agents get the same answer.

## What Ubis is not

It is no CSS framework, no component library, no set of utility classes, no replacement for Sass or Tailwind, and no method
that a team has to adopt. It does not want to replace a formatter or a minifier.

[Recipes](language.md) are an option for those who want to write down which combinations of styles they mean. Nothing else
depends on them.

## Where it stands

[Status](status.md) says what works. The [plan](audit/IMPLEMENTATION_PLAN.md) says what comes next and why, and the
[tracker](audit/IMPLEMENTATION_TRACKER.md) how each part was checked.
