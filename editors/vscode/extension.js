// The Uni extension for VS Code: starts `uni lsp`, and adds commands to run, test, debug and
// explain, tasks, and the test explorer. Plain CommonJS; there is no build step.
'use strict';

const vscode = require('vscode');
const cp = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { LanguageClient } = require('vscode-languageclient/node');
const { discoverTests, joinResults, parseLcov } = require('./lib/tests');

const EXPLAIN_SCHEME = 'uni-explain';
const ERROR_CODE = /^E\d{4}$/;
// The debugger extensions a `uni` launch configuration can hand over to, in the order they are
// tried: CodeLLDB, LLDB DAP, then the C/C++ extension's gdb.
const DEBUG_EXTENSIONS = { lldb: 'vadimcn.vscode-lldb', 'lldb-dap': 'llvm-vs-code-extensions.lldb-dap', cppdbg: 'ms-vscode.cpptools' };

let client;
let clientChannel;
let output;
let statusItem;
let extensionContext;
let warnedMissing = false;

// ---------------------------------------------------------------------------------------
// The `uni` executable

function configuredPath() {
    const value = vscode.workspace.getConfiguration('uni').get('path');
    return typeof value === 'string' && value.trim() !== '' ? value.trim() : 'uni';
}

// The full path of the configured executable, or undefined when there is none. A bare name
// is looked up on PATH; `~` and `${workspaceFolder}` are filled in.
function findUni() {
    let wanted = configuredPath();
    const folder = vscode.workspace.workspaceFolders && vscode.workspace.workspaceFolders[0];
    if (folder) wanted = wanted.replace(/\$\{workspaceFolder\}/g, folder.uri.fsPath);
    if (wanted === '~' || wanted.startsWith('~/') || wanted.startsWith('~\\')) wanted = path.join(os.homedir(), wanted.slice(1));

    const suffixes = process.platform === 'win32' ? ['', ...(process.env.PATHEXT || '.EXE;.CMD;.BAT').split(';')] : [''];
    const isFile = (p) => {
        try {
            return fs.statSync(p).isFile();
        } catch (_) {
            return false;
        }
    };
    const tryPath = (p) => suffixes.map((s) => p + s).find(isFile);

    if (path.isAbsolute(wanted) || wanted.includes('/') || wanted.includes('\\')) {
        return tryPath(folder && !path.isAbsolute(wanted) ? path.resolve(folder.uri.fsPath, wanted) : path.resolve(wanted));
    }
    for (const dir of (process.env.PATH || '').split(path.delimiter)) {
        if (dir === '') continue;
        const found = tryPath(path.join(dir, wanted));
        if (found) return found;
    }
    return undefined;
}

function missingMessage() {
    return `Cannot find the Uni compiler: "${configuredPath()}" is not a program on PATH or a file. ` +
        'Install Uni, or set the "uni.path" setting to the full path of the `uni` executable.';
}

// The executable, or undefined after telling the user what to do about it.
function requireUni() {
    const found = findUni();
    if (!found) showMissing(true);
    return found;
}

function showMissing(always) {
    setStatus(undefined);
    if (warnedMissing && !always) return;
    warnedMissing = true;
    vscode.window.showErrorMessage(missingMessage(), 'Open Settings').then((choice) => {
        if (choice === 'Open Settings') vscode.commands.executeCommand('workbench.action.openSettings', 'uni.path');
    });
}

function setStatus(uni, problem) {
    if (!statusItem) return;
    if (!uni) {
        statusItem.text = 'uni: not found';
        statusItem.detail = 'Set "uni.path" to the uni executable';
        statusItem.severity = vscode.LanguageStatusSeverity.Error;
        statusItem.command = { title: 'Open Settings', command: 'workbench.action.openSettings', arguments: ['uni.path'] };
        return;
    }
    statusItem.command = { title: 'Restart', command: 'uni.restartServer' };
    if (problem) {
        statusItem.text = 'uni: server stopped';
        statusItem.detail = problem;
        statusItem.severity = vscode.LanguageStatusSeverity.Error;
        return;
    }
    statusItem.text = 'uni';
    statusItem.detail = uni;
    statusItem.severity = vscode.LanguageStatusSeverity.Information;
    cp.execFile(uni, ['--version'], { timeout: 10000 }, (error, stdout) => {
        if (!error && stdout.trim() !== '' && statusItem) statusItem.text = stdout.trim();
    });
}

// Runs `uni` with arguments and gathers what it prints. Never rejects.
function runUni(uni, args, options = {}) {
    return new Promise((resolve) => {
        let stdout = '';
        let stderr = '';
        let child;
        try {
            child = cp.spawn(uni, args, { cwd: options.cwd, env: { ...process.env, NO_COLOR: '1' }, stdio: ['ignore', 'pipe', 'pipe'] });
        } catch (e) {
            resolve({ code: -1, stdout, stderr: String(e && e.message ? e.message : e) });
            return;
        }
        child.stdout.setEncoding('utf8');
        child.stderr.setEncoding('utf8');
        child.stdout.on('data', (d) => (stdout += d));
        child.stderr.on('data', (d) => (stderr += d));
        child.on('error', (e) => resolve({ code: -1, stdout, stderr: stderr + e.message }));
        child.on('close', (code, signal) => resolve({ code: code === null ? -1 : code, signal, stdout, stderr }));
        if (options.token) options.token.onCancellationRequested(() => child.kill());
    });
}

// ---------------------------------------------------------------------------------------
// The language server

async function startClient() {
    const uni = findUni();
    if (!uni) {
        showMissing(false);
        return;
    }
    warnedMissing = false;
    setStatus(uni);

    const serverOptions = { command: uni, args: ['lsp'] };
    const clientOptions = {
        documentSelector: [
            { scheme: 'file', language: 'uni' },
            { scheme: 'untitled', language: 'uni' },
        ],
        synchronize: {
            fileEvents: [vscode.workspace.createFileSystemWatcher('**/*.uni'), vscode.workspace.createFileSystemWatcher('**/uni.toml')],
        },
        outputChannel: clientChannel,
        middleware: {
            // The server puts Run and Debug above `fn main` and each test; `uni.codeLens` hides them.
            provideCodeLenses: (document, token, next) => (vscode.workspace.getConfiguration('uni', document.uri).get('codeLens') === false ? [] : next(document, token)),
        },
    };
    // The id `uni` makes the client read the `uni.trace.server` setting.
    const started = new LanguageClient('uni', 'Uni Language Server', serverOptions, clientOptions);
    client = started;
    try {
        await started.start();
    } catch (e) {
        if (client === started) client = undefined;
        const reason = e && e.message ? e.message : String(e);
        setStatus(uni, reason);
        vscode.window.showErrorMessage(`The Uni language server (\`${uni} lsp\`) did not start: ${reason}. Check the "uni.path" setting.`, 'Show Output').then((choice) => {
            if (choice === 'Show Output') clientChannel.show();
        });
    }
}

async function stopClient() {
    const running = client;
    client = undefined;
    if (!running) return;
    try {
        await running.stop();
    } catch (_) {
        // A server that already died has nothing to stop.
    }
}

async function restartClient() {
    await stopClient();
    await startClient();
}

// ---------------------------------------------------------------------------------------
// Run, test and tasks

function activeUniDocument() {
    const editor = vscode.window.activeTextEditor;
    if (!editor || editor.document.languageId !== 'uni') {
        vscode.window.showInformationMessage('Open a Uni file first.');
        return undefined;
    }
    return editor.document;
}

// The document a command is about: the one it names (a Uri, or a URI as text from a code lens
// of the language server), else the active editor's.
async function documentFor(uri) {
    if (typeof uri === 'string' && uri !== '') uri = vscode.Uri.parse(uri);
    if (uri instanceof vscode.Uri) return vscode.workspace.openTextDocument(uri);
    return activeUniDocument();
}

function folderOf(uri) {
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    return folder ? folder.uri.fsPath : path.dirname(uri.fsPath);
}

// A task that runs `uni COMMAND ARGS` in the terminal panel, with errors sent to Problems.
function uniTask(uni, definition, scope, name, cwd) {
    const args = [definition.command, ...(definition.args || [])];
    const execution = new vscode.ProcessExecution(uni, args, { cwd, env: { NO_COLOR: '1' } });
    const task = new vscode.Task(definition, scope, name, 'uni', execution, '$uni');
    if (definition.command === 'build' || definition.command === 'check') task.group = vscode.TaskGroup.Build;
    if (definition.command === 'test') task.group = vscode.TaskGroup.Test;
    return task;
}

async function runInTerminal(command, uri, testName) {
    const document = await documentFor(uri);
    if (!document) return;
    const uni = requireUni();
    if (!uni) return;
    if (document.isDirty && !(await document.save())) return;
    const file = document.uri.fsPath;
    const folder = vscode.workspace.getWorkspaceFolder(document.uri);
    // One test: `--filter` keeps every test whose name contains the text.
    const one = typeof testName === 'string';
    const args = one ? [file, '--filter', testName] : [file];
    const name = one ? `test "${testName}"` : `${command} ${path.basename(file)}`;
    const task = uniTask(uni, { type: 'uni', command, args }, folder || vscode.TaskScope.Workspace, name, folderOf(document.uri));
    task.presentationOptions = { reveal: vscode.TaskRevealKind.Always, panel: vscode.TaskPanelKind.Dedicated, clear: true, focus: command === 'run' };
    await vscode.tasks.executeTask(task);
}

// Tasks offered under "Run Task": they work on the open file. A task of type `uni` written in
// tasks.json runs `uni` with the command and arguments it gives.
const DEFAULT_TASKS = [
    { name: 'build debug', definition: { type: 'uni', command: 'build', args: ['-g', '-o', '${fileDirname}/${fileBasenameNoExtension}', '${file}'] } },
    { name: 'build release', definition: { type: 'uni', command: 'build', args: ['--release', '-o', '${fileDirname}/${fileBasenameNoExtension}', '${file}'] } },
    { name: 'check', definition: { type: 'uni', command: 'check', args: [] } },
    { name: 'Run tests', definition: { type: 'uni', command: 'test', args: ['.'] } },
    { name: 'Run tests with coverage', definition: { type: 'uni', command: 'test', args: ['--coverage', '.'] } },
];

const taskProvider = {
    provideTasks() {
        const uni = findUni();
        if (!uni) return [];
        const folders = vscode.workspace.workspaceFolders || [];
        if (folders.length === 0) return [];
        const tasks = [];
        for (const folder of folders) {
            for (const t of DEFAULT_TASKS) tasks.push(uniTask(uni, t.definition, folder, t.name, folder.uri.fsPath));
        }
        return tasks;
    },
    resolveTask(task) {
        const definition = task.definition;
        if (!definition || definition.type !== 'uni' || typeof definition.command !== 'string') return undefined;
        const uni = findUni() || configuredPath();
        const scope = task.scope === undefined ? vscode.TaskScope.Workspace : task.scope;
        const cwd = scope && scope.uri ? scope.uri.fsPath : undefined;
        return uniTask(uni, definition, scope, task.name, cwd);
    },
};

// ---------------------------------------------------------------------------------------
// Debugging: build with `uni build -g`, then hand over to lldb-dap or CodeLLDB

// The debugger extension to hand over to: the one asked for if it is installed, else the
// first installed of CodeLLDB, LLDB DAP and the C/C++ extension (with gdb).
function debugAdapter(wanted) {
    const first = wanted || vscode.workspace.getConfiguration('uni').get('debug.adapter') || 'lldb';
    if (vscode.extensions.getExtension(DEBUG_EXTENSIONS[first])) return first;
    if (wanted) return undefined;
    return Object.keys(DEBUG_EXTENSIONS).find((a) => vscode.extensions.getExtension(DEBUG_EXTENSIONS[a]));
}

// The scripts `uni debugger` writes, which show strings, lists, maps, optionals and the
// variables of async functions as values. Written on first use if they are missing.
async function debuggerScripts(uni) {
    const home = process.env.UNI_HOME || path.join(os.homedir(), '.uni');
    const scripts = { lldb: path.join(home, 'debug', 'uni_lldb.py'), gdb: path.join(home, 'debug', 'uni_gdb.py') };
    if (!fs.existsSync(scripts.lldb) || !fs.existsSync(scripts.gdb)) await runUni(uni, ['debugger']);
    return { lldb: fs.existsSync(scripts.lldb) ? scripts.lldb : undefined, gdb: fs.existsSync(scripts.gdb) ? scripts.gdb : undefined };
}

// The launch configuration for the debugger extension, for a program built with `-g`. Its
// `#line` directives name each `.uni` file by its full path (the standard library's copies
// are in ~/.uni/debug), so breakpoints set in the editor need no source map.
function adapterConfig(adapter, exe, config, cwd, scripts) {
    const env = config.env || {};
    const base = { name: config.name || `Uni: ${path.basename(exe)}`, request: 'launch', program: exe, args: config.args || [], cwd };
    if (adapter === 'cppdbg') {
        const setupCommands = [{ description: 'Pretty printing', text: '-enable-pretty-printing', ignoreFailures: true }];
        if (scripts.gdb) setupCommands.push({ description: 'Uni values', text: `source ${scripts.gdb}`, ignoreFailures: true });
        return {
            ...base,
            type: 'cppdbg',
            MIMode: 'gdb',
            environment: Object.keys(env).map((k) => ({ name: k, value: env[k] })),
            stopAtEntry: config.stopOnEntry === true,
            setupCommands,
        };
    }
    const resolved = {
        ...base,
        type: adapter,
        // lldb-dap takes NAME=value strings; CodeLLDB takes an object.
        env: adapter === 'lldb-dap' ? Object.keys(env).map((k) => `${k}=${env[k]}`) : env,
        stopOnEntry: config.stopOnEntry === true,
    };
    if (scripts.lldb) resolved.initCommands = [`command script import "${scripts.lldb}"`];
    return resolved;
}

const debugProvider = {
    // A launch configuration of type `uni` names a source file, and with `test` the name of one
    // of its tests. This builds it and returns the configuration for the real debugger.
    async resolveDebugConfigurationWithSubstitutedVariables(folder, config) {
        let program = config.program;
        if (!program) {
            const document = activeUniDocument();
            if (!document) return undefined;
            program = document.uri.fsPath;
        }
        const uni = requireUni();
        if (!uni) return undefined;
        const adapter = debugAdapter(config.adapter);
        if (!adapter) {
            const choice = await vscode.window.showErrorMessage(
                'Debugging Uni needs CodeLLDB (vadimcn.vscode-lldb), LLDB DAP (llvm-vs-code-extensions.lldb-dap) or the C/C++ extension (ms-vscode.cpptools) with gdb.',
                'Find CodeLLDB'
            );
            if (choice) vscode.commands.executeCommand('workbench.extensions.search', DEBUG_EXTENSIONS.lldb);
            return undefined;
        }

        await vscode.workspace.saveAll(false);
        const cwd = config.cwd || (folder ? folder.uri.fsPath : path.dirname(program));
        const outDir = path.join(extensionContext.globalStorageUri.fsPath, 'debug');
        fs.mkdirSync(outDir, { recursive: true });
        const test = typeof config.test === 'string' ? config.test : undefined;
        const stem = (path.basename(program).replace(/\.uni$/, '') || 'program') + (test !== undefined ? '.test' : '');
        const exe = path.join(outDir, stem + (process.platform === 'win32' ? '.exe' : ''));
        const args = ['build', '-g', ...(test !== undefined ? ['--test'] : []), '-o', exe, program];
        const built = await vscode.window.withProgress({ location: vscode.ProgressLocation.Window, title: `uni ${args.join(' ')}` }, () => runUni(uni, args, { cwd }));
        if (built.code !== 0) {
            output.appendLine(`$ uni ${args.join(' ')}`);
            output.append(built.stdout + built.stderr);
            output.show(true);
            vscode.window.showErrorMessage('uni build -g failed; see the Uni output.');
            return undefined;
        }
        // The test program runs the tests whose name contains UNI_TEST_FILTER.
        const env = test !== undefined ? { ...(config.env || {}), UNI_TEST_FILTER: test } : config.env;
        return adapterConfig(adapter, exe, { ...config, env }, cwd, await debuggerScripts(uni));
    },
};

async function debugFile(uri, testName) {
    const document = await documentFor(uri);
    if (!document) return;
    const folder = vscode.workspace.getWorkspaceFolder(document.uri);
    const one = typeof testName === 'string';
    const config = {
        type: 'uni',
        request: 'launch',
        name: one ? `Uni: test "${testName}"` : `Uni: ${path.basename(document.uri.fsPath)}`,
        program: document.uri.fsPath,
        cwd: folderOf(document.uri),
    };
    if (one) config.test = testName;
    await vscode.debug.startDebugging(folder, config);
}

// ---------------------------------------------------------------------------------------
// Explain an error code

function diagnosticCode(diagnostic) {
    const code = diagnostic.code && typeof diagnostic.code === 'object' ? diagnostic.code.value : diagnostic.code;
    return typeof code === 'string' && ERROR_CODE.test(code) ? code : undefined;
}

// The code written under the cursor, or of an error the cursor is on.
function codeAtCursor() {
    const editor = vscode.window.activeTextEditor;
    if (!editor) return undefined;
    const position = editor.selection.active;
    const word = editor.document.getWordRangeAtPosition(position, /E\d{4}/);
    if (word) return editor.document.getText(word);
    for (const diagnostic of vscode.languages.getDiagnostics(editor.document.uri)) {
        if (diagnostic.range.contains(position) && diagnosticCode(diagnostic)) return diagnosticCode(diagnostic);
    }
    return undefined;
}

async function explain(given) {
    const uni = requireUni();
    if (!uni) return;
    let code = typeof given === 'string' ? given : codeAtCursor();
    if (!code) {
        // `uni explain` with no code lists them all, as `E0101  a type mismatch`.
        const listed = await runUni(uni, ['explain']);
        const items = listed.stdout
            .split('\n')
            .map((line) => /^(E\d{4})\s+(.*)$/.exec(line))
            .filter(Boolean)
            .map((m) => ({ label: m[1], description: m[2] }));
        if (items.length > 0) {
            const picked = await vscode.window.showQuickPick(items, { placeHolder: 'The error code to explain', matchOnDescription: true });
            code = picked && picked.label;
        } else {
            code = await vscode.window.showInputBox({
                prompt: 'The error code to explain',
                placeHolder: 'E0301',
                validateInput: (text) => (ERROR_CODE.test(text.trim().toUpperCase()) ? undefined : 'A code is E and four digits, such as E0301'),
            });
        }
    }
    if (!code) return;
    code = code.trim().toUpperCase();
    const uri = vscode.Uri.parse(`${EXPLAIN_SCHEME}:${code}.md`);
    const document = await vscode.workspace.openTextDocument(uri);
    await vscode.window.showTextDocument(document, { preview: true, viewColumn: vscode.ViewColumn.Beside, preserveFocus: true });
}

// The text of `uni explain CODE`, as a read-only document.
const explainProvider = {
    async provideTextDocumentContent(uri) {
        const code = uri.path.replace(/\.md$/, '');
        const uni = findUni();
        if (!uni) return missingMessage();
        const result = await runUni(uni, ['explain', code]);
        return result.code === 0 ? result.stdout : (result.stderr || result.stdout).trim() + '\n';
    },
};

// "Explain E0301" beside the quick fixes of an error.
const explainActions = {
    provideCodeActions(document, range, context) {
        const actions = [];
        const seen = new Set();
        for (const diagnostic of context.diagnostics) {
            const code = diagnosticCode(diagnostic);
            if (!code || seen.has(code)) continue;
            seen.add(code);
            const action = new vscode.CodeAction(`Explain ${code}`, vscode.CodeActionKind.QuickFix);
            action.command = { title: `Explain ${code}`, command: 'uni.explain', arguments: [code] };
            action.diagnostics = [diagnostic];
            actions.push(action);
        }
        return actions;
    },
};

// ---------------------------------------------------------------------------------------
// Safe fixes: the quick fixes the server marks as preferred, which is what `uni fix` applies

async function safeFixEdits(document) {
    const whole = new vscode.Range(0, 0, document.lineCount, 0);
    const actions = (await vscode.commands.executeCommand('vscode.executeCodeActionProvider', document.uri, whole, vscode.CodeActionKind.QuickFix.value)) || [];
    const edits = [];
    for (const action of actions) {
        if (!action.isPreferred || !action.edit) continue;
        for (const [uri, changes] of action.edit.entries()) {
            if (uri.toString() === document.uri.toString()) edits.push(...changes);
        }
    }
    // One fix can be offered for several errors, and two fixes can touch the same text:
    // keep the first of any that overlap. The rest are offered again after the save.
    edits.sort((a, b) => a.range.start.compareTo(b.range.start) || a.range.end.compareTo(b.range.end));
    const kept = [];
    for (const edit of edits) {
        const last = kept[kept.length - 1];
        if (last && (edit.range.start.isBefore(last.range.end) || (edit.range.isEqual(last.range) && edit.newText === last.newText))) continue;
        kept.push(edit);
    }
    return kept;
}

async function applySafeFixes() {
    const document = activeUniDocument();
    if (!document) return;
    const edits = await safeFixEdits(document);
    if (edits.length === 0) {
        vscode.window.setStatusBarMessage('Uni: no safe fixes to apply', 3000);
        return;
    }
    const change = new vscode.WorkspaceEdit();
    change.set(document.uri, edits);
    await vscode.workspace.applyEdit(change);
}

// ---------------------------------------------------------------------------------------
// The test explorer: `test "name" { }` blocks, run with `uni test`

function setUpTests(context) {
    const controller = vscode.tests.createTestController('uni', 'Uni');
    context.subscriptions.push(controller);

    const fileItem = (uri) => {
        const existing = controller.items.get(uri.toString());
        if (existing) return existing;
        const item = controller.createTestItem(uri.toString(), vscode.workspace.asRelativePath(uri), uri);
        controller.items.add(item);
        return item;
    };

    // Reads the tests of a file from its text. A file without tests is not listed.
    const update = (uri, text) => {
        const tests = discoverTests(text);
        if (tests.length === 0) {
            controller.items.delete(uri.toString());
            return;
        }
        const file = fileItem(uri);
        file.children.replace(
            tests.map((t, index) => {
                const item = controller.createTestItem(`${uri.toString()}#${index}:${t.name}`, t.name, uri);
                item.range = new vscode.Range(t.line, t.startColumn, t.line, t.endColumn);
                return item;
            })
        );
    };

    const updateFromDisk = async (uri) => {
        const open = vscode.workspace.textDocuments.find((d) => d.uri.toString() === uri.toString());
        if (open) {
            update(uri, open.getText());
            return;
        }
        try {
            update(uri, Buffer.from(await vscode.workspace.fs.readFile(uri)).toString('utf8'));
        } catch (_) {
            controller.items.delete(uri.toString());
        }
    };

    const discoverAll = async () => {
        const files = await vscode.workspace.findFiles('**/*.uni', '**/{node_modules,.git,target}/**');
        await Promise.all(files.map(updateFromDisk));
    };

    const isUniFile = (document) => document.languageId === 'uni' && document.uri.scheme === 'file';
    controller.resolveHandler = async (item) => {
        if (!item) await discoverAll();
    };
    controller.refreshHandler = discoverAll;

    const watcher = vscode.workspace.createFileSystemWatcher('**/*.uni');
    context.subscriptions.push(
        watcher,
        watcher.onDidCreate(updateFromDisk),
        watcher.onDidChange(updateFromDisk),
        watcher.onDidDelete((uri) => controller.items.delete(uri.toString())),
        vscode.workspace.onDidOpenTextDocument((d) => isUniFile(d) && update(d.uri, d.getText())),
        vscode.workspace.onDidChangeTextDocument((e) => isUniFile(e.document) && update(e.document.uri, e.document.getText()))
    );
    for (const document of vscode.workspace.textDocuments) {
        if (isUniFile(document)) update(document.uri, document.getText());
    }

    const runHandler = async (request, token, coverage) => {
        const run = controller.createTestRun(request);
        const excluded = new Set((request.exclude || []).map((item) => item.id));

        // The tests to run, grouped by file. `whole` says the file itself was asked for.
        const byFile = new Map();
        const add = (file, test, whole) => {
            if (!byFile.has(file.id)) byFile.set(file.id, { file, tests: [], whole: false });
            const entry = byFile.get(file.id);
            if (whole) entry.whole = true;
            if (test && !excluded.has(test.id) && !entry.tests.includes(test)) entry.tests.push(test);
        };
        const addFile = (file) => {
            if (excluded.has(file.id)) return;
            add(file, undefined, true);
            file.children.forEach((test) => add(file, test, true));
        };
        if (request.include) {
            for (const item of request.include) {
                if (item.parent) add(item.parent, item, false);
                else addFile(item);
            }
        } else {
            controller.items.forEach(addFile);
        }

        const uni = requireUni();
        try {
            for (const { file, tests } of byFile.values()) {
                if (token.isCancellationRequested) break;
                if (tests.length === 0) continue;
                if (!uni) {
                    tests.forEach((test) => run.errored(test, new vscode.TestMessage(missingMessage())));
                    continue;
                }
                await runFile(run, uni, file, tests, token, coverage);
            }
        } finally {
            run.end();
        }
    };

    // One file: `uni test FILE`, or `uni test FILE --filter NAME` for a single test. The
    // filter keeps every test whose name contains NAME, so more than one may run.
    const runFile = async (run, uni, file, tests, token, coverage) => {
        const document = vscode.workspace.textDocuments.find((d) => d.uri.toString() === file.uri.toString());
        if (document && document.isDirty) await document.save();

        const args = ['test', file.uri.fsPath];
        if (tests.length === 1) args.push('--filter', tests[0].label);
        // With coverage: `uni test --coverage-out FILE` writes the line counts as lcov.
        const lcov = coverage ? path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'uni-coverage-')), 'lcov.info') : undefined;
        if (lcov) args.push('--coverage-out', lcov);
        tests.forEach((test) => run.started(test));
        const started = Date.now();
        const cwd = folderOf(file.uri);
        const result = await runUni(uni, args, { cwd, token });
        if (lcov) addCoverage(run, lcov, cwd);
        const elapsed = Date.now() - started;
        const text = result.stdout + result.stderr;
        if (text !== '') run.appendOutput(text.replace(/\r?\n/g, '\r\n'));
        if (token.isCancellationRequested) {
            tests.forEach((test) => run.skipped(test));
            return;
        }

        const { results } = joinResults(result.stdout, result.stderr);
        if (results.length === 0 && result.code !== 0) {
            // The file did not build, or `uni` could not be run.
            const message = new vscode.TestMessage((result.stderr || result.stdout).trim() || `uni test exited with status ${result.code}`);
            tests.forEach((test) => run.errored(test, message));
            return;
        }
        // Results come in the order of the file; two tests may share a name.
        const byName = new Map();
        for (const r of results) {
            if (!byName.has(r.name)) byName.set(r.name, []);
            byName.get(r.name).push(r);
        }
        const all = [];
        file.children.forEach((test) => all.push(test));
        const outcome = new Map();
        for (const test of all) {
            const queue = byName.get(test.label);
            if (queue && queue.length > 0) outcome.set(test.id, queue.shift());
        }
        const each = results.length > 0 ? elapsed / results.length : undefined;
        for (const test of tests) {
            const r = outcome.get(test.id);
            if (!r) {
                run.skipped(test);
            } else if (r.passed) {
                run.passed(test, each);
            } else {
                run.failed(test, failureMessage(r.failure, test, cwd), each);
            }
        }
    };

    const failureMessage = (failure, test, cwd) => {
        const message = new vscode.TestMessage(failure && failure.text ? failure.text : 'The test failed.');
        if (failure && failure.file !== undefined) {
            const uri = vscode.Uri.file(path.resolve(cwd, failure.file));
            message.location = new vscode.Location(uri, new vscode.Position(Math.max(failure.line - 1, 0), Math.max(failure.column - 1, 0)));
        } else if (test.range) {
            message.location = new vscode.Location(test.uri, test.range);
        }
        return message;
    };

    // Debugging a test builds the file's test program with `-g` and stops at breakpoints in it;
    // a file asked for as a whole runs all of its tests.
    const debugHandler = async (request) => {
        const items = request.include || [];
        const first = items[0];
        if (!first) {
            vscode.window.showInformationMessage('Choose a test or a file to debug.');
            return;
        }
        await debugFile(first.uri, first.parent ? first.label : '');
    };

    // Line coverage, shown by VS Code 1.88 and later, from the lcov file `uni test` writes.
    const addCoverage = (run, lcov, cwd) => {
        let text;
        try {
            text = fs.readFileSync(lcov, 'utf8');
            fs.rmSync(path.dirname(lcov), { recursive: true, force: true });
        } catch (_) {
            return;
        }
        for (const f of parseLcov(text)) {
            const uri = vscode.Uri.file(path.resolve(cwd, f.file));
            const details = f.lines.map((l) => new vscode.StatementCoverage(l.count, new vscode.Position(l.line - 1, 0)));
            const covered = new vscode.FileCoverage(uri, new vscode.TestCoverageCount(f.lines.filter((l) => l.count > 0).length, f.lines.length));
            coverageDetails.set(covered, details);
            run.addCoverage(covered);
        }
    };
    const coverageDetails = new WeakMap();

    context.subscriptions.push(controller.createRunProfile('Run', vscode.TestRunProfileKind.Run, runHandler, true));
    if (vscode.TestRunProfileKind.Coverage && vscode.FileCoverage) {
        const profile = controller.createRunProfile('Coverage', vscode.TestRunProfileKind.Coverage, (request, token) => runHandler(request, token, true), true);
        profile.loadDetailedCoverage = async (_run, covered) => coverageDetails.get(covered) || [];
        context.subscriptions.push(profile);
    }
    context.subscriptions.push(controller.createRunProfile('Debug', vscode.TestRunProfileKind.Debug, debugHandler, true));
    return controller;
}

// ---------------------------------------------------------------------------------------

function activate(context) {
    extensionContext = context;
    output = vscode.window.createOutputChannel('Uni');
    clientChannel = vscode.window.createOutputChannel('Uni Language Server');
    statusItem = vscode.languages.createLanguageStatusItem('uni.status', { language: 'uni' });
    statusItem.name = 'Uni';
    const selector = { language: 'uni' };

    context.subscriptions.push(
        output,
        clientChannel,
        statusItem,
        vscode.commands.registerCommand('uni.run', (uri) => runInTerminal('run', uri)),
        vscode.commands.registerCommand('uni.test', (uri) => runInTerminal('test', uri)),
        vscode.commands.registerCommand('uni.debug', (uri) => debugFile(uri)),
        // The language server's code lenses above each test give its file and its name.
        vscode.commands.registerCommand('uni.runTest', (uri, name) => runInTerminal('test', uri, name)),
        vscode.commands.registerCommand('uni.debugTest', (uri, name) => debugFile(uri, name)),
        vscode.commands.registerCommand('uni.explain', explain),
        vscode.commands.registerCommand('uni.applySafeFixes', applySafeFixes),
        vscode.commands.registerCommand('uni.restartServer', restartClient),
        vscode.workspace.registerTextDocumentContentProvider(EXPLAIN_SCHEME, explainProvider),
        vscode.languages.registerCodeActionsProvider(selector, explainActions, { providedCodeActionKinds: [vscode.CodeActionKind.QuickFix] }),
        vscode.tasks.registerTaskProvider('uni', taskProvider),
        vscode.debug.registerDebugConfigurationProvider('uni', debugProvider),
        vscode.workspace.onWillSaveTextDocument((event) => {
            const document = event.document;
            if (document.languageId !== 'uni' || event.reason !== vscode.TextDocumentSaveReason.Manual) return;
            if (!vscode.workspace.getConfiguration('uni', document.uri).get('fixOnSave')) return;
            event.waitUntil(safeFixEdits(document));
        }),
        vscode.workspace.onDidChangeConfiguration((event) => {
            if (event.affectsConfiguration('uni.path')) restartClient();
        }),
        { dispose: () => void stopClient() }
    );
    setUpTests(context);

    // The server starts in the background: a missing executable must not fail activation.
    const ready = startClient();
    return { ready };
}

function deactivate() {
    return stopClient();
}

module.exports = { activate, deactivate };
