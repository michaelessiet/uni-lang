// Highlights an example with Shiki and checks the result. Run with `npm test` in editors/shiki.
import assert from 'node:assert';
import { readFileSync } from 'node:fs';
import { createHighlighter } from 'shiki';
import langs, { uni } from '../uni.mjs';

assert.strictEqual(uni.name, 'uni');
assert.strictEqual(uni.scopeName, 'source.uni');
assert.deepStrictEqual(langs, [uni]);

const source = readFileSync(new URL('../../../examples/19_tests.uni', import.meta.url), 'utf8');
const highlighter = await createHighlighter({ themes: ['github-dark'], langs });
assert.ok(highlighter.getLoadedLanguages().includes('uni'));

const html = highlighter.codeToHtml(source, { lang: 'uni', theme: 'github-dark' });
const spans = html.match(/<span style="color:#[0-9A-Fa-f]{6}/g) || [];
assert.ok(html.startsWith('<pre class="shiki github-dark"'), html.slice(0, 80));
assert.ok(spans.length > 100, `only ${spans.length} coloured spans`);
assert.ok(new Set(spans).size >= 5, 'at least five colours: keywords, names, strings, numbers, comments');

// The scopes come from the grammar, and tokens of different kinds get different colours.
const lines = highlighter.codeToTokensBase(source, { lang: 'uni', theme: 'github-dark', includeExplanation: true });
const tokens = lines.flat();
// Shiki joins neighbours of one colour, so a string's quote comes with its text.
const find = (text) => tokens.find((t) => t.content.trim() === text) || tokens.find((t) => t.content.includes(text));
const scopes = (token) => token.explanation.flatMap((e) => e.scopes.map((s) => s.scopeName));
const checks = [
    ['fn', 'storage.type.function.uni'],
    ['clamp', 'entity.name.function.uni'],
    ['i64', 'support.type.primitive.uni'],
    ['return', 'keyword.control.uni'],
    ['test', 'storage.type.test.uni'],
    ['clamp keeps values in range', 'entity.name.function.test.uni'],
    ['65535', 'constant.numeric.integer.uni'],
    ['port out of range', 'string.quoted.double.uni'],
];
for (const [text, scope] of checks) {
    const token = find(text);
    assert.ok(token, `no token ${text}`);
    assert.ok(scopes(token).includes(scope), `${text} should have ${scope}, has ${scopes(token).join(' ')}`);
}
// `{n}` inside the string is code, not string text.
assert.ok(tokens.some((t) => t.content === 'n' && scopes(t).includes('meta.embedded.line.uni')), 'the interpolated `n`');
const color = (text) => find(text).color;
assert.notStrictEqual(color('fn'), color('clamp'));
assert.notStrictEqual(color('port out of range'), color('65535'));
assert.ok(tokens.some((t) => t.content.startsWith('//') && scopes(t).includes('comment.line.double-slash.uni')));

// The interface proposal's syntax: children blocks, implicit members, constructors, modes and
// method values.
const ui = readFileSync(new URL('../../../docs/proposals/ui/todo.uni', import.meta.url), 'utf8');
const uiTokens = highlighter.codeToTokensBase(ui, { lang: 'uni', theme: 'github-dark', includeExplanation: true }).flat();
const uiChecks = [
    ['Window', 'entity.name.function.constructor.uni'],
    ['Center', 'variable.other.enummember.uni'],
    ['Title', 'variable.other.enummember.uni'],
    ['add', 'entity.name.function.method.uni'],
    ['mut', 'storage.modifier.uni'],
];
for (const [text, scope] of uiChecks) {
    const found = uiTokens.filter((t) => t.content.trim() === text);
    assert.ok(found.length, `no token ${text} in todo.uni`);
    assert.ok(found.some((t) => scopes(t).includes(scope)), `no ${text} in todo.uni has ${scope}`);
}
console.log(`ok      highlighted docs/proposals/ui/todo.uni: ${uiTokens.length} tokens`);

console.log(`ok      highlighted examples/19_tests.uni: ${tokens.length} tokens, ${new Set(tokens.map((t) => t.color)).size} colours`);
