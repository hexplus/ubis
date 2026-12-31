// Starts `ubis lsp` and leaves everything about names and findings to it. What is
// ordinary CSS in a .ubis.css file goes to the library that VS Code's own CSS
// support uses, which is shown the file as plain CSS, all positions unchanged.
const { execFile } = require("node:child_process");
const { createRequire } = require("node:module");
const { join, resolve } = require("node:path");
const { getCSSLanguageService } = require("vscode-css-languageservice");
const vscode = require("vscode");
const { LanguageClient, State } = require("vscode-languageclient/node");
const { TextDocument } = require("vscode-languageserver-textdocument");

const markup = ["html", "javascript", "javascriptreact", "typescript", "typescriptreact", "vue", "svelte", "astro"];
const css = getCSSLanguageService({ clientCapabilities: { textDocument: { completion: { completionItem: { snippetSupport: true, documentationFormat: ["markdown"] } }, hover: { contentFormat: ["markdown"] } } } });

let client;

exports.activate = async (context) => {
  let turn = Promise.resolve();
  // One after the other, or two servers could be left running.
  const restart = () => (turn = turn.then(start, start));
  context.subscriptions.push(
    vscode.commands.registerCommand("ubis.restart", restart),
    vscode.workspace.onDidChangeConfiguration((e) =>
      ["ubis.path", "ubis.ordinaryCss"].some((s) => e.affectsConfiguration(s)) && restart()),
    vscode.languages.registerColorProvider({ language: "ubis", scheme: "file" }, colors),
  );
  await restart();
  return { running };
};

exports.deactivate = () => client?.stop();

const running = () => client?.state === State.Running;

async function start() {
  await client?.stop().catch(() => {});
  client = undefined;
  const command = program();
  const cwd = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
  const problem = await new Promise((done) => execFile(command, ["lsp", "--help"], { cwd }, done));
  if (problem) {
    const why = problem.code === "ENOENT" ? "was not found" : "has no language server; it may be too old";
    const settings = "Open Settings";
    vscode.window
      .showErrorMessage(`Ubis: the program \`${command}\` ${why}. Install the package ubis-cli, or set "ubis.path".`, settings)
      .then((picked) => picked && vscode.commands.executeCommand("workbench.action.openSettings", "ubis.path"));
    return;
  }
  const ordinary = vscode.workspace.getConfiguration("ubis").get("ordinaryCss");
  client = new LanguageClient("ubis", "Ubis", { command, args: ["lsp"], options: { cwd } }, {
    initializationOptions: { ordinaryCss: ordinary },
    documentSelector: ["ubis", ...(ordinary ? ["css"] : []), ...markup].map((language) => ({ language, scheme: "file" })),
    middleware: {
      async provideCompletionItem(document, position, trigger, token, next) {
        const ours = await next(document, position, trigger, token);
        const list = Array.isArray(ours) ? ours : ours?.items;
        // At-rules exist in CSS as well; anything else is one or the other.
        if (list && !String(list[0]?.label).startsWith("@")) return ours;
        const more = await asCss(document, (d, sheet) =>
          client.protocol2CodeConverter.asCompletionResult(css.doComplete(d, position, sheet)));
        return more ? new vscode.CompletionList([...(list ?? []), ...more.items], more.isIncomplete) : ours;
      },
      async provideHover(document, position, token, next) {
        const ours = await next(document, position, token);
        return ours ?? asCss(document, (d, sheet) => client.protocol2CodeConverter.asHover(css.doHover(d, position, sheet)));
      },
    },
  });
  await client.start();
}

/** Ask the CSS library about a document. Null if there is nothing to ask. */
async function asCss(document, ask) {
  if (document.languageId !== "ubis" || !running()) return null;
  const { version } = document;
  const text = await client.sendRequest("ubis/css", { textDocument: { uri: document.uri.toString() } });
  if (typeof text !== "string" || document.version !== version) return null;
  const plain = TextDocument.create(document.uri.toString(), "css", version, text);
  return ask(plain, css.parseStylesheet(plain));
}

const colors = {
  provideDocumentColors: (document) =>
    asCss(document, (d, sheet) =>
      css.findDocumentColors(d, sheet).map(({ range, color: c }) =>
        new vscode.ColorInformation(asRange(range), new vscode.Color(c.red, c.green, c.blue, c.alpha)))),
  provideColorPresentations: (color, { document, range }) =>
    asCss(document, (d, sheet) =>
      css.getColorPresentations(d, sheet, color, range).map((p) => new vscode.ColorPresentation(p.label))),
};

const asRange = ({ start, end }) => new vscode.Range(start.line, start.character, end.line, end.character);

/** The setting, the package in the workspace, or a command on the PATH. */
function program() {
  const folders = (vscode.workspace.workspaceFolders ?? []).map((f) => f.uri.fsPath);
  const set = vscode.workspace.getConfiguration("ubis").get("path");
  if (set) return /[\\/]/.test(set) ? resolve(folders[0] ?? "", set) : set;
  for (const folder of folders) {
    try {
      const { binary } = createRequire(join(folder, "package.json"))("ubis-cli");
      if (binary) return binary;
    } catch {
      // Not installed there.
    }
  }
  return "ubis";
}
