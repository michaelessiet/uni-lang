// Finding `test` blocks in Uni source and reading the output of `uni test`.
// Nothing here needs VS Code, so test/smoke.js can check it with plain Node.
'use strict';

// A test is `test "name" {` at the start of a line. The name is a plain string literal.
const TEST_PATTERN = /^[ \t]*test[ \t]+"((?:[^"\\\n]|\\.)*)"/gm;

const ESCAPES = { n: '\n', t: '\t', r: '\r', 0: '\0' };

// The text a string literal stands for: the name `uni test` prints.
function unescape(literal) {
    return literal.replace(/\\(u\{([0-9A-Fa-f]+)\}|.)/g, (_, rest, hex) => {
        if (hex) {
            const value = parseInt(hex, 16);
            return value <= 0x10ffff ? String.fromCodePoint(value) : '';
        }
        return Object.prototype.hasOwnProperty.call(ESCAPES, rest) ? ESCAPES[rest] : rest;
    });
}

// Every test in `text`: its name, the line of the `test` keyword (from 0), and the columns
// of the keyword and of the end of the name's closing quote.
function discoverTests(text) {
    const tests = [];
    const lineStarts = [0];
    for (let i = 0; i < text.length; i++) {
        if (text[i] === '\n') lineStarts.push(i + 1);
    }
    let line = 0;
    TEST_PATTERN.lastIndex = 0;
    let m;
    while ((m = TEST_PATTERN.exec(text)) !== null) {
        const start = m.index + m[0].indexOf('test');
        while (line + 1 < lineStarts.length && lineStarts[line + 1] <= start) line++;
        tests.push({
            name: unescape(m[1]),
            line,
            startColumn: start - lineStarts[line],
            endColumn: m.index + m[0].length - lineStarts[line],
        });
    }
    return tests;
}

// The plain output of `uni test FILE` (what it prints when not on a terminal):
//
//     ok      clamp keeps values in range
//     FAILED  parse_port rejects bad input
//     1 passed, 1 failed
//
// With several files or a folder there is a line with each file's path before its tests, and
// the total ends with ` (in N files)`. Returns the results in order and the total, if any.
function parseTestOutput(stdout) {
    const results = [];
    let summary = null;
    let file = null;
    for (const raw of stdout.split('\n')) {
        const line = raw.replace(/\r$/, '');
        if (line.startsWith('ok      ')) {
            results.push({ name: line.slice(8), passed: true, file });
        } else if (line.startsWith('FAILED  ')) {
            results.push({ name: line.slice(8), passed: false, file });
        } else {
            const total = /^(\d+) passed, (\d+) failed(?:, \d+ ignored)?(?:, (\d+) files? did not build)?(?: \(in \d+ files?\))?$/.exec(line);
            if (total) {
                summary = { passed: Number(total[1]), failed: Number(total[2]), broken: Number(total[3] || 0) };
            } else if (line.endsWith('.uni') && !line.includes('\t')) {
                file = line;
            }
        }
    }
    return { results, summary };
}

// What a failing test writes to standard error, one entry for each failure:
//
//     panic: assertion failed: half(4)? == 3
//       --> /path/file.uni:13:5
//     error: odd: 3
//
// The first form is a failed `assert` or another panic, with its place. The second is an
// error that a test returned with `?`. Line and column count from 1, as printed.
function parseFailures(stderr) {
    const failures = [];
    let current = null;
    for (const raw of stderr.split('\n')) {
        const line = raw.replace(/\r$/, '');
        const start = /^(panic|error): (.*)$/.exec(line);
        if (start) {
            current = { kind: start[1], message: start[2], text: line };
            failures.push(current);
            continue;
        }
        if (!current) continue;
        const place = /^\s*--> (.+):(\d+):(\d+)\s*$/.exec(line);
        if (place && current.file === undefined) {
            current.file = place[1];
            current.line = Number(place[2]);
            current.column = Number(place[3]);
        }
        if (line !== '') current.text += '\n' + line;
    }
    return failures;
}

// Results of one run joined with their failure messages. The nth failed test gets the nth
// entry of standard error; when the counts differ (the program wrote something else there),
// every failed test gets all of it.
function joinResults(stdout, stderr) {
    const { results, summary } = parseTestOutput(stdout);
    const failures = parseFailures(stderr);
    const failed = results.filter((r) => !r.passed);
    const paired = failures.length === failed.length;
    failed.forEach((r, i) => {
        r.failure = paired ? failures[i] : { kind: 'output', message: stderr.trim(), text: stderr.trim() };
    });
    return { results, summary };
}

// `uni test --filter TEXT` runs the tests whose name contains TEXT.
function filterMatches(filter, name) {
    return name.includes(filter);
}

// The lcov file `uni test --coverage-out FILE` writes: for each source file, the count of
// each line that holds a statement. Paths are as `uni test` printed them, relative to the
// folder it ran in when inside it.
function parseLcov(text) {
    const files = [];
    let current;
    for (const line of text.split('\n')) {
        if (line.startsWith('SF:')) {
            current = { file: line.slice(3), lines: [] };
            files.push(current);
        } else if (line.startsWith('DA:') && current) {
            const [n, count] = line.slice(3).split(',').map(Number);
            if (Number.isInteger(n) && n > 0) current.lines.push({ line: n, count: count || 0 });
        } else if (line === 'end_of_record') {
            current = undefined;
        }
    }
    return files;
}

module.exports = { TEST_PATTERN, discoverTests, unescape, parseTestOutput, parseFailures, joinResults, filterMatches, parseLcov };
