# Evaluation

How many mistakes in CSS Ubis finds, how much correct CSS it reports, and how other tools do on the same input.
`tests/evaluation/evaluate.mjs` measures it, and anyone can run it again.

## What decides

Three browsers do: Chromium, Firefox and WebKit, in the versions of Playwright 1.66.1. Something is correct if at least
one of them accepts it, and a mistake if none does. No person marked anything, and no tool counts as right.

The CSS comes from packages on npm. Each different declaration, selector and media query in them is asked once.

1. **Published CSS as it is.** What a browser accepts must not be reported.
2. **Mistakes made on purpose** in this CSS: a letter wrong in a name, a unit left out, a value from another property, and
   others. Those that a browser accepts by accident are left out. Each is in a file of its own, as some tools stop at the
   first mistake.

There are three groups of packages. Ubis was improved with what the first two showed:

| Group | Packages | Used to improve Ubis |
| --- | --- | --- |
| `known` | 24 | Yes |
| `later` | 14 | Yes, after `known` |
| `unseen` | 15 | No. What was missed in it was not used |

## Results

Recorded on 24 December 2026, for the group `unseen`: 185 files.

### Correct CSS that is reported

Lower is better.

| | Accepted by a browser | Ubis | Stylelint | Biome | csstree-validator | Lightning CSS | esbuild |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Declarations | 7,245 | 0 | 18 | 0 | 78 | 0 | 0 |
| Selectors | 6,043 | 0 | 0 | 0 | 0 | 0 | 0 |
| Media queries | 115 | 0 | 0 | 0 | 0 | 0 | 0 |

In the other two groups, Ubis reports none either: of 58,935 declarations, selectors and media queries.

### Mistakes that are found

6,699 mistakes, made with three seeds. Shares are rounded down, so 100% means all of them.

| Mistake | Tried | Ubis | Stylelint | Biome | csstree-validator | Lightning CSS | esbuild |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Misspelled property | 600 | 100% | 100% | 100% | 100% | 0% | 67.1% |
| Misspelled word in a value | 559 | 99.6% | 100% | 43.2% | 56.5% | 43.4% | 0% |
| Misspelled unit | 586 | 100% | 95.3% | 100% | 93.8% | 0% | 0% |
| Unit left out | 347 | 99.4% | 97.4% | 2.5% | 88.4% | 0% | 0% |
| Misspelled function | 600 | 100% | 100% | 100% | 99.8% | 0% | 1.6% |
| Color with a missing digit | 600 | 100% | 100% | 100% | 100% | 0% | 0% |
| Value of another property | 449 | 98.2% | 99.7% | 0% | 98.8% | 0% | 0% |
| One value too many | 498 | 95.3% | 97.5% | 10.8% | 97.7% | 10.4% | 1.6% |
| Semicolon left out | 600 | 100% | 100% | 100% | 100% | 0% | 0% |
| Colon left out | 600 | 100% | 100% | 100% | 100% | 100% | 100% |
| Misspelled pseudo-class or element | 556 | 100% | 93.7% | 100% | 0% | 100% | 0% |
| Misspelled media feature or word | 242 | 100% | 72.7% | 63.2% | 28% | 39.2% | 28% |
| Unit left out in a media query | 62 | 100% | 100% | 0% | 0% | 0% | 0% |
| Misspelled at-rule | 400 | 100% | 100% | 99.7% | 100% | 100% | 0% |
| **All** | 6,699 | **99.4%** | 97.7% | 74.6% | 83.1% | 29% | 16.2% |

### Mistakes that were there

The published files contain a few mistakes of their own. Not counted are hacks for old browsers and what has a vendor
prefix, as they are there on purpose.

| Group | Declarations that no browser accepts | Ubis | Stylelint | Biome | csstree-validator |
| --- | --- | --- | --- | --- | --- |
| `known` | 55 | 53 | 37 | 1 | 49 |
| `later` | 50 | 50 | 50 | 35 | 50 |
| `unseen` | 5 | 5 | 3 | 1 | 4 |

### Corrections

For misspelled names, `ubis fix --suggested` was asked to correct them. It counts only if the original comes back.

| Mistake | Corrected |
| --- | --- |
| Misspelled property | 98.8% |
| Misspelled word in a value | 87.1% |
| Misspelled unit | 78.3% |
| Misspelled function | 96% |
| Misspelled pseudo-class or element | 60.4% |
| Misspelled media feature or word | 60.7% |

A misspelled name can be close to several others, so this cannot reach 100%. That is why these corrections are only made
when asked for; see [corrections](corrections.md).

## What to make of it

- **It favors Ubis.** The same browsers decide here that were asked when [its tables](adr/0009-validity-from-browsers.md) were
  made. Stylelint and csstree-validator follow the specifications, so they report some things that a browser accepts.
- **Stylelint finds almost as much**, and more than Ubis where a value is repeated, comes from another property, or has a
  misspelled word. It also has many rules about style that Ubis does not have. If you use it already, Ubis adds little to
  this part; what it adds is about [classes, conflicts and what wins](checking.md).
- **The other tools have other aims.** Lightning CSS and esbuild are compilers and only warn on the side. Biome checks
  few values.
- **The mistakes are made by a program.** Which ones people make, and how often, is not known.
- **Only what browsers discard is measured.** A valid value that is not what you meant is no mistake here. Nor does this say
  how often other findings are right, such as [classes without effect](diagnostics.md#classes-without-effect-ub5001);
  those are compared with browsers on random pages.
- **Values with `var()`** and custom properties are left out, because what they give depends on the page.

Tools: Stylelint 18.3.0 with `stylelint-config-recommended` 19.1.0, without its two rules about order and repetition; Biome
2.6.12, only its reports about unknown and invalid CSS; csstree-validator 4.0.1; Lightning CSS 1.33.0 with
`errorRecovery`; esbuild 0.28.2. One rule of Stylelint stopped with an error for 35 of the mistakes, which count as not
found.

## Run it again

```sh
cargo build --release
cd tests/evaluation && npm ci --ignore-scripts && npx playwright install
node evaluate.mjs                       # the group unseen, about a minute
node evaluate.mjs known                 # another group
SEED=2 node evaluate.mjs                # other mistakes
SHOW=Ubis node evaluate.mjs             # also what Ubis got wrong
```

A group is only independent until someone looks at what was missed in it. Whoever improves the checks with `unseen` should
move it and choose new packages.
