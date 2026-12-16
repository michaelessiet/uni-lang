#!/usr/bin/env node
// Checks the MCP server end to end: starts it, speaks the protocol to it as a client would, and
// calls every tool. `node mcp/test.mjs` from the repository; exits 1 on any failure.
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const server = spawn(process.execPath, [fileURLToPath(new URL('./server.mjs', import.meta.url))], { stdio: ['pipe', 'pipe', 'inherit'] });
let buf = '';
const waiting = new Map();
server.stdout.setEncoding('utf8');
server.stdout.on('data', (d) => {
	buf += d;
	let i;
	while ((i = buf.indexOf('\n')) !== -1) {
		const msg = JSON.parse(buf.slice(0, i));
		buf = buf.slice(i + 1);
		waiting.get(msg.id)?.(msg);
	}
});
let id = 0;
const call = (method, params) => new Promise((resolve) => {
	const n = ++id;
	waiting.set(n, resolve);
	server.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: n, method, params }) + '\n');
});
const tool = async (name, args) => (await call('tools/call', { name, arguments: args })).result;

let failed = 0;
function expect(label, ok, detail = '') {
	console.log(`${ok ? 'ok    ' : 'FAILED'}  ${label}${ok ? '' : `\n${detail}`}`);
	if (!ok) failed++;
}
const body = (r) => r?.content?.[0]?.text ?? '';

const init = await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'test', version: '1' } });
expect('initialize', init.result?.serverInfo?.name === 'uni-docs', JSON.stringify(init));
server.stdin.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }) + '\n');

const list = await call('tools/list', {});
const names = list.result.tools.map((t) => t.name);
expect('tools/list has 9 tools', names.length === 9, names.join(', '));

let r = await tool('search_docs', { query: 'optional chaining' });
expect('search_docs finds the optionals lesson', /optionals/i.test(body(r)), body(r));
r = await tool('read_doc', { path: '/learn/optionals/' });
expect('read_doc reads a page', /`T\?`|None/.test(body(r)) && !r.isError, body(r).slice(0, 300));
r = await tool('read_doc', { path: 'https://example.com/std/json.md' });
expect('read_doc takes a .md URL', /json/i.test(body(r)) && !r.isError, body(r).slice(0, 300));
r = await tool('read_doc', { path: '/no/such/page/' });
expect('read_doc reports a missing page', r.isError === true, body(r));
r = await tool('list_docs', { section: 'learn' });
expect('list_docs lists a section', /\/learn\/closures\//.test(body(r)), body(r).slice(0, 300));
r = await tool('std_api', {});
expect('std_api lists modules', /json:/.test(body(r)), body(r).slice(0, 300));
r = await tool('std_api', { module: 'json', name: 'parse' });
expect('std_api gives a signature', /fn parse/.test(body(r)), body(r).slice(0, 300));
r = await tool('explain_error', { code: 'E0303' });
expect('explain_error', /E0303/.test(body(r)) && !r.isError, body(r).slice(0, 300));
r = await tool('check_code', { code: 'fn main() {\n    const x = 1\n    print(y)\n}' });
expect('check_code reports E0110 with a fix', /E0110/.test(body(r)) && /"replace": "x"/.test(body(r)), body(r));
r = await tool('check_code', { code: 'fn main() {\n    print(1)\n}' });
expect('check_code passes good code', body(r) === 'No problems.', body(r));
r = await tool('run_code', { code: 'import io\n\nfn main() {\n    const line = io.read_line() ?? ""\n    print("got {line}")\n}', stdin: 'hello\n' });
expect('run_code runs with stdin', /got hello/.test(body(r)) && /exit code: 0/.test(body(r)), body(r));
r = await tool('run_code', { code: 'fn main() {\n    while true {\n    }\n}', timeout_ms: 1500 });
expect('run_code stops at the time limit', /time limit/.test(body(r)), body(r));
r = await tool('test_code', { code: 'test "adds" {\n    assert 1 + 1 == 2\n}\n\ntest "fails" {\n    assert 1 == 2\n}\n' });
expect('test_code reports each test', /"adds"/.test(body(r)) && /failed/.test(body(r)), body(r));
r = await tool('format_code', { code: 'fn main() {\nprint( 1 )\n}' });
expect('format_code formats', body(r) === 'fn main() {\n    print(1)\n}\n', JSON.stringify(body(r)));
const res = await call('resources/read', { uri: 'uni-docs:///start/install/' });
expect('resources/read', /install/i.test(res.result?.contents?.[0]?.text ?? ''), JSON.stringify(res).slice(0, 300));

server.stdin.end();
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
