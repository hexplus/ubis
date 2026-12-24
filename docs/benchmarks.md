# Measurements

Recorded on 24 December 2026 on Windows 11 with an Intel i7-12650H and a release build. Each time is the median of
several runs of the program, including its start. They are indicative: one machine, and no control over what else
it was doing.

## Ordinary stylesheets

Five runs each.

| Input | Rules | `analyze` | `optimize` | Rewrites | Bytes |
| --- | --- | --- | --- | --- | --- |
| Bootstrap 5.3.9 | 2,553 | 0.58 s | 0.06 s | 1 | 280,620 → 280,582 |
| Bulma 1.0.4 | 4,233 | 1.2 s | 0.12 s | 21 | 763,923 → 763,613 |
| Animate.css 4.1.1 | 114 | 0.05 s | 0.02 s | 0 | unchanged |

Safe rewrites save under 0.05% on published frameworks, so size is not a reason to use Ubis. Optimized Bootstrap
and Bulma gave identical computed styles (22 properties) on 21,300 elements in Chromium, Firefox and WebKit.

`analyze` spends most of its time counting pairs of rules whose order matters. It stops after 400,000
comparisons, which Bulma reaches.

## Projects with many recipes

Generated input: each recipe has two axes, five variants and a slot, every third one a rule for `svg` inside, and
one in twenty composes another. There are ten recipes in a file, and one element for each in the markup.
Five runs for 1,000 recipes and three for 4,000; two with `--split`.

| | 1,000 recipes | 4,000 recipes |
| --- | --- | --- |
| CSS written | 457 kB | 1.9 MB |
| `check`, with markup | 0.19 s | 0.77 s |
| `compile` | 0.19 s | 0.75 s |
| `compile --prune` | 0.22 s | 0.89 s |
| `compile --split`, new output | 2.5 s, 618 stylesheets | 11 s, 2,468 stylesheets |
| `compile --split`, output already there | 0.8 s | 3.6 s |

Time grows with the input, and nothing is cached between runs. With `--split`, most of it goes into creating
files, about 8,900 in the last column. For response times while typing, see [editors](editors.md#speed).

## Variants that change a slot

A variant that changes a slot is written twice; [ADR 5](adr/0005-slot-variants.md) says why. This is the worst case: 1,000
recipes like the ones above, from another generator, in which all five variants change the slot. Five runs each.

| | No variant changes a slot | All of them do |
| --- | --- | --- |
| CSS written | 553 kB | 3.7 MB |
| The same, with gzip | not measured | 207 kB |
| `check`, with markup | 0.30 s | 0.68 s |
| `compile` | 0.32 s | 0.58 s |

Without the second copy and what it needs, the last column was 2.0 MB, 113 kB with gzip, 0.54 s and 0.39 s, but slots in deep
nests could follow the wrong recipe.

## Not measured

- **Other tools.** A fair comparison needs the same projects (landing page, catalog, dashboard, design system) built
  with modular CSS, Tailwind, Panda or vanilla-extract, Lightning CSS alone and Ubis, compared by size, build time,
  memory and style recalculation. They do not exist, so no comparison is claimed.
- **How often the diagnostics are right.** That needs a corpus in which people have marked the real problems.
