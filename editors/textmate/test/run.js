// Tests for the Uni TextMate grammar. Run with `npm test` in editors/textmate.
//
// 1. Every .uni file in the examples, the standard library, the compiler's test programs and
//    conformance suite, and the interface proposal's examples is tokenized. Nothing may throw, and the rule stack must be back at the base at the end
//    of each file: a string or an interpolation that leaks would colour the rest of a file.
// 2. Fixture lines are tokenized and the scopes of chosen tokens are checked.
'use strict';

const fs = require('fs');
const path = require('path');
const vsctm = require('vscode-textmate');
const oniguruma = require('vscode-oniguruma');

const root = path.resolve(__dirname, '..', '..', '..');
const grammarPath = path.resolve(__dirname, '..', 'uni.tmLanguage.json');

function uniFiles(dir, skip) {
    const out = [];
    if (!fs.existsSync(dir)) return out;
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) {
            if (!skip.includes(full)) out.push(...uniFiles(full, skip));
        } else if (entry.name.endsWith('.uni')) {
            out.push(full);
        }
    }
    return out.sort();
}

async function loadGrammar() {
    const wasm = fs.readFileSync(require.resolve('vscode-oniguruma/release/onig.wasm'));
    await oniguruma.loadWASM(wasm.buffer.slice(wasm.byteOffset, wasm.byteOffset + wasm.byteLength));
    const registry = new vsctm.Registry({
        onigLib: Promise.resolve({
            createOnigScanner: (patterns) => new oniguruma.OnigScanner(patterns),
            createOnigString: (text) => new oniguruma.OnigString(text),
        }),
        loadGrammar: async (scope) =>
            scope === 'source.uni' ? vsctm.parseRawGrammar(fs.readFileSync(grammarPath, 'utf8'), grammarPath) : null,
    });
    return registry.loadGrammar('source.uni');
}

// Tokens of some lines, as { text, scopes } with the state carried from line to line.
function tokenize(grammar, lines) {
    let stack = vsctm.INITIAL;
    const tokens = [];
    for (const line of lines) {
        const result = grammar.tokenizeLine(line, stack);
        for (const t of result.tokens) {
            tokens.push({ text: line.slice(t.startIndex, t.endIndex), scopes: t.scopes });
        }
        stack = result.ruleStack;
    }
    return { tokens, stack };
}

// Whether a rule stack is the one a file starts with: nothing is left open.
function atBase(grammar, stack) {
    return stack.equals(grammar.tokenizeLine('', vsctm.INITIAL).ruleStack);
}

let failures = 0;
function fail(message) {
    failures += 1;
    console.error('FAILED  ' + message);
}

// Each case: source lines, then checks [token text, scopes it must have, scopes it must not have].
// A scope matches when a scope of the token is it or starts with it followed by a dot. `text#2`
// picks the second token with that text. Spaces around a token's text are ignored.
const cases = [
    {
        name: 'keywords, types and a function name',
        src: ['pub fn clamp(value: i64, low: i64): Result<Point> {'],
        checks: [
            ['pub', ['storage.modifier']],
            ['fn', ['storage.type.function']],
            ['clamp', ['entity.name.function']],
            ['i64', ['support.type.primitive']],
            ['Result', ['support.type']],
            ['Point', ['entity.name.type']],
        ],
    },
    {
        name: 'control keywords and bindings',
        src: ['    if const user = find(id) { return user } else { continue }'],
        checks: [
            ['if', ['keyword.control']],
            ['const', ['storage.type']],
            ['find', ['entity.name.function.call']],
            ['return', ['keyword.control']],
            ['else', ['keyword.control']],
        ],
    },
    {
        name: 'select is a keyword only before a brace',
        src: ['    select { const job = await jobs.receive() => run(select) }'],
        checks: [
            ['select', ['keyword.control']],
            ['await', ['keyword.control']],
            ['select#2', [], ['keyword']],
        ],
    },
    {
        name: 'storage modifiers',
        src: ['async fn run(own name: String, mut out: List<u8>, h: shared mut Node, w: weak Node) { unsafe { } }'],
        checks: [
            ['async', ['storage.modifier']],
            ['own', ['storage.modifier']],
            ['mut', ['storage.modifier']],
            ['shared', ['storage.modifier']],
            ['weak', ['storage.modifier']],
            ['unsafe', ['storage.modifier']],
        ],
    },
    {
        name: 'a string with an escape and interpolation',
        src: ['    print("total\\n {count + 1} of {name}")'],
        checks: [
            ['print', ['support.function']],
            ['"', ['string.quoted.double', 'punctuation.definition.string.begin']],
            ['total', ['string.quoted.double'], ['meta.interpolation']],
            ['\\n', ['constant.character.escape', 'string.quoted.double']],
            ['{', ['punctuation.section.interpolation.begin', 'meta.interpolation']],
            ['count ', ['meta.embedded', 'meta.interpolation']],
            ['+', ['keyword.operator.arithmetic', 'meta.embedded']],
            ['1', ['constant.numeric.integer', 'meta.embedded']],
            ['}', ['punctuation.section.interpolation.end']],
            [' of ', ['string.quoted.double'], ['meta.interpolation']],
            ['"#2', ['punctuation.definition.string.end']],
            [')', ['punctuation.section.parens.end'], ['string']],
        ],
    },
    {
        name: 'braces and strings inside an interpolation, and a format spec',
        src: ['    print("n is {if n > 2 { "big" } else { "small" }}, padded {if a { n } else { 0 }:>4}! {n:03} {x:.2}")', 'const after = 1'],
        checks: [
            ['if', ['keyword.control', 'meta.embedded']],
            ['big', ['string.quoted.double', 'meta.embedded']],
            ['else', ['keyword.control', 'meta.embedded']],
            [', padded ', ['string.quoted.double'], ['meta.interpolation']],
            [':', ['punctuation.separator.format']],
            ['>4', ['constant.other.format-spec']],
            ['! ', ['string.quoted.double'], ['meta.interpolation']],
            ['03', ['constant.other.format-spec']],
            ['.2', ['constant.other.format-spec']],
            ['const', ['storage.type'], ['string']],
            ['after ', [], ['string', 'meta.interpolation']],
        ],
    },
    {
        name: 'escaped braces are not interpolation',
        src: ['    print("braces \\{ and \\} stay, \\u{1F600} {n}")'],
        checks: [
            ['\\{', ['constant.character.escape'], ['meta.interpolation']],
            ['\\}', ['constant.character.escape'], ['meta.interpolation']],
            ['\\u{1F600}', ['constant.character.escape'], ['meta.interpolation']],
            ['n', ['meta.embedded']],
        ],
    },
    {
        name: 'a map literal and a closure inside an interpolation',
        src: ['    print("{m["a"]} {Map<String, i64> { "k": 2 }} {[1, 2].iter().map((v) => { v * n }).to_list()}") // done'],
        checks: [
            ['a', ['string.quoted.double', 'meta.embedded']],
            ['Map', ['support.type', 'meta.embedded']],
            ['k', ['string.quoted.double', 'meta.embedded']],
            ['map', ['entity.name.function.method', 'meta.embedded']],
            ['=>', ['keyword.operator.arrow']],
            ['done', ['comment.line.double-slash'], ['string']],
        ],
    },
    {
        name: 'a multi-line string, with quotes and interpolation inside',
        src: ['    const usage = """', '        say "hi" to {name}\\t \\"""', '        """', 'fn next() {}'],
        checks: [
            ['"""', ['string.quoted.triple', 'punctuation.definition.string.begin']],
            ['say "hi" to ', ['string.quoted.triple'], ['meta.interpolation']],
            ['name', ['meta.embedded', 'string.quoted.triple']],
            ['\\t', ['constant.character.escape']],
            ['\\"', ['constant.character.escape']],
            ['"""#2', ['punctuation.definition.string.end']],
            ['fn', ['storage.type.function'], ['string']],
        ],
    },
    {
        name: 'a match guard',
        src: ['        Some(n) if n > 10 => "big"'],
        checks: [
            ['if', ['keyword.control']],
            ['>', ['keyword.operator']],
            ['big', ['string.quoted.double']],
        ],
    },
    {
        name: 'an unterminated string stops at the end of its line',
        src: ['    const s = "open {name', 'fn next() {}'],
        checks: [
            ['fn', ['storage.type.function'], ['string']],
            ['next', ['entity.name.function'], ['string']],
        ],
    },
    {
        name: 'C strings and characters',
        src: ["    c.puts(c\"hi {x}\\n\") + '\\n' + 'a' + '{'"],
        checks: [
            ['c#2', ['storage.type.string']],
            ['hi {x}', ['string.quoted.double.c'], ['meta.interpolation']],
            ['\\n', ['constant.character.escape', 'string.quoted.double.c']],
            ['\\n#2', ['constant.character.escape', 'string.quoted.single']],
            ['a', ['string.quoted.single']],
            ['{', ['string.quoted.single']],
        ],
    },
    {
        name: 'comments',
        src: ['/// Adds two numbers.', 'const x = 1 // the "answer" {x}', '//! The module.'],
        checks: [
            ['///', ['comment.line.documentation', 'punctuation.definition.comment']],
            ['Adds two numbers.', ['comment.line.documentation']],
            ['the "answer" {x}', ['comment.line.double-slash'], ['string']],
            ['//!', ['comment.line.documentation', 'punctuation.definition.comment']],
        ],
    },
    {
        name: 'numbers',
        src: ['const n = [42, 1_000_000, 0xFF, 0b1010, 3.14, 1e-9, 2.0, 0..10, t.0]'],
        checks: [
            ['42', ['constant.numeric.integer']],
            ['1_000_000', ['constant.numeric.integer']],
            ['0xFF', ['constant.numeric.hex']],
            ['0b1010', ['constant.numeric.binary']],
            ['3.14', ['constant.numeric.float']],
            ['1e-9', ['constant.numeric.float']],
            ['2.0', ['constant.numeric.float']],
            ['0', ['constant.numeric.integer']],
            ['..', ['keyword.operator.range']],
            ['10', ['constant.numeric.integer']],
            ['0#2', ['constant.numeric.integer']],
        ],
    },
    {
        name: 'attributes',
        src: ['@blocking', 'fn read_all(path: str): String {'],
        checks: [
            ['@', ['punctuation.definition.attribute', 'meta.attribute']],
            ['blocking', ['entity.other.attribute-name']],
        ],
    },
    {
        name: 'a keyword after a dot or before a colon is a name',
        src: [
            'struct Token {',
            '    type: String',
            '    in: i64 = 0',
            '    fn any(self, items: [i64]): bool {',
            '        return items.iter().any((n) => n == self.in) && self.type == other.type',
            '    }',
            '    fn match(self, other: Token): bool { return t.match(Token { type: "other" }) }',
            '}',
            'const m = Map<bool, i64> { true: 1 }',
        ],
        checks: [
            ['struct', ['storage.type.struct']],
            ['Token', ['entity.name.type.struct']],
            ['type', ['variable.other.property'], ['storage', 'keyword']],
            ['in', ['variable.other.property'], ['storage', 'keyword']],
            ['any', ['entity.name.function'], ['storage', 'keyword']],
            ['self', ['variable.language.self']],
            ['any#2', ['entity.name.function.method'], ['storage', 'keyword']],
            ['in#2', ['variable.other.property'], ['storage', 'keyword']],
            ['type#2', ['variable.other.property'], ['storage', 'keyword']],
            ['type#3', ['variable.other.property'], ['storage', 'keyword']],
            ['match', ['entity.name.function'], ['keyword']],
            ['match#2', ['entity.name.function.method'], ['keyword']],
            ['type#4', ['variable.other.property'], ['storage', 'keyword']],
            ['true', ['constant.language.boolean']],
        ],
    },
    {
        name: 'enums, variants and match patterns',
        src: [
            'enum Step implements Show {',
            '    Go(for: i64, type: String)',
            '    Stop',
            '    fn continue(self): bool {',
            '        return match self {',
            '            Go(n, _) => n > 0',
            '            Stop | Wait => false',
            '        }',
            '    }',
            '}',
            'const s = Step.Go(for: 2, type: "x") ?? None',
            'const LIMIT = geo.MAX_SIZE',
        ],
        checks: [
            ['enum', ['storage.type.enum']],
            ['Step', ['entity.name.type.enum']],
            ['implements', ['keyword.other.implements']],
            ['Show', ['entity.name.type']],
            ['Go', ['variable.other.enummember']],
            ['for', ['variable.other.property'], ['keyword']],
            ['Stop', ['variable.other.enummember']],
            ['continue', ['entity.name.function'], ['keyword']],
            ['match', ['keyword.control']],
            ['Go#2', ['variable.other.enummember']],
            ['Stop#2', ['variable.other.enummember']],
            ['Wait', ['variable.other.enummember']],
            ['false', ['constant.language.boolean']],
            ['const', ['storage.type'], ['meta.enum']],
            ['Step#2', ['entity.name.type']],
            ['Go#3', ['variable.other.enummember']],
            ['None', ['constant.language']],
            ['LIMIT', ['variable.other.constant']],
            ['MAX_SIZE', ['variable.other.constant']],
        ],
    },
    {
        name: 'interfaces, aliases and generics',
        src: ['interface Shape<T> {', 'type Pair<T> = (T, T)', 'fn check<T: Matcher>(m: any Matcher, p: *u8): T? {'],
        checks: [
            ['interface', ['storage.type.interface']],
            ['Shape', ['entity.name.type.interface']],
            ['type', ['storage.type.alias']],
            ['Pair', ['entity.name.type.alias']],
            ['T', ['entity.name.type']],
            ['any', ['storage.modifier']],
            ['Matcher', ['entity.name.type']],
            ['?', ['keyword.operator.optional']],
        ],
    },
    {
        name: 'C interop: @export, extern struct and C function pointers',
        src: [
            '@export("lib_scale")',
            'extern struct Vec2 { x: f32 }',
            'extern fn sort(items: *void, cmp: extern fn(*void, *void): i32)',
            'const r = c.CGRect { origin: o }',
            'h.* = p.*',
        ],
        checks: [
            ['@', ['punctuation.definition.attribute']],
            ['export', ['entity.other.attribute-name'], ['storage.modifier']],
            ['lib_scale', ['string.quoted.double']],
            ['extern', ['storage.type']],
            ['struct', ['storage.type.struct']],
            ['Vec2', ['entity.name.type.struct']],
            ['f32', ['support.type.primitive']],
            ['sort', ['entity.name.function']],
            ['extern#3', ['storage.type']],
            ['fn#2', ['storage.type.function'], ['entity.name.function']],
            ['i32', ['support.type.primitive']],
            ['CGRect', ['entity.name.type'], ['entity.name.type.struct']],
        ],
    },
    {
        name: 'imports',
        src: ['import notes.store as st // comment', 'import lib.geo.{Hidden as H}', 'import c "math.h" link "m"', 'import pkg colors'],
        checks: [
            ['import', ['keyword.control.import']],
            ['notes', ['entity.name.namespace']],
            ['store', ['entity.name.namespace']],
            ['as', ['keyword.control.import']],
            ['comment', ['comment.line']],
            ['Hidden', ['entity.name.type']],
            ['c', ['keyword.other.c']],
            ['math.h', ['string.quoted.double']],
            ['link', ['keyword.control.import']],
            ['pkg', ['keyword.control.import']],
            ['colors', ['entity.name.namespace']],
        ],
    },
    {
        name: 'test blocks',
        src: ['test "clamp keeps values in range" {', '    assert clamp(5, 0, 10) == 5', '}', 'm.test(text)'],
        checks: [
            ['test', ['storage.type.test']],
            ['clamp keeps values in range', ['entity.name.function.test', 'string.quoted.double']],
            ['{', ['punctuation.section.braces.begin'], ['string']],
            ['assert', ['keyword.control']],
            ['==', ['keyword.operator.comparison']],
            ['test#2', ['entity.name.function.method'], ['storage']],
        ],
    },
    {
        name: 'operators',
        src: ['x +%= 1', 'a = b +% c << 2 ?? d && !e || p.* as u8', 'for i in 0..=n { total += i }', 'const f = (v) => v!'],
        checks: [
            ['+%', ['keyword.operator.arithmetic.wrapping']],
            ['<<', ['keyword.operator.bitwise.shift']],
            ['??', ['keyword.operator.default']],
            ['&&', ['keyword.operator.logical']],
            ['*', ['keyword.operator.dereference']],
            ['as', ['keyword.operator.as']],
            ['for', ['keyword.control']],
            ['in', ['keyword.control']],
            ['..=', ['keyword.operator.range']],
            ['+=', ['keyword.operator.assignment.compound']],
            ['=>', ['keyword.operator.arrow']],
        ],
    },
    {
        name: 'implicit members: a PascalCase name alone where a value goes',
        src: [
            'fn place(text: str, align: Align = Start): Status {',
            '    place("title", align: Center)',
            '    const a: Align = End',
            '    if a == Center { return Sent }',
            '    const levels = [Info, Warning, MAX_LEVEL]',
            '    const t = match a { Start => Finish, _ => Other }',
            '    return Sent',
            '}',
        ],
        checks: [
            ['Align', ['entity.name.type'], ['variable.other.enummember']],
            ['Start', ['variable.other.enummember']],
            ['Status', ['entity.name.type'], ['variable.other.enummember']],
            ['Center', ['variable.other.enummember']],
            ['Align#2', ['entity.name.type'], ['variable.other.enummember']],
            ['End', ['variable.other.enummember']],
            ['Center#2', ['variable.other.enummember']],
            ['Sent', ['variable.other.enummember']],
            ['return', ['keyword.control']],
            ['Info', ['variable.other.enummember']],
            ['Warning', ['variable.other.enummember']],
            ['MAX_LEVEL', ['variable.other.constant']],
            ['Finish', ['variable.other.enummember']],
            ['Other', ['variable.other.enummember']],
            ['Sent#2', ['variable.other.enummember']],
        ],
    },
    {
        name: 'children blocks and calls of constructors',
        src: [
            'const v = Window("Clock") {',
            '    Text("Hi", size: 20)',
            '    Divider',
            '    if open { Badge(Seconds(1).plus(Millis(500))) }',
            '    Checkbox(on, label: "x", on_toggle: (me) => me.on_toggle())',
            '}',
        ],
        checks: [
            ['Checkbox', ['entity.name.function.constructor'], ['variable.other.enummember']],
            ['on_toggle#2', ['entity.name.function.method.call']],
            ['Window', ['entity.name.function.constructor']],
            ['Text', ['entity.name.function.constructor']],
            ['Divider', ['variable.other.enummember']],
            ['Badge', ['entity.name.function.constructor']],
            ['Seconds', ['entity.name.function.constructor']],
            ['plus', ['entity.name.function.method.call']],
            ['Millis', ['entity.name.function.constructor']],
        ],
    },
    {
        name: 'constructors, field attributes, and parameters and fields that are not members',
        src: [
            'struct Duration implements ui.Component {',
            '    @state ms: i64 = 0',
            '    fn Seconds(n: i64, unit: Unit): Duration {',
            '        return Duration { ms: n }',
            '    }',
            '}',
            'enum Shape {',
            '    Pair(first: Point, second: Point)',
            '}',
        ],
        checks: [
            ['implements', ['keyword.other.implements']],
            ['@', ['punctuation.definition.attribute']],
            ['state', ['entity.other.attribute-name']],
            ['Seconds', ['entity.name.function.constructor']],
            ['Unit', ['entity.name.type'], ['variable.other.enummember']],
            ['Pair', ['variable.other.enummember']],
            ['Point', ['entity.name.type'], ['variable.other.enummember']],
            ['Point#2', ['entity.name.type'], ['variable.other.enummember']],
        ],
    },
    {
        name: 'modes in fn types and closures, assignment bodies, method values and field calls',
        src: [
            'struct Button {',
            '    on_click: fn(mut Counter, own String): bool',
            '    cb: extern fn(*void): i32',
            '}',
            'const bump = (mut s: Counter, own t: String) => s.count += 1',
            'const inc: fn(mut Counter) = Counter.increment',
            'listener.on_event(e)',
        ],
        checks: [
            ['mut', ['storage.modifier']],
            ['own', ['storage.modifier']],
            ['mut#2', ['storage.modifier']],
            ['Counter#2', ['entity.name.type'], ['variable.other.enummember']],
            ['own#2', ['storage.modifier']],
            ['+=', ['keyword.operator.assignment.compound']],
            ['Counter#4', ['entity.name.type']],
            ['increment', ['entity.name.function.method'], ['entity.name.function.method.call']],
            ['on_event', ['entity.name.function.method.call']],
        ],
    },
];

function hasScope(scopes, wanted) {
    return scopes.some((s) => s === wanted || s.startsWith(wanted + '.'));
}

function runCase(grammar, c) {
    const { tokens, stack } = tokenize(grammar, c.src);
    if (!atBase(grammar, stack)) {
        fail(`${c.name}: the rule stack did not return to the base`);
    }
    for (const [pick, must, mustNot = []] of c.checks) {
        const hash = pick.lastIndexOf('#');
        const numbered = hash > 0 && /^\d+$/.test(pick.slice(hash + 1));
        const text = numbered ? pick.slice(0, hash) : pick;
        const nth = numbered ? Number(pick.slice(hash + 1)) : 1;
        const token = tokens.filter((t) => t.text.trim() === text.trim())[nth - 1];
        if (!token) {
            fail(`${c.name}: no token \`${pick}\`; tokens are ${JSON.stringify(tokens.map((t) => t.text))}`);
            continue;
        }
        for (const scope of must) {
            if (!hasScope(token.scopes, scope)) fail(`${c.name}: \`${pick}\` should have ${scope}, has ${token.scopes.join(' ')}`);
        }
        for (const scope of mustNot) {
            if (hasScope(token.scopes, scope)) fail(`${c.name}: \`${pick}\` should not have ${scope}, has ${token.scopes.join(' ')}`);
        }
    }
}

async function main() {
    const grammar = await loadGrammar();

    const files = [
        ...uniFiles(path.join(root, 'examples'), [path.join(root, 'examples', 'errors'), path.join(root, 'examples', 'draft')]),
        ...uniFiles(path.join(root, 'compiler', 'std'), []),
        ...uniFiles(path.join(root, 'compiler', 'tests', 'programs'), []),
        // A conformance program with a `.expected` is meant not to compile.
        ...uniFiles(path.join(root, 'compiler', 'tests', 'conformance'), []).filter(
            (f) => !fs.existsSync(f.replace(/\.uni$/, '.expected')),
        ),
        ...uniFiles(path.join(root, 'docs', 'proposals', 'ui'), []),
    ];
    if (files.length === 0) fail('no .uni files found to tokenize');
    let lineCount = 0;
    for (const file of files) {
        try {
            const lines = fs.readFileSync(file, 'utf8').split(/\r?\n/);
            lineCount += lines.length;
            const { tokens, stack } = tokenize(grammar, lines);
            if (!atBase(grammar, stack)) fail(`${path.relative(root, file)}: the rule stack did not return to the base at the end of the file`);
            // These files compile, so nothing in them is an unknown escape.
            const bad = tokens.find((t) => hasScope(t.scopes, 'invalid'));
            if (bad) fail(`${path.relative(root, file)}: \`${bad.text}\` is marked invalid`);
        } catch (e) {
            fail(`${path.relative(root, file)}: ${e && e.stack ? e.stack : e}`);
        }
    }
    console.log(`ok      tokenized ${files.length} files (${lineCount} lines)`);

    // The check above must be able to fail: an open enum body is not the base state.
    if (atBase(grammar, tokenize(grammar, ['enum Open {', '    A']).stack)) fail('an unclosed enum body was reported as the base state');

    let checks = 0;
    for (const c of cases) {
        const before = failures;
        runCase(grammar, c);
        checks += c.checks.length;
        if (failures === before) console.log('ok      ' + c.name);
    }

    if (failures > 0) {
        console.error(`${failures} failed`);
        process.exit(1);
    }
    console.log(`${cases.length} fixtures (${checks} scope checks) passed`);
}

main().catch((e) => {
    console.error(e);
    process.exit(1);
});
