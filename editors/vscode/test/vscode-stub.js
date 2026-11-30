// A small stand-in for the `vscode` module, enough to load extension.js in plain Node and
// see what it registers. Only names the real API has are defined, so a misspelled call in
// the extension fails here too.
'use strict';

const path = require('path');
const fs = require('fs');

function create(options = {}) {
    const settings = Object.assign({ 'uni.path': 'uni', 'uni.codeLens': true, 'uni.fixOnSave': false, 'uni.debug.adapter': 'lldb-dap' }, options.settings);
    const log = { commands: new Map(), errors: [], infos: [], providers: {}, executedTasks: [], startedDebug: [], controllers: [], executed: [] };
    const disposable = () => ({ dispose() {} });
    const event = () => () => disposable();

    class Position {
        constructor(line, character) {
            this.line = line;
            this.character = character;
        }
        compareTo(o) {
            return this.line - o.line || this.character - o.character;
        }
        isBefore(o) {
            return this.compareTo(o) < 0;
        }
    }
    class Range {
        constructor(a, b, c, d) {
            this.start = a instanceof Position ? a : new Position(a, b);
            this.end = a instanceof Position ? b : new Position(c, d);
        }
        contains(p) {
            return this.start.compareTo(p) <= 0 && this.end.compareTo(p) >= 0;
        }
        isEqual(o) {
            return this.start.compareTo(o.start) === 0 && this.end.compareTo(o.end) === 0;
        }
    }
    class Location {
        constructor(uri, range) {
            this.uri = uri;
            this.range = range;
        }
    }
    class Uri {
        constructor(scheme, p) {
            this.scheme = scheme;
            this.path = p;
            this.fsPath = p;
        }
        static file(p) {
            return new Uri('file', p);
        }
        static parse(text) {
            const i = text.indexOf(':');
            return new Uri(text.slice(0, i), text.slice(i + 1).replace(/^\/\//, ''));
        }
        toString() {
            return this.scheme === 'file' ? 'file://' + this.path : `${this.scheme}:${this.path}`;
        }
    }
    class Task {
        constructor(definition, scope, name, source, execution, problemMatchers) {
            Object.assign(this, { definition, scope, name, source, execution, problemMatchers });
        }
    }
    class ProcessExecution {
        constructor(process, args, opts) {
            Object.assign(this, { process, args, options: opts });
        }
    }
    class CodeAction {
        constructor(title, kind) {
            this.title = title;
            this.kind = kind;
        }
    }
    class CodeLens {
        constructor(range, command) {
            this.range = range;
            this.command = command;
        }
    }
    class TestMessage {
        constructor(message) {
            this.message = message;
        }
    }
    class WorkspaceEdit {
        constructor() {
            this.changes = [];
        }
        set(uri, edits) {
            this.changes.push([uri, edits]);
        }
        entries() {
            return this.changes;
        }
    }

    // The collection type of test items, as the real one: add, delete, get, replace, forEach.
    function itemCollection() {
        const items = new Map();
        return {
            add: (item) => items.set(item.id, item),
            delete: (id) => items.delete(id),
            get: (id) => items.get(id),
            replace: (list) => {
                items.clear();
                list.forEach((item) => items.set(item.id, item));
            },
            forEach: (fn) => items.forEach((item) => fn(item)),
            get size() {
                return items.size;
            },
        };
    }

    function createTestController(id, label) {
        const controller = {
            id,
            label,
            items: itemCollection(),
            profiles: [],
            runs: [],
            createTestItem(itemId, itemLabel, uri) {
                const item = { id: itemId, label: itemLabel, uri, children: itemCollection(), parent: undefined };
                const replace = item.children.replace;
                item.children.replace = (list) => {
                    list.forEach((child) => (child.parent = item));
                    replace(list);
                };
                return item;
            },
            createRunProfile(name, kind, handler, isDefault) {
                const profile = { name, kind, runHandler: handler, isDefault, dispose() {} };
                controller.profiles.push(profile);
                return profile;
            },
            createTestRun() {
                const run = { events: [], output: '', ended: false };
                for (const kind of ['started', 'passed', 'failed', 'errored', 'skipped']) {
                    run[kind] = (item, message) => run.events.push({ kind, label: item.label, message: kind === 'passed' ? undefined : message });
                }
                run.appendOutput = (text) => (run.output += text);
                run.coverage = [];
                run.addCoverage = (covered) => run.coverage.push(covered);
                run.end = () => (run.ended = true);
                controller.runs.push(run);
                return run;
            },
            dispose() {},
        };
        log.controllers.push(controller);
        return controller;
    }

    const folders = (options.workspaceFolders || []).map((p, index) => ({ uri: Uri.file(p), name: path.basename(p), index }));

    class TestCoverageCount {
        constructor(covered, total) {
            Object.assign(this, { covered, total });
        }
    }
    class FileCoverage {
        constructor(uri, statementCoverage) {
            Object.assign(this, { uri, statementCoverage });
        }
    }
    class StatementCoverage {
        constructor(executed, location) {
            Object.assign(this, { executed, location });
        }
    }

    const vscode = {
        TestCoverageCount,
        FileCoverage,
        StatementCoverage,
        Position,
        Range,
        Location,
        Uri,
        Task,
        ProcessExecution,
        CodeAction,
        CodeLens,
        TestMessage,
        WorkspaceEdit,
        CodeActionKind: { QuickFix: { value: 'quickfix' } },
        TaskGroup: { Build: 'build', Test: 'test' },
        TaskScope: { Global: 1, Workspace: 2 },
        TaskRevealKind: { Always: 1, Silent: 2, Never: 3 },
        TaskPanelKind: { Shared: 1, Dedicated: 2, New: 3 },
        TestRunProfileKind: { Run: 1, Debug: 2, Coverage: 3 },
        LanguageStatusSeverity: { Information: 0, Warning: 1, Error: 2 },
        TextDocumentSaveReason: { Manual: 1, AfterDelay: 2, FocusOut: 3 },
        ViewColumn: { Active: -1, Beside: -2 },
        ProgressLocation: { SourceControl: 1, Window: 10, Notification: 15 },
        workspace: {
            workspaceFolders: folders.length > 0 ? folders : undefined,
            textDocuments: [],
            fs: { readFile: async (uri) => fs.readFileSync(uri.fsPath) },
            getConfiguration(section) {
                return { get: (key) => settings[`${section}.${key}`] };
            },
            getWorkspaceFolder: (uri) => folders.find((f) => uri.fsPath === f.uri.fsPath || uri.fsPath.startsWith(f.uri.fsPath + path.sep)),
            asRelativePath: (uri) => {
                const folder = vscode.workspace.getWorkspaceFolder(uri);
                return folder ? path.relative(folder.uri.fsPath, uri.fsPath) : uri.fsPath;
            },
            createFileSystemWatcher: (pattern) => ({ pattern, onDidCreate: event(), onDidChange: event(), onDidDelete: event(), dispose() {} }),
            findFiles: async () => (options.files || []).map((p) => Uri.file(p)),
            openTextDocument: async (uri) => ({ uri, languageId: 'uni', isDirty: false, getText: () => fs.readFileSync(uri.fsPath, 'utf8'), save: async () => true }),
            saveAll: async () => true,
            applyEdit: async () => true,
            registerTextDocumentContentProvider(scheme, provider) {
                log.providers.content = { scheme, provider };
                return disposable();
            },
            onDidOpenTextDocument: event(),
            onDidChangeTextDocument: event(),
            onWillSaveTextDocument: event(),
            onDidChangeConfiguration: event(),
        },
        window: {
            activeTextEditor: undefined,
            createOutputChannel: (name) => ({ name, text: '', append(t) { this.text += t; }, appendLine(t) { this.text += t + '\n'; }, show() {}, dispose() {} }),
            showErrorMessage: (message) => {
                log.errors.push(message);
                return Promise.resolve(undefined);
            },
            showInformationMessage: (message) => {
                log.infos.push(message);
                return Promise.resolve(undefined);
            },
            showQuickPick: async () => undefined,
            showInputBox: async () => undefined,
            showTextDocument: async (document) => document,
            setStatusBarMessage: () => disposable(),
            withProgress: (_options, work) => work(),
        },
        commands: {
            registerCommand(name, handler) {
                log.commands.set(name, handler);
                return disposable();
            },
            executeCommand: async (name, ...args) => {
                log.executed.push([name, ...args]);
                return undefined;
            },
        },
        languages: {
            createLanguageStatusItem: (id, selector) => (log.status = { id, selector, dispose() {} }),
            registerCodeActionsProvider(selector, provider) {
                log.providers.codeActions = provider;
                return disposable();
            },
            registerCodeLensProvider(selector, provider) {
                log.providers.codeLens = provider;
                return disposable();
            },
            getDiagnostics: () => [],
        },
        tasks: {
            registerTaskProvider(type, provider) {
                log.providers.tasks = { type, provider };
                return disposable();
            },
            executeTask: async (task) => {
                log.executedTasks.push(task);
                return { task };
            },
        },
        debug: {
            registerDebugConfigurationProvider(type, provider) {
                log.providers.debug = { type, provider };
                return disposable();
            },
            startDebugging: async (folder, config) => {
                log.startedDebug.push(config);
                return true;
            },
        },
        extensions: {
            getExtension: (id) => ((options.extensions || []).includes(id) ? { id } : undefined),
        },
        tests: { createTestController },
    };
    return { vscode, log, settings };
}

module.exports = { create };
