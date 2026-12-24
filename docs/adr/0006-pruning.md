# 6. Leaving out variants needs two reasons

Tools that search for names and delete what they do not find have a known failure: a class that arrives
as data. Tools that read the code instead cannot follow every way to build a string. So something is
left out only if **both** agree: the name does not occur, and every use of the recipe can be read.

- The search is as crude as possible, so that it errs towards keeping. It compares runs of letters, in
  every text file, comments included.
- The reading is careful. It understands class attributes and `classes()` calls whose values are all written in
  the files. Everything else that mentions the recipe counts as unreadable.
- Scripts that add to the classes of an element, by a name that cannot be read, could mean any recipe, so
  they keep everything. Replacing all classes is different: the new string has to contain the recipe's name,
  and the rule above applies to the place it comes from. Helpers such as
  `el(tag, className)` are common, and would otherwise make the option useless.
- Values are followed through choices, variables, functions, tables, callbacks, properties of components and
  imports. There is no full parser for JavaScript behind this. Where a name could mean several variables, the
  values of all of them count, which can only keep too much. Everything that is given away is followed to
  where it goes, because it can be changed there. If one place on the way cannot be read, nothing is concluded.
- That has to hold for scripts nobody thought of. `tests/browser/values.test.mjs` runs 30,000 random
  scripts, in which variables hide each other and some values only exist at run time.
  `tests/browser/components.test.mjs` generates 300 projects of several files for each of React, Solid, Vue,
  Svelte and Astro, builds them with the frameworks' own compilers and runs them. Both fail if a value that was used
  was left out.
- Recipes are often called like tags, `button` above all. So a string that can only be the name of a tag does
  not count. For a project's own function this must follow from its text, and everything unusual, such as a
  second meaning of the function's name in the file, makes it count again. If a script reads names of tags,
  other than to compare them, they all count.
- Neither can see classes that come from outside. Turning the option on is the author's statement that
  there are none, and `keep` lists exceptions.

A real parser would allow a little more. It would be a large dependency for each of the languages, and still see
no types and no data.

**Cost.** Little is left out of applications whose variants arrive as data, or of
recipes whose name is a common word in scripts. The report says which place in the code is the reason. Unused recipes of a
shared library are found reliably, and are likely most of what there is to save; that has not been
measured on a real project.

Selectors are not shortened. A default stays "none of the others", with the values that were left out
among them, so what remains means exactly what it meant.
