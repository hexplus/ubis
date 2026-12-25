// Runs inside VS Code; see run.mjs.
const assert = require("node:assert/strict");
const vscode = require("vscode");

const run = (command, ...args) => vscode.commands.executeCommand(command, ...args);
const label = (c) => (typeof c.label === "string" ? c.label : c.label.label);

async function until(what, f) {
  const end = Date.now() + 20_000;
  for (;;) {
    const value = await f();
    if (value) return value;
    if (Date.now() > end) throw new Error(`timed out: ${what}`);
    await new Promise((r) => setTimeout(r, 50));
  }
}

async function open(path) {
  const uri = vscode.Uri.joinPath(vscode.workspace.workspaceFolders[0].uri, path);
  const document = await vscode.workspace.openTextDocument(uri);
  return vscode.window.showTextDocument(document);
}

const tests = {
  async "files are recognized"() {
    assert.equal((await open("styles/a.ubis.css")).document.languageId, "ubis");
  },

  async "a misspelled class is reported and corrected"() {
    const { document } = await open("src/x.html");
    const [found] = await until("a finding", () => {
      const l = vscode.languages.getDiagnostics(document.uri);
      return l.length && l;
    });
    assert.equal(found.code.value, "UB4002");
    assert.equal(document.getText(found.range), "dnager");
    const fixes = await run("vscode.executeCodeActionProvider", document.uri, found.range);
    const fix = fixes.find((f) => f.title === "Change to `danger`");
    assert(await vscode.workspace.applyEdit(fix.edit));
    assert.match(document.getText(), /"btn danger"/);
    await until("no findings", () => vscode.languages.getDiagnostics(document.uri).length === 0);
  },

  async "from a class to its rule"() {
    const { document } = await open("src/x.html");
    const [to] = await run("vscode.executeDefinitionProvider", document.uri, new vscode.Position(0, 21));
    assert.match((to.uri ?? to.targetUri).path, /a\.ubis\.css$/);
  },

  async "names complete in both languages"() {
    const css = (await open("styles/a.ubis.css")).document;
    const inVar = await run("vscode.executeCompletionItemProvider", css.uri, new vscode.Position(6, 15));
    assert.deepEqual(inVar.items.map(label), ["--ink"]);
    const html = (await open("src/x.html")).document;
    const inClass = await run("vscode.executeCompletionItemProvider", html.uri, new vscode.Position(0, 19), " ");
    assert(inClass.items.map(label).includes("plain"));
  },

  async "ordinary CSS is VS Code's"() {
    const editor = await open("styles/a.ubis.css");
    const { document } = editor;
    await editor.edit((e) => {
      e.insert(new vscode.Position(0, 0), "@\n");
      e.insert(new vscode.Position(7, 0), "  disp;\n  @\n");
    });
    const at = (line, character) => run("vscode.executeCompletionItemProvider", document.uri, new vscode.Position(line, character));
    const first = (await at(8, 6)).items;
    const display = first.find((c) => label(c) === "display");
    assert(display, `properties: ${first.map(label)}`);
    const range = display.range ?? display.textEdit?.range;
    if (range) assert.equal((range.replacing ?? range).start.line, 8);
    for (const [line, character, name] of [[0, 1, "@recipe"], [9, 3, "@variant"]]) {
      const rules = (await at(line, character)).items.map(label);
      assert(rules.includes(name) && rules.includes("@media"), rules.join(" "));
    }
    await run("workbench.action.files.revert");
    await until("the file as it was", () => document.lineAt(7).text === "");
    const hover = await run("vscode.executeHoverProvider", document.uri, new vscode.Position(6, 4));
    assert.match(hover.flatMap((h) => h.contents).map((c) => c.value).join(), /Sets the color/);
    const colors = await until("colors", async () => {
      const l = await run("vscode.executeDocumentColorProvider", document.uri);
      return l?.length && l;
    });
    assert.deepEqual(colors.map((c) => document.getText(c.range)), ["#123456", "red"]);
  },

  async "ordinary CSS is checked, and names are renamed everywhere"() {
    const { document } = await open("plain/a.css");
    const mine = () => vscode.languages.getDiagnostics(document.uri).filter((d) => d.source === "ubis");
    const [found] = await until("a finding", () => mine().length && mine());
    assert.equal(document.getText(found.range), "colr");
    const at = new vscode.Position(0, 2);
    const hover = await run("vscode.executeHoverProvider", document.uri, at);
    assert.match(hover.flatMap((h) => h.contents).map((c) => c.value).join(), /used in 1 place/);
    const places = await run("vscode.executeReferenceProvider", document.uri, at);
    const files = new Set(places.map((p) => p.uri.path.split("/").pop()));
    assert.deepEqual([...files].sort(), ["a.css", "y.html"]);
    const edit = await run("vscode.executeDocumentRenameProvider", document.uri, at, "panel");
    assert.equal(edit.size, 2, "also in the markup, and not only what VS Code knows of one file");
    assert(await vscode.workspace.applyEdit(edit));
    const page = await open("plain/y.html");
    assert.equal(page.document.getText().trim(), '<p class="panel">');
    assert.match(document.getText(), /^\.panel/);
    for (const file of ["plain/y.html", "plain/a.css"]) {
      await open(file);
      await run("workbench.action.files.revert");
    }
    await open("plain/a.css");
    const again = await until("the finding as it was", () => mine().find((d) => document.getText(d.range) === "colr"));
    const fix = (await run("vscode.executeCodeActionProvider", document.uri, again.range)).find((f) => f.title === "Change to `color`");
    assert(await vscode.workspace.applyEdit(fix.edit));
    await until("no findings", () => mine().length === 0);
  },

  async "nothing else is reported"() {
    await until("no findings", () => vscode.languages.getDiagnostics().every(([, l]) => l.length === 0));
  },
};

exports.run = async () => {
  const { running } = await vscode.extensions.getExtension("hexplus.ubis").activate();
  assert(running(), "the language server runs");
  let failed = 0;
  for (const [name, test] of Object.entries(tests)) {
    try {
      await test();
      console.log(`ok: ${name}`);
    } catch (e) {
      failed++;
      console.error(`FAILED: ${name}\n${e.stack}`);
    }
  }
  if (failed) throw new Error(`${failed} failed`);
};
