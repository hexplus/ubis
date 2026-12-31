# Correcting a project

`ubis fix` corrects what [`ubis check`](checking.md) finds. It makes a correction by itself only if it is proven that
browsers show the same as before, and lists the others:

```text
$ ubis fix
--- a/src/app.css
+++ b/src/app.css
@@ -1,5 +1,4 @@
 .card {
-  color: #222;
   padding: 1rem;
 }
 

not corrected:
  src/app.css:8:3 UB0004: no tested browser knows the property `backgroud`
    changes what browsers show: --suggested makes it
corrected 1 finding(s) in 1 file(s); 1 more could be, and 0 have no correction
```

```sh
ubis fix --dry-run            # print the changes, write nothing
ubis fix src/app.css          # only this file
ubis fix --code UB3001        # only corrections of this finding
ubis fix --interactive        # ask for each suggested correction
ubis fix --suggested          # make the suggested ones too
ubis fix --format json        # for programs
```

The changes are a diff that `git apply` can read.

## Three kinds of findings

| Kind | What is corrected | When |
| --- | --- | --- |
| **Safe**: browsers show the same | An earlier declaration that is repeated (UB3001), in one file. A comment in CSS that ignores nothing (UB0009) | Always |
| **Suggested**: brings back what was probably meant, so pages change | Misspelled names. A missing unit, as in `4` or `(min-width: 768)`. A missing `%`, bracket, colon or space in conditions and keyframes. `!importnat`. A repetition across two files | With `--suggested` or `--interactive` |
| **None** | Everything else, such as two classes of which one [does nothing](diagnostics.md#classes-without-effect-ub5001): only you know which one was meant | By you |

`backgroud: white` is an example of why the second kind is not made by itself. Browsers skip it. Corrected, it starts to
work, and may hide something that everybody got used to.

## What is checked

A correction is made only if all of this holds:

1. **Safe ones are proven.** For a repeated declaration, the [verifier](safety-model.md) of `ubis optimize` compares the
   stylesheet before and after. It does not know what was changed. It does not read nested rules, so repetitions in them
   are listed and not corrected. For a comment, all other text has to be the same.
2. **The finding is gone** when the project with the correction is checked again.
3. **Nothing new is found** that is a warning or an error.
4. **No other correction** changes the same text.

If several corrections do not hold together, Ubis looks for those that do not, leaves them out and says why. It checks
the project at most 200 times for that.

## What is written

- **Only files that were checked.** Not what they import from elsewhere, not `node_modules`, and not what git ignores,
  unless you name it.
- **Not generated CSS**, as far as it says so with `sourceMappingURL` or `@generated`: correct what it is made from. If
  you name such a file, it is corrected.
- **Only what git could bring back.** If one of the files has changes that are not committed, or is not in git, nothing
  is written. `--allow-dirty` writes anyway.
- **Only if the file is still the same** as when it was read.
- **Whole files.** Each is written next to the old one and then takes its place. If one cannot be replaced, those before
  it are put back. Line ends, a byte order mark, permissions and links stay.

## What is not promised

Safe means that every element gets the same computed styles. It says nothing about what else reads the file: scripts that
edit rules by their number, or a tool that cuts out the text between two comments.

A suggested correction is a guess about what somebody meant. Look at the page afterwards.
