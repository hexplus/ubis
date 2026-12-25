# What a change reaches

`ubis impact` shows what depends on a class, an ID, a custom property, an animation, a rule, a file, or on everything
that changed since a commit. Use it before a change to see how far it goes, and after one to see where to look.

```text
$ ubis impact --gap
given in:
  src/app.css:2:3
3 rule(s):
  src/app.css:1:1  :root { --card-gap: calc(var(--gap) * 2) }  through --gap
  src/app.css:7:1  .toolbar { gap: var(--gap) }  through --gap
  src/app.css:5:1  .card { padding: var(--card-gap) }  through --gap, --card-gap
elements:
  .card
    src/page.jsx:4:21
  .toolbar
    src/page.jsx:3:21
used directly in markup and scripts:
  --gap  src/page.jsx:8:34
3 rule(s), and elements in 1 file(s)
```

```sh
ubis impact --gap                       # a custom property
ubis impact .card                       # a class; "#top" is an ID, "@spin" an animation
ubis impact .row --of src/a.module.css  # a class of one file
ubis impact src/app.css:6               # the rule or declaration on a line
ubis impact src/app.css                 # all styles of a file
ubis impact --since main                # whatever changed since the branch began
ubis impact --since main --format json  # for programs
```

## What is followed

- **Custom properties:** every `var()` with the name, and if that gives another custom property its uses too;
  `@container style()`; `var()` in `style` attributes, in class names such as `bg-[var(--gap)]` and in scripts.
- **Animations:** from what is in `@keyframes` to the rules that use them.
- **Classes:** every rule that has the class in its selector; rules that take it by `@apply` or `composes`.
- **Elements:** where markup and scripts have the class or ID that a rule is for, or the type of the element if it has
  neither. This includes CSS Modules and the styles of single components, like for [renaming](renaming.md).

`.card > p` is for "what is inside" of `.card`. The same is said if what a rule sets is inherited, as `color` is.
"What comes after" is for `+` and `~`. A place with "perhaps" may be something else, and says why.

With `--since`, the start is what [`ubis verify`](verifying.md) cannot prove to be the same. Rules that are gone count
as well, and are marked with "as it was". A change that only moves things without an effect reaches nothing.

## What it does not say

The answer is rather too long than too short. That a rule is reached does not mean that it wins; use
[`ubis explain`](explain.md) for one element.

What cannot be followed is listed under "not known": selectors without a name such as `*` or `[data-open]`, at-rules
that Ubis does not know, files in other languages, and recipes. These are not in the lists:

- elements that move because others change their size
- names that come from data, or from files that are not read
- what scripts do with a value that they read
- other declarations with `currentColor` or `em` on the elements that are found

A test changes a declaration in random pages and compares the styles of all elements before and after, in Chromium,
Firefox and WebKit: each one that looks different has to be in the answer.
