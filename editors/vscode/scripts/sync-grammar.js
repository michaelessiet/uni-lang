// Copies the canonical grammar, editors/textmate/uni.tmLanguage.json, into this extension and
// into the JetBrains bundle, which also gets this extension's language-configuration.json.
// With --check, only reports whether the copies are up to date.
'use strict';

const fs = require('fs');
const path = require('path');

const editors = path.resolve(__dirname, '..', '..');
const grammar = path.join(editors, 'textmate', 'uni.tmLanguage.json');
const copies = [
    [grammar, path.join(editors, 'vscode', 'syntaxes', 'uni.tmLanguage.json')],
    [grammar, path.join(editors, 'jetbrains', 'uni.tmbundle', 'syntaxes', 'uni.tmLanguage.json')],
    [path.join(editors, 'vscode', 'language-configuration.json'), path.join(editors, 'jetbrains', 'uni.tmbundle', 'language-configuration.json')],
];

const check = process.argv.includes('--check');
let stale = 0;
for (const [source, target] of copies) {
    const wanted = fs.readFileSync(source);
    const same = fs.existsSync(target) && fs.readFileSync(target).equals(wanted);
    if (same) continue;
    if (check) {
        stale += 1;
        console.error(`${path.relative(editors, target)} differs from ${path.relative(editors, source)}`);
    } else {
        fs.mkdirSync(path.dirname(target), { recursive: true });
        fs.writeFileSync(target, wanted);
        console.log(`copied ${path.relative(editors, source)} to ${path.relative(editors, target)}`);
    }
}
if (stale > 0) {
    console.error('run `npm run sync-grammar` in editors/vscode');
    process.exit(1);
}
