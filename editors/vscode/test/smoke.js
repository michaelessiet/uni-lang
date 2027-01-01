// Checks of the extension that need no VS Code. Run with `npm test` in editors/vscode.
//
//   1. package.json: every file it names exists and every JSON file parses.
//   2. extension.js loads with stand-ins for `vscode` and the language client, activates,
//      and registers the commands package.json names.
//   3. The command the extension starts (`uni lsp`) answers initialize, didOpen and hover.
//   4. The test explorer's parts read real `uni test` output.
//
// Parts 3 and 4 need the compiler: the UNI environment variable, else
// compiler/target/release/uni, else `uni` on PATH.
'use strict';

const assert = require('assert');
const cp = require('child_process');
const fs = require('fs');
const Module = require('module');
const os = require('os');
const path = require('path');
const { pathToFileURL } = require('url');
const stub = require('./vscode-stub');
const lsp = require('./lsp-client');

const extensionDir = path.resolve(__dirname, '..');
const repo = path.resolve(extensionDir, '..', '..');
const readJson = (file) => JSON.parse(fs.readFileSync(path.join(extensionDir, file), 'utf8'));

function findUni() {
    const candidates = [process.env.UNI, path.join(repo, 'compiler', 'target', 'release', 'uni')].filter(Boolean);
    for (const candidate of candidates) {
        if (fs.existsSync(candidate)) return path.resolve(candidate);
    }
    for (const dir of (process.env.PATH || '').split(path.delimiter)) {
        if (dir && fs.existsSync(path.join(dir, 'uni'))) return path.join(dir, 'uni');
    }
    return undefined;
}
const uni = findUni();

// Tests that pass and fail in each way. Written to a temporary folder when needed, so that
// `uni test` on the repository never meets tests that fail on purpose.
const FAILING = String.raw`fn half(n: i64): Result<i64> {
    if n % 2 != 0 {
        return error("odd: {n}")
    }
    return n / 2
}

test "half works" {
    assert half(4)? == 2
}

test "half fails on purpose" {
    assert half(4)? == 3
}

test "half returns an error" {
    assert half(3)? == 1
}

test "half works twice, with \"quotes\"" {
    assert half(8)? == 4
}
`;
let failingFile;
function failingFixture() {
    if (!failingFile) {
        failingFile = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'uni-vscode-test-')), 'failing.uni');
        fs.writeFileSync(failingFile, FAILING);
    }
    return failingFile;
}

// --- loading extension.js with stand-ins ---------------------------------------------------

let current; // the stand-in `vscode` of the activation being tested
const clients = [];
class FakeLanguageClient {
    constructor(id, name, serverOptions, clientOptions) {
        Object.assign(this, { id, name, serverOptions, clientOptions, started: false });
        clients.push(this);
    }
    async start() {
        this.started = true;
    }
    async stop() {
        this.started = false;
    }
}
const realLoad = Module._load;
Module._load = function (request, ...rest) {
    if (request === 'vscode') return current.vscode;
    if (request === 'vscode-languageclient/node') return { LanguageClient: FakeLanguageClient };
    return realLoad.call(this, request, ...rest);
};

async function activate(options) {
    current = stub.create(options);
    clients.length = 0;
    for (const key of Object.keys(require.cache)) {
        if (key.startsWith(extensionDir) && !key.includes('node_modules') && !key.includes(path.sep + 'test' + path.sep)) delete require.cache[key];
    }
    const extension = require(path.join(extensionDir, 'extension.js'));
    const storage = fs.mkdtempSync(path.join(os.tmpdir(), 'uni-vscode-test-'));
    const context = { subscriptions: [], globalStorageUri: current.vscode.Uri.file(storage) };
    const api = extension.activate(context);
    await api.ready;
    return { extension, context, log: current.log, vscode: current.vscode, storage };
}

// --- the tests -------------------------------------------------------------------------------

const tests = [];
// `needsUni`: the test runs the compiler. `needsPath`: a folder it needs, with what to do without it.
const test = (name, fn, needsUni = false, needsPath) => tests.push({ name, fn, needsUni, needsPath });

test('package.json names files that exist, and the JSON files parse', () => {
    const pkg = readJson('package.json');
    assert.strictEqual(pkg.name, 'uni-lang');
    assert.strictEqual(pkg.displayName, 'Uni');
    assert.strictEqual(pkg.publisher, 'uni-lang');
    assert.match(pkg.version, /^\d+\.\d+\.\d+$/); // the marketplace takes no candidates
    assert.ok(pkg.engines.vscode, 'engines.vscode');
    assert.ok(pkg.activationEvents.includes('onLanguage:uni'));
    assert.ok(pkg.activationEvents.includes('workspaceContains:uni.toml'));
    assert.ok(fs.existsSync(path.join(extensionDir, pkg.main)), pkg.main);

    const c = pkg.contributes;
    const named = [
        ...c.languages.map((l) => l.configuration),
        ...c.grammars.map((g) => g.path),
        ...c.snippets.map((s) => s.path),
    ];
    for (const file of named) {
        assert.ok(fs.existsSync(path.join(extensionDir, file)), `${file} is named in package.json and does not exist`);
        readJson(file);
    }
    assert.deepStrictEqual(c.languages[0].extensions, ['.uni']);
    assert.strictEqual(c.grammars[0].scopeName, 'source.uni');
    assert.strictEqual(readJson(c.grammars[0].path).scopeName, 'source.uni');
    assert.strictEqual(readJson(c.grammars[1].path).scopeName, c.grammars[1].scopeName);
    assert.ok(c.breakpoints.some((b) => b.language === 'uni'));
    assert.ok(c.configuration.properties['uni.path'].default === 'uni');
    assert.ok(c.configuration.properties['uni.trace.server']);
    assert.strictEqual(c.configurationDefaults['[uni]']['editor.formatOnSave'], true);
    assert.strictEqual(c.configurationDefaults['[uni]']['editor.tabSize'], 4);

    // Menus and launch templates only name commands and types that exist.
    const commands = new Set(c.commands.map((x) => x.command));
    for (const entries of Object.values(c.menus)) {
        for (const entry of entries) assert.ok(commands.has(entry.command), `menu names unknown command ${entry.command}`);
    }
    const types = c.debuggers[0].configurationSnippets.map((s) => s.body.type).sort();
    assert.deepStrictEqual(types, ['cppdbg', 'lldb', 'lldb-dap', 'uni', 'uni']);
    for (const snippet of c.debuggers[0].configurationSnippets) {
        if (snippet.body.type !== 'uni') assert.strictEqual(snippet.body.preLaunchTask, 'uni: build debug');
    }

    for (const ignored of fs.readFileSync(path.join(extensionDir, '.vscodeignore'), 'utf8').split('\n')) {
        assert.ok(!['extension.js', 'lib/**', 'syntaxes/**', 'snippets/**', 'node_modules/**'].includes(ignored.trim()), `.vscodeignore leaves out ${ignored}`);
    }
});

test('the grammar is the same file as editors/textmate/uni.tmLanguage.json', () => {
    const canonical = fs.readFileSync(path.join(repo, 'editors', 'textmate', 'uni.tmLanguage.json'));
    assert.ok(canonical.equals(fs.readFileSync(path.join(extensionDir, 'syntaxes', 'uni.tmLanguage.json'))), 'run `npm run sync-grammar`');
});

test('a ```uni block in Markdown is highlighted as Uni', async () => {
    // The injection grammar is tried on its own, with the tokenizer editors/textmate installs.
    const tm = path.join(repo, 'editors', 'textmate', 'node_modules');
    const vsctm = require(path.join(tm, 'vscode-textmate'));
    const oniguruma = require(path.join(tm, 'vscode-oniguruma'));
    const wasm = fs.readFileSync(path.join(tm, 'vscode-oniguruma', 'release', 'onig.wasm'));
    await oniguruma.loadWASM(wasm.buffer.slice(wasm.byteOffset, wasm.byteOffset + wasm.byteLength));
    const files = { 'markdown.uni.codeblock': 'syntaxes/uni.markdown-injection.json', 'source.uni': 'syntaxes/uni.tmLanguage.json' };
    const registry = new vsctm.Registry({
        onigLib: Promise.resolve({ createOnigScanner: (p) => new oniguruma.OnigScanner(p), createOnigString: (t) => new oniguruma.OnigString(t) }),
        loadGrammar: async (scope) => (files[scope] ? vsctm.parseRawGrammar(fs.readFileSync(path.join(extensionDir, files[scope]), 'utf8'), files[scope]) : null),
    });
    const grammar = await registry.loadGrammar('markdown.uni.codeblock');
    let stack = vsctm.INITIAL;
    const seen = [];
    for (const line of ['```uni', 'fn main() {', '    print("hi {name}")', '}', '```', 'fn after']) {
        const result = grammar.tokenizeLine(line, stack);
        stack = result.ruleStack;
        for (const t of result.tokens) seen.push([line.slice(t.startIndex, t.endIndex), t.scopes.join(' ')]);
    }
    const scopesOf = (text) => (seen.find((t) => t[0] === text) || [text, 'no such token'])[1];
    assert.ok(scopesOf('uni').includes('fenced_code.block.language'), scopesOf('uni'));
    assert.ok(scopesOf('fn').includes('meta.embedded.block.uni') && scopesOf('fn').includes('storage.type.function.uni'), scopesOf('fn'));
    assert.ok(scopesOf('main').includes('entity.name.function.uni'), scopesOf('main'));
    assert.ok(scopesOf('name').includes('meta.interpolation.uni'), scopesOf('name'));
    const after = seen.filter((t) => t[0].startsWith('fn'))[1];
    assert.ok(!after[1].includes('meta.embedded') && !after[1].includes('storage'), `after the block: ${after[1]}`);
}, false, path.join(repo, 'editors', 'textmate', 'node_modules', 'vscode-textmate'));

test('language-configuration.json and the snippets are well formed', () => {
    const config = readJson('language-configuration.json');
    assert.strictEqual(config.comments.lineComment, '//');
    const increase = new RegExp(config.indentationRules.increaseIndentPattern);
    const decrease = new RegExp(config.indentationRules.decreaseIndentPattern);
    assert.ok(increase.test('fn main() {'));
    assert.ok(increase.test('    const items = ['));
    assert.ok(increase.test('    match shape {   // each case'));
    assert.ok(!increase.test('    print("{name}")'));
    assert.ok(!increase.test('    // a comment with {'));
    assert.ok(!increase.test('    const p = Point { x: 1, y: 2 }'));
    assert.ok(decrease.test('    }'));
    assert.ok(!decrease.test('    x = 1'));
    for (const rule of config.onEnterRules) {
        new RegExp(rule.beforeText);
        if (rule.afterText) new RegExp(rule.afterText);
    }
    const word = new RegExp(config.wordPattern, 'g');
    assert.deepStrictEqual('parse_port(text)? == 0xFF'.match(word), ['parse_port', 'text', '0xFF']);
    assert.ok(config.autoClosingPairs.some((p) => p.open === '{' && !p.notIn), '`{` closes inside strings too, for interpolation');
    assert.ok(config.autoClosingPairs.some((p) => p.open === '"' && p.notIn.includes('string')));

    const snippets = readJson('snippets/uni.json');
    const prefixes = Object.values(snippets).flatMap((s) => [].concat(s.prefix));
    for (const wanted of ['fn', 'struct', 'enum', 'match', 'test', 'for', 'if const', 'async fn', 'main']) {
        assert.ok(prefixes.includes(wanted), `no snippet with the prefix ${wanted}`);
    }
    for (const [name, snippet] of Object.entries(snippets)) {
        assert.ok(Array.isArray(snippet.body) && snippet.body.length > 0 && snippet.description, `snippet ${name}`);
    }
});

test('the problem matcher reads the errors `uni check` prints', () => {
    const matcher = readJson('package.json').contributes.problemMatchers[0];
    const [first, second] = matcher.pattern.map((p) => ({ ...p, regexp: new RegExp(p.regexp) }));
    const expected = fs.readFileSync(path.join(repo, 'examples', 'errors', 'missing_mut.expected'), 'utf8').split('\n');
    const head = first.regexp.exec(expected[0]);
    assert.ok(head, expected[0]);
    assert.strictEqual(head[first.severity], 'error');
    assert.strictEqual(head[first.code], 'E0202');
    assert.ok(head[first.message].startsWith('`double_all` modifies'));
    const place = second.regexp.exec(expected[1]);
    assert.ok(place, expected[1]);
    assert.strictEqual(place[second.file], 'examples/errors/missing_mut.uni');
    assert.strictEqual(place[second.line], '9');
    assert.strictEqual(place[second.column], '16');
});

test('activate() registers the commands of package.json and starts `uni lsp`', async () => {
    const fake = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'uni-vscode-test-')), 'uni');
    fs.writeFileSync(fake, '#!/bin/sh\necho "uni 0.0.0"\n', { mode: 0o755 });
    const { log, extension, context } = await activate({ settings: { 'uni.path': fake }, workspaceFolders: [repo] });

    const wanted = readJson('package.json').contributes.commands.map((c) => c.command).sort();
    assert.deepStrictEqual([...log.commands.keys()].sort(), wanted);
    for (const name of ['uni.run', 'uni.test', 'uni.explain', 'uni.restartServer']) assert.ok(log.commands.has(name), name);

    assert.strictEqual(clients.length, 1, 'one language client');
    const client = clients[0];
    assert.ok(client.started);
    assert.strictEqual(client.id, 'uni', 'the id decides the name of the uni.trace.server setting');
    assert.deepStrictEqual(client.serverOptions, { command: fake, args: ['lsp'] });
    assert.ok(client.clientOptions.documentSelector.some((s) => s.language === 'uni' && s.scheme === 'file'));
    assert.deepStrictEqual(client.clientOptions.synchronize.fileEvents.map((w) => w.pattern), ['**/*.uni', '**/uni.toml']);
    assert.deepStrictEqual(log.errors, []);

    assert.strictEqual(log.providers.tasks.type, 'uni');
    assert.strictEqual(log.providers.debug.type, 'uni');
    assert.strictEqual(log.providers.content.scheme, 'uni-explain');
    assert.ok(log.providers.codeActions);
    assert.strictEqual(log.controllers.length, 1);
    assert.ok(context.subscriptions.length > 10);

    // The tasks the launch templates name exist, and send errors to the problem matcher.
    const tasks = log.providers.tasks.provider.provideTasks();
    const build = tasks.find((t) => t.name === 'build debug');
    assert.ok(build, 'the task `uni: build debug`');
    assert.strictEqual(build.source, 'uni');
    assert.strictEqual(build.execution.process, fake);
    assert.deepStrictEqual(build.execution.args.slice(0, 2), ['build', '-g']);
    assert.strictEqual(build.problemMatchers, '$uni');
    const resolved = log.providers.tasks.provider.resolveTask({ name: 'mine', scope: 2, definition: { type: 'uni', command: 'check', args: ['src'] } });
    assert.deepStrictEqual(resolved.execution.args, ['check', 'src']);

    // `uni: Run tests` runs every test of the folder.
    const runTests = tasks.find((t) => t.name === 'Run tests');
    assert.ok(runTests, 'the task `uni: Run tests`');
    assert.deepStrictEqual(runTests.execution.args, ['test', '.']);
    assert.strictEqual(runTests.group, 'test');
    assert.deepStrictEqual(tasks.find((t) => t.name === 'Run tests with coverage').execution.args, ['test', '--coverage', '.']);

    // The server puts Run and Debug above main and each test; `uni.codeLens: false` hides them.
    const middleware = client.clientOptions.middleware.provideCodeLenses;
    const document = { uri: current.vscode.Uri.file(path.join(repo, 'x.uni')) };
    assert.deepStrictEqual(middleware(document, null, () => ['lens']), ['lens']);
    current.settings['uni.codeLens'] = false;
    assert.deepStrictEqual(middleware(document, null, () => ['lens']), []);
    delete current.settings['uni.codeLens'];

    // "Explain E0202" beside an error's fixes.
    const actions = log.providers.codeActions.provideCodeActions(null, null, { diagnostics: [{ code: 'E0202' }, { code: { value: 'E0202' } }, { code: 12 }] });
    assert.deepStrictEqual(actions.map((a) => [a.title, a.command.command, a.command.arguments]), [['Explain E0202', 'uni.explain', ['E0202']]]);

    await extension.deactivate();
    assert.ok(!client.started, 'deactivate stops the client');
});

test('a missing executable gives a message naming uni.path, and activation still succeeds', async () => {
    const { log } = await activate({ settings: { 'uni.path': '/nowhere/bin/uni' } });
    assert.strictEqual(clients.length, 0, 'no client is started');
    assert.strictEqual(log.errors.length, 1);
    assert.ok(log.errors[0].includes('uni.path'), log.errors[0]);
    assert.ok(log.errors[0].includes('/nowhere/bin/uni'), log.errors[0]);
    assert.strictEqual(log.status.text, 'uni: not found');
    assert.strictEqual(log.commands.size, readJson('package.json').contributes.commands.length);

    // Commands say the same instead of failing.
    current.vscode.window.activeTextEditor = { document: { languageId: 'uni', isDirty: false, uri: current.vscode.Uri.file(path.join(repo, 'examples', '01_hello.uni')) } };
    await log.commands.get('uni.run')();
    assert.strictEqual(log.errors.length, 2);
    assert.strictEqual(log.executedTasks.length, 0);
});

test('the server the extension starts answers initialize, didOpen and hover', async () => {
    const { extension } = await activate({ settings: { 'uni.path': uni }, workspaceFolders: [repo] });
    const { command, args } = clients[0].serverOptions;
    await extension.deactivate();

    const server = lsp.start(command, args);
    try {
        const file = path.join(repo, 'examples', '19_tests.uni');
        const uri = pathToFileURL(file).toString();
        const text = fs.readFileSync(file, 'utf8');
        const init = await server.request('initialize', {
            processId: process.pid,
            rootUri: pathToFileURL(repo).toString(),
            workspaceFolders: [{ uri: pathToFileURL(repo).toString(), name: 'uni-lang' }],
            capabilities: { textDocument: { hover: { contentFormat: ['markdown', 'plaintext'] } } },
        });
        const caps = init.capabilities;
        for (const name of ['hoverProvider', 'definitionProvider', 'referencesProvider', 'renameProvider', 'documentFormattingProvider', 'codeActionProvider',
            'completionProvider', 'signatureHelpProvider', 'documentSymbolProvider', 'workspaceSymbolProvider', 'inlayHintProvider', 'foldingRangeProvider', 'semanticTokensProvider',
            'typeDefinitionProvider', 'implementationProvider', 'documentHighlightProvider', 'callHierarchyProvider', 'selectionRangeProvider', 'codeLensProvider',
            'documentRangeFormattingProvider']) {
            assert.ok(caps[name], `the server does not announce ${name}`);
        }
        assert.ok(caps.completionProvider.triggerCharacters.includes('.'));
        server.notify('initialized', {});
        server.notify('textDocument/didOpen', { textDocument: { uri, languageId: 'uni', version: 1, text } });
        const diagnostics = await server.waitFor('textDocument/publishDiagnostics', (p) => p.uri === uri);
        assert.deepStrictEqual(diagnostics.diagnostics, [], 'the example has no errors');

        // `clamp` in `assert clamp(5, 0, 10) == 5`.
        const line = text.split('\n').findIndex((l) => l.includes('assert clamp(5'));
        const hover = await server.request('textDocument/hover', { textDocument: { uri }, position: { line, character: text.split('\n')[line].indexOf('clamp') + 1 } });
        assert.ok(hover && hover.contents, 'a hover answer');
        const shown = typeof hover.contents === 'string' ? hover.contents : hover.contents.value;
        assert.ok(shown.includes('fn clamp(value: i64, low: i64, high: i64): i64'), shown);

        // What the test explorer finds is what the server lists as symbols.
        const symbols = await server.request('textDocument/documentSymbol', { textDocument: { uri } });
        const { discoverTests } = require('../lib/tests');
        assert.deepStrictEqual(symbols.filter((s) => s.name.startsWith('test ')).map((s) => s.range.start.line), discoverTests(text).map((t) => t.line));

        await server.request('shutdown', null);
        server.notify('exit', null);
        assert.strictEqual(await server.exited(), 0);
    } finally {
        server.kill();
    }
}, true);

test('the code lenses of the server run and debug one test, and main', async () => {
    const { log, vscode, storage } = await activate({ settings: { 'uni.path': uni }, workspaceFolders: [repo], extensions: ['vadimcn.vscode-lldb'] });
    const file = failingFixture();
    const uri = pathToFileURL(file).toString();
    const server = lsp.start(uni, ['lsp']);
    let lenses;
    try {
        await server.request('initialize', { processId: process.pid, capabilities: {} });
        server.notify('initialized', {});
        server.notify('textDocument/didOpen', { textDocument: { uri, languageId: 'uni', version: 1, text: FAILING } });
        lenses = await server.request('textDocument/codeLens', { textDocument: { uri } });
        await server.request('shutdown', null);
        server.notify('exit', null);
    } finally {
        server.kill();
    }
    // Two lenses above each test, with commands the extension has.
    assert.strictEqual(lenses.length, 8);
    for (const lens of lenses) assert.ok(log.commands.has(lens.command.command), lens.command.command);
    const quoted = lenses.find((l) => l.command.command === 'uni.runTest' && l.command.arguments[1].includes('quotes'));
    assert.deepStrictEqual(quoted.command.arguments, [uri, 'half works twice, with "quotes"']);

    // Run test: `uni test FILE --filter NAME` in the terminal panel.
    const run = lenses.find((l) => l.command.command === 'uni.runTest');
    await log.commands.get('uni.runTest')(...run.command.arguments);
    assert.deepStrictEqual(log.executedTasks.map((t) => t.execution.args), [['test', file, '--filter', 'half works']]);

    // Debug test: the file's tests built with `-g --test`, run with the filter.
    const debug = lenses.find((l) => l.command.command === 'uni.debugTest' && l.command.arguments[1] === 'half fails on purpose');
    await log.commands.get('uni.debugTest')(...debug.command.arguments);
    assert.deepStrictEqual(log.startedDebug.map((c) => [c.program, c.test]), [[file, 'half fails on purpose']]);
    process.env.UNI_HOME = path.join(storage, 'home');
    let resolved;
    try {
        resolved = await log.providers.debug.provider.resolveDebugConfigurationWithSubstitutedVariables(undefined, log.startedDebug[0]);
    } finally {
        delete process.env.UNI_HOME;
    }
    assert.deepStrictEqual(log.errors, []);
    assert.strictEqual(resolved.type, 'lldb');
    assert.strictEqual(resolved.env.UNI_TEST_FILTER, 'half fails on purpose');
    // The formatters `uni debugger` writes are written and loaded.
    assert.deepStrictEqual(resolved.initCommands, [`command script import "${path.join(storage, 'home', 'debug', 'uni_lldb.py')}"`]);
    const ran = cp.spawnSync(resolved.program, [], { env: { ...process.env, ...resolved.env }, encoding: 'utf8' });
    assert.ok(ran.stdout.includes('half fails on purpose') && !ran.stdout.includes('half works'), ran.stdout);

    // Run and Debug above main take the file as the server gives it, a URI as text.
    const example = path.join(repo, 'examples', '01_hello.uni');
    await log.commands.get('uni.run')(pathToFileURL(example).toString());
    assert.deepStrictEqual(log.executedTasks[1].execution.args, ['run', example]);
}, true);

test('without CodeLLDB or LLDB DAP, gdb through the C/C++ extension debugs with the Uni printers', async () => {
    const example = path.join(repo, 'examples', '20_calculator.uni');
    const { log, vscode, storage } = await activate({ settings: { 'uni.path': uni }, workspaceFolders: [repo], extensions: ['ms-vscode.cpptools'] });
    process.env.UNI_HOME = path.join(storage, 'home');
    let resolved;
    try {
        resolved = await log.providers.debug.provider.resolveDebugConfigurationWithSubstitutedVariables(vscode.workspace.workspaceFolders[0], { type: 'uni', request: 'launch', program: example, env: { A: '1' } });
    } finally {
        delete process.env.UNI_HOME;
    }
    assert.deepStrictEqual(log.errors, []);
    assert.strictEqual(resolved.type, 'cppdbg');
    assert.strictEqual(resolved.MIMode, 'gdb');
    assert.deepStrictEqual(resolved.environment, [{ name: 'A', value: '1' }]);
    assert.ok(resolved.setupCommands.some((c) => c.text === `source ${path.join(storage, 'home', 'debug', 'uni_gdb.py')}`), JSON.stringify(resolved.setupCommands));
    assert.ok(fs.statSync(resolved.program).isFile());

    // With no debugger extension at all, the message names them.
    const none = await activate({ settings: { 'uni.path': uni }, workspaceFolders: [repo] });
    assert.strictEqual(await none.log.providers.debug.provider.resolveDebugConfigurationWithSubstitutedVariables(undefined, { type: 'uni', request: 'launch', program: example }), undefined);
    assert.ok(none.log.errors[0].includes('CodeLLDB') && none.log.errors[0].includes('ms-vscode.cpptools'), none.log.errors[0]);
}, true);

test('test discovery and the output parser agree with real `uni test` output', () => {
    const { discoverTests, joinResults, parseTestOutput, filterMatches } = require('../lib/tests');
    const example = path.join(repo, 'examples', '19_tests.uni');
    const found = discoverTests(fs.readFileSync(example, 'utf8'));
    assert.deepStrictEqual(found.map((t) => t.name), ['clamp keeps values in range', 'parse_port accepts valid ports', 'parse_port rejects bad input']);
    assert.deepStrictEqual(found.map((t) => [t.line, t.startColumn]), [[15, 0], [21, 0], [26, 0]]);

    // Piped, `uni test FILE` prints the plain lines; they are also kept in the repository.
    const run = cp.spawnSync(uni, ['test', example], { encoding: 'utf8' });
    assert.strictEqual(run.status, 0, run.stderr);
    assert.strictEqual(run.stdout, fs.readFileSync(path.join(repo, 'examples', '19_tests.test.out'), 'utf8'));
    const parsed = parseTestOutput(run.stdout);
    assert.deepStrictEqual(parsed.results.map((r) => [r.name, r.passed]), found.map((t) => [t.name, true]));
    assert.deepStrictEqual(parsed.summary, { passed: 3, failed: 0, broken: 0 });

    // --filter keeps the tests whose name contains the text.
    const filtered = cp.spawnSync(uni, ['test', example, '--filter', 'parse_port'], { encoding: 'utf8' });
    const names = parseTestOutput(filtered.stdout).results.map((r) => r.name);
    assert.deepStrictEqual(names, found.map((t) => t.name).filter((n) => filterMatches('parse_port', n)));
    assert.strictEqual(names.length, 2);

    // Failures: a failed assert has a place, a returned error has only its message.
    const fixture = failingFixture();
    const tests = discoverTests(fs.readFileSync(fixture, 'utf8'));
    assert.deepStrictEqual(tests.map((t) => t.name), ['half works', 'half fails on purpose', 'half returns an error', 'half works twice, with "quotes"']);
    const failing = cp.spawnSync(uni, ['test', fixture], { encoding: 'utf8' });
    assert.strictEqual(failing.status, 1);
    const joined = joinResults(failing.stdout, failing.stderr);
    assert.deepStrictEqual(joined.results.map((r) => [r.name, r.passed]), tests.map((t, i) => [t.name, i === 0 || i === 3]));
    assert.deepStrictEqual(joined.summary, { passed: 2, failed: 2, broken: 0 });
    const [assertion, returned] = joined.results.filter((r) => !r.passed).map((r) => r.failure);
    assert.strictEqual(assertion.message, 'assertion failed: half(4)? == 3');
    assert.strictEqual(assertion.file, fixture);
    assert.deepStrictEqual([assertion.line, assertion.column], [13, 5]);
    assert.strictEqual(returned.message, 'odd: 3');
    assert.strictEqual(returned.file, undefined);

    // Several files: a path before each file's tests, and one total.
    const folder = cp.spawnSync(uni, ['test', path.join(repo, 'examples', '24_notes_service')], { encoding: 'utf8', cwd: repo });
    const many = parseTestOutput(folder.stdout);
    assert.ok(many.results.length >= 4 && many.results.every((r) => r.passed && r.file.endsWith('.uni')), folder.stdout);
    assert.strictEqual(many.summary.passed, many.results.length);
}, true);

test('the test explorer runs files and single tests, and reports each result', async () => {
    const fixture = failingFixture();
    const example = path.join(repo, 'examples', '19_tests.uni');
    const plain = path.join(repo, 'examples', '01_hello.uni');
    const { log, vscode } = await activate({ settings: { 'uni.path': uni }, workspaceFolders: [repo], files: [fixture, example, plain] });
    const controller = log.controllers[0];
    await controller.resolveHandler(undefined);
    assert.strictEqual(controller.items.size, 2, 'files without tests are not listed');
    const file = controller.items.get(vscode.Uri.file(fixture).toString());
    const children = [];
    file.children.forEach((c) => children.push(c));
    assert.deepStrictEqual(children.map((c) => c.range.start.line), [7, 11, 15, 19]);

    const token = { isCancellationRequested: false, onCancellationRequested: () => ({ dispose() {} }) };
    const profile = controller.profiles[0];
    const outcomes = (run) => run.events.filter((e) => e.kind !== 'started').map((e) => [e.kind, e.label]);

    // Everything: both files.
    await profile.runHandler({ include: undefined, exclude: undefined }, token);
    let run = controller.runs.pop();
    assert.ok(run.ended);
    assert.deepStrictEqual(outcomes(run).sort(), [
        ['failed', 'half fails on purpose'],
        ['failed', 'half returns an error'],
        ['passed', 'clamp keeps values in range'],
        ['passed', 'half works'],
        ['passed', 'half works twice, with "quotes"'],
        ['passed', 'parse_port accepts valid ports'],
        ['passed', 'parse_port rejects bad input'],
    ]);
    const failed = run.events.find((e) => e.kind === 'failed' && e.label === 'half fails on purpose');
    assert.ok(failed.message.message.includes('assertion failed: half(4)? == 3'));
    assert.strictEqual(failed.message.location.uri.fsPath, fixture);
    // Line 13, column 5 in the output; positions in VS Code count from 0.
    assert.deepStrictEqual([failed.message.location.range.line, failed.message.location.range.character], [12, 4]);
    assert.ok(run.output.includes('FAILED  half fails on purpose\r\n'));

    // One test: its name is the filter. "half works" is also inside another name, and only
    // the test that was asked for is reported.
    await profile.runHandler({ include: [children[0]], exclude: undefined }, token);
    run = controller.runs.pop();
    assert.deepStrictEqual(outcomes(run), [['passed', 'half works']]);
    assert.ok(run.output.includes('half works twice'), 'the filter also ran the test whose name contains it');

    await profile.runHandler({ include: [children[2]], exclude: undefined }, token);
    run = controller.runs.pop();
    assert.deepStrictEqual(outcomes(run), [['failed', 'half returns an error']]);
    assert.ok(run.events[1].message.message.includes('odd: 3'));

    // A file without the excluded test.
    await profile.runHandler({ include: [file], exclude: [children[1]] }, token);
    run = controller.runs.pop();
    assert.deepStrictEqual(outcomes(run).map((o) => o[0]), ['passed', 'failed', 'passed']);

    // A file that does not build: every test is an error, with the compiler's message.
    const broken = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'uni-vscode-test-')), 'broken.uni');
    fs.writeFileSync(broken, 'test "never runs" {\n    assert missing(1)\n}\n');
    const brokenFile = controller.createTestItem(vscode.Uri.file(broken).toString(), 'broken.uni', vscode.Uri.file(broken));
    const never = controller.createTestItem('never', 'never runs', vscode.Uri.file(broken));
    brokenFile.children.replace([never]);
    await profile.runHandler({ include: [brokenFile], exclude: undefined }, token);
    run = controller.runs.pop();
    assert.deepStrictEqual(outcomes(run), [['errored', 'never runs']]);
    assert.ok(/error\[E\d{4}\]/.test(run.events[1].message.message), run.events[1].message.message);
}, true);

test('the Coverage profile shows the lines `uni test --coverage-out` counts', async () => {
    const { parseLcov } = require('../lib/tests');
    assert.deepStrictEqual(parseLcov('TN:\nSF:a.uni\nDA:3,2\nDA:4,0\nLF:2\nLH:1\nend_of_record\n'), [{ file: 'a.uni', lines: [{ line: 3, count: 2 }, { line: 4, count: 0 }] }]);
    const gcov = cp.spawnSync('gcov', ['--version']);
    if (gcov.status !== 0) {
        console.log('        (gcov is not installed: the run itself is not checked)');
        return;
    }
    const example = path.join(repo, 'examples', '19_tests.uni');
    const { log } = await activate({ settings: { 'uni.path': uni }, workspaceFolders: [repo], files: [example] });
    const controller = log.controllers[0];
    await controller.resolveHandler(undefined);
    const profile = controller.profiles.find((p) => p.kind === 3);
    assert.ok(profile && profile.loadDetailedCoverage, 'a Coverage profile');
    const token = { isCancellationRequested: false, onCancellationRequested: () => ({ dispose() {} }) };
    await profile.runHandler({ include: undefined, exclude: undefined }, token);
    const run = controller.runs.pop();
    const file = run.coverage.find((c) => c.uri.fsPath === example);
    assert.ok(file, JSON.stringify(run.coverage.map((c) => c.uri.fsPath)) + run.output);
    assert.ok(file.statementCoverage.covered > 0 && file.statementCoverage.covered <= file.statementCoverage.total, JSON.stringify(file.statementCoverage));
    const lines = await profile.loadDetailedCoverage(run, file);
    assert.strictEqual(lines.length, file.statementCoverage.total);
    assert.ok(lines.some((l) => l.executed > 0));
}, true);

test('run, test, explain and debug call `uni` as the command line expects', async () => {
    const example = path.join(repo, 'examples', '20_calculator.uni');
    const { log, vscode, storage } = await activate({ settings: { 'uni.path': uni }, workspaceFolders: [repo], extensions: ['vadimcn.vscode-lldb'] });
    vscode.window.activeTextEditor = { document: { languageId: 'uni', isDirty: false, uri: vscode.Uri.file(example) } };

    await log.commands.get('uni.run')();
    await log.commands.get('uni.test')();
    assert.deepStrictEqual(log.executedTasks.map((t) => [t.execution.process, t.execution.args]), [[uni, ['run', example]], [uni, ['test', example]]]);
    assert.strictEqual(log.executedTasks[0].execution.options.cwd, repo);

    // Explain: the document's text is what `uni explain CODE` prints.
    const content = await log.providers.content.provider.provideTextDocumentContent(vscode.Uri.parse('uni-explain:E0202.md'));
    assert.strictEqual(content, cp.spawnSync(uni, ['explain', 'E0202'], { encoding: 'utf8' }).stdout);
    assert.ok(content.startsWith('E0202: '));
    const unknown = await log.providers.content.provider.provideTextDocumentContent(vscode.Uri.parse('uni-explain:E9999.md'));
    assert.ok(unknown.includes('E9999'), unknown);

    // Debug: `uni build -g` makes the program, and the configuration is the debugger's own.
    await log.commands.get('uni.debug')();
    assert.deepStrictEqual(log.startedDebug.map((c) => [c.type, c.program]), [['uni', example]]);
    const resolved = await log.providers.debug.provider.resolveDebugConfigurationWithSubstitutedVariables(vscode.workspace.workspaceFolders[0], { ...log.startedDebug[0], env: { A: '1' } });
    assert.deepStrictEqual(log.errors, []);
    assert.strictEqual(resolved.type, 'lldb', 'lldb-dap is not installed here, CodeLLDB is');
    assert.strictEqual(resolved.request, 'launch');
    assert.ok(resolved.program.startsWith(storage) && fs.statSync(resolved.program).isFile(), resolved.program);
    assert.deepStrictEqual(resolved.env, { A: '1' });
    assert.ok(cp.spawnSync(resolved.program, [], { input: '', encoding: 'utf8' }).status !== null, 'the built program runs');
}, true);

(async () => {
    let failed = 0;
    let skipped = 0;
    for (const t of tests) {
        if (t.needsUni && !uni) {
            skipped += 1;
            console.log(`skipped ${t.name} (no uni; set UNI to the executable)`);
            continue;
        }
        if (t.needsPath && !fs.existsSync(t.needsPath)) {
            skipped += 1;
            console.log(`skipped ${t.name} (run \`npm install\` in editors/textmate first)`);
            continue;
        }
        try {
            await t.fn();
            console.log(`ok      ${t.name}`);
        } catch (e) {
            failed += 1;
            console.log(`FAILED  ${t.name}`);
            console.log(String(e && e.stack ? e.stack : e).replace(/^/gm, '        '));
        }
    }
    console.log(`${tests.length - failed - skipped} passed, ${failed} failed${skipped ? `, ${skipped} skipped` : ''}`);
    process.exit(failed > 0 ? 1 : 0);
})();
