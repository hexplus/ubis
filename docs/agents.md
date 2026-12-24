# AI agents and other programs

An agent changes CSS without seeing the page. Ubis answers from the source what the agent would otherwise guess: what a
class does, what depends on it, and whether a change kept the looks. No AI service is involved, and the same files
give the same answers.

There are three ways to ask:

| | For |
| --- | --- |
| The [command line](../README.md) | Agents that can run commands. [llms.txt](../llms.txt) tells them how |
| `--format json` and exit codes | Scripts and CI |
| `ubis mcp` | Agents that take tools by the [Model Context Protocol](https://modelcontextprotocol.io) |

## A way of working

1. Before the change: `ubis impact .card`. It lists the rules and the elements that depend on the class, and what is not
   known.
2. The change.
3. After it: `ubis check --since HEAD`, for mistakes that are new.
4. If the page should look as before: `ubis verify --since HEAD`. If it should not, this lists what is different.

`(possible)`, "not proven", `depends` and `undecided` mean that something could not be decided. They are a reason to look,
not a finding.

## `ubis mcp`

The program speaks the protocol on standard input and output, and works on the directory in which it is started. Most
clients take a configuration like this one:

```json
{ "mcpServers": { "ubis": { "command": "ubis", "args": ["mcp"] } } }
```

| Tool | Answers |
| --- | --- |
| `check` | [Mistakes](checking.md) in the project, or only new ones with `since` |
| `explain` | [Which declaration wins](explain.md) for a property, for an element of an HTML file or a class |
| `impact` | [What depends](impact.md) on a class, a custom property, a rule or a file, or on what changed |
| `verify` | [If a changed stylesheet](verifying.md) gives every element the same styles |
| `preview_fix` | A diff of [corrections](corrections.md) |
| `preview_rename` | A diff of a [renaming](renaming.md), and the places that need a look |
| `doctor` | Which files are read, and which are not |

- **The answers are those of the command line.** Each tool runs the command of that name, without colors or shortcuts of
  its own. Findings are an answer; `isError` means that there was none.
- **No tool writes.** To apply a preview, the agent edits the files, or runs `ubis fix` or `ubis rename` where it may.
- **Paths outside of the directory are refused.** What the files of the project name can still lead
  outside: an `@import` or a `<link>`, through which only `.css` files are read, the source map of a stylesheet, and the
  settings in `ubis.config.json`.
- An answer of more than 60,000 bytes is cut off, and says so.

It was tried with the client of the official TypeScript SDK, version 1.32, and not with a particular agent.

## For programs

| Exit code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | It ran, and found something: an error, a difference, a problem |
| 2 | It could not run: wrong usage, or a file that cannot be read |

`check`, `fix`, `explain`, `impact`, `verify`, `rename`, `analyze`, `optimize` and `doctor` take `--format json`. The codes
of [diagnostics](diagnostics.md) are stable. The JSON is not yet promised to stay as it is before a first release.
