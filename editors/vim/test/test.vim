" Tests for the Uni runtime files. Run from editors/vim:
"   vim -Nu NONE -es -S test/test.vim     (or: sh test/run.sh)
" Works in Vim and in Neovim (nvim --headless -u NONE -S test/test.vim).
" Results go to test/results.txt; the exit status is 1 if anything failed.

let s:root = fnamemodify(expand('<sfile>:p'), ':h:h')
let s:repo = fnamemodify(s:root, ':h:h')
let s:fixture = s:repo . '/editors/codemirror/test/fixture.uni'
let s:log = []
let s:failed = 0

function! s:Fail(msg) abort
  let s:failed += 1
  call add(s:log, 'FAIL ' . a:msg)
endfunction

function! s:Equal(got, want, what) abort
  if a:got ==# a:want
    call add(s:log, 'ok   ' . a:what)
  else
    call s:Fail(a:what . ': got ' . string(a:got) . ', want ' . string(a:want))
  endif
endfunction

" The syntax group of `token` where it appears in `context` in the buffer.
function! s:GroupOf(token, context) abort
  let context = empty(a:context) ? a:token : a:context
  for lnum in range(1, line('$'))
    let at = stridx(getline(lnum), context)
    if at >= 0
      let col = at + stridx(context, a:token) + 1
      let names = {}
      for c in range(col, col + strlen(a:token) - 1)
        let names[synIDattr(synID(lnum, c, 1), 'name')] = 1
      endfor
      return join(sort(keys(names)), '+')
    endif
  endfor
  return 'no such text: ' . context
endfunction

function! s:Group(token, context, want) abort
  call s:Equal(s:GroupOf(a:token, a:context), a:want, 'syntax ' . string(a:token) . ' in ' . string(empty(a:context) ? a:token : a:context))
endfunction

try
  execute 'set runtimepath^=' . fnameescape(s:root)
  filetype plugin indent on
  syntax on

  " --- detection and options
  execute 'edit ' . fnameescape(s:fixture)
  call s:Equal(&filetype, 'uni', 'filetype of fixture.uni')
  call s:Equal(&commentstring, '// %s', 'commentstring')
  call s:Equal(&shiftwidth, 4, 'shiftwidth')
  call s:Equal(&expandtab, 1, 'expandtab')
  call s:Equal(&makeprg, 'uni check %:S', 'makeprg')
  call s:Equal(b:current_syntax, 'uni', 'b:current_syntax')

  " --- syntax groups
  call s:Group('fn', 'fn main', 'uniKeyword')
  call s:Group('main', 'fn main', 'uniFuncDef')
  call s:Group('return', 'return self', 'uniStatement')
  call s:Group('pub', 'pub fn', 'uniModifier')
  call s:Group('export', 'export fn', 'uniModifier')
  call s:Group('struct', 'struct Token', 'uniStructure')
  call s:Group('Token', 'struct Token', 'uniTypeDef')
  call s:Group('test', 'test "tokens', 'uniStorage')
  call s:Group('import', 'import util', 'uniInclude')
  call s:Group('i64', 'MAX_SIZE: i64', 'uniBuiltinType')
  call s:Group('Shape', 'T: Shape', 'uniType')
  call s:Group('MAX_SIZE', 'const MAX_SIZE', 'uniConstant')
  call s:Group('None', '= None', 'uniNull')
  call s:Group('true', 'assert true', 'uniBoolean')
  call s:Group('print', 'print(token', 'uniFuncCall')
  call s:Group('@inline', '', 'uniAttribute')
  call s:Group('// Tricky lines', '', 'uniComment')
  call s:Group('/// A documentation comment.', '', 'uniDocComment')
  call s:Group('1_000_000', '', 'uniNumber')
  call s:Group('0xFF_FF', '', 'uniNumber')
  call s:Group('0b1010', '', 'uniNumber')
  call s:Group('3.14e-2', '', 'uniFloat')
  call s:Group('0', '0..10', 'uniNumber')
  call s:Group('10', '0..10', 'uniNumber')
  " a keyword after a dot or before a colon is a name
  call s:Group('type', 'type: str', 'uniField')
  call s:Group('type', 'self.type', 'uniMember')
  call s:Group('type', 'type: "name"', 'uniField')
  call s:Group('type', 'token.type', 'uniMember')
  call s:Group('any', 'fn any(self', 'uniFuncDef')
  call s:Group('any', 'token.any(', 'uniMethodCall')
  " strings and interpolation
  call s:Group('has area', '"{shape.name()} has area', 'uniString')
  call s:Group('{', '{shape.name()}', 'uniInterpolationDelimiter')
  call s:Group('shape', '{shape.name()}', 'uniInterpolation')
  call s:Group('name', '{shape.name()}', 'uniMethodCall')
  call s:Group(':.2', 'area():.2}', 'uniFormatSpec')
  call s:Group('\n', '.2}\n"', 'uniEscape')
  call s:Group('if', '"{if grid.len', 'uniConditional')
  call s:Group('full', '{ "full" }', 'uniString')
  call s:Group('else', '} else { "empty"', 'uniConditional')
  call s:Group('\{', '\{literal', 'uniEscape')
  call s:Group('literal', '\{literal', 'uniString')
  call s:Group(':>8', '{MAX_SIZE:>8}', 'uniFormatSpec')
  call s:Group(':5', '{MASK:5}', 'uniFormatSpec')
  call s:Group(':<8.2', '{RATIO:<8.2}', 'uniFormatSpec')
  call s:Group('const', 'const path', 'uniStorage')
  call s:Group('/tmp/file', 'c"/tmp/file"', 'uniCString')
  call s:Group("'\\n'", "letter = '\\n'", 'uniCharacter+uniEscape')
  call s:Group("'\"'", "quote = '\"'", 'uniCharacter')
  call s:Group('const', 'const double', 'uniStorage')
  " C interop: `@export(...)`, `extern struct`, `extern fn(...)` types
  call s:Group('@export', '@export("lib_scale")', 'uniAttribute')
  call s:Group('lib_scale', '@export("lib_scale")', 'uniString')
  call s:Group('extern', 'extern struct Vec2', 'uniStorage')
  call s:Group('struct', 'extern struct Vec2', 'uniStructure')
  call s:Group('Vec2', 'extern struct Vec2', 'uniTypeDef')
  call s:Group('extern', 'cmp: extern fn', 'uniStorage')
  call s:Group('fn', 'cmp: extern fn', 'uniKeyword')
  call s:Group('i32', '*void): i32', 'uniBuiltinType')
  call s:Group('CGRect', 'c.CGRect {', 'uniType')
  " children blocks, implicit members, constructors, modes, method values, field calls
  call s:Group('Seconds', 'fn Seconds', 'uniFuncDef')
  call s:Group('Window', 'Window("Clock")', 'uniConstructor')
  call s:Group('Divider', '        Divider', 'uniMemberValue')
  call s:Group('Stopped', '== Stopped', 'uniMemberValue')
  call s:Group('Info', '[Info, Warning]', 'uniMemberValue')
  call s:Group('Warning', '[Info, Warning]', 'uniMemberValue')
  call s:Group('Millis', 'plus(Millis', 'uniConstructor')
  call s:Group('plus', '.plus(Millis', 'uniMethodCall')
  call s:Group('Clock', 'n: i64): Clock', 'uniType')
  call s:Group('Clock', 'app: Clock, own', 'uniType')
  call s:Group('reset', 'Clock.reset', 'uniMethodValue')
  call s:Group('on_tick', 'c.on_tick(', 'uniMethodCall')
  call s:Group('mut', 'fn(mut Clock, own', 'uniModifier')
  call s:Group('own', 'own String): bool', 'uniModifier')
  call s:Group('mut', '(mut app) =>', 'uniModifier')
  call s:Group('@state', '@state ticks', 'uniAttribute')
  call s:Group('Stack', 'Stack<i64>.clear', 'uniType')
  " implicit members in a buffer of their own
  enew
  setlocal filetype=uni
  call setline(1, ['fn f(): Status {', '    const a: Align = End', '    const p = Point { x: 1 }', '    return Sent', '}', 'const s: [Shape] = []'])
  call s:Group('End', '= End', 'uniMemberValue')
  call s:Group('Sent', 'return Sent', 'uniMemberValue')
  call s:Group('Align', 'a: Align', 'uniType')
  call s:Group('Point', 'Point {', 'uniType')
  call s:Group('Shape', '[Shape]', 'uniType')
  bwipeout!

  " --- every real file: no string or interpolation is still open at the end of a line
  let s:files = []
  for dir in ['examples', 'compiler/std', 'compiler/tests/programs', 'docs/proposals/ui']
    call extend(s:files, filter(globpath(s:repo . '/' . dir, '**/*.uni', 0, 1), 'v:val !~# "/errors/\\|/draft/"'))
  endfor
  " The conformance programs; one with a `.expected` is meant not to compile.
  call extend(s:files, filter(globpath(s:repo . '/compiler/tests/conformance', '*.uni', 0, 1), '!filereadable(fnamemodify(v:val, ":r") . ".expected")'))
  let s:open = 0
  for file in s:files
    execute 'silent edit ' . fnameescape(file)
    syntax sync fromstart
    " A line inside a `"""` string is text, whatever word it starts with.
    let multi = 0
    for lnum in range(1, line('$'))
      let quotes = count(getline(lnum), '"""')
      if multi && quotes == 0 && synIDattr(synID(lnum, indent(lnum) + 1, 1), 'name') ==# 'uniMultiString'
        continue
      endif
      let multi = (multi + quotes) % 2
      if getline(lnum) =~# '^\s*\%(fn\|struct\|enum\|const\|var\|return\|import\|test\)\>' && synIDattr(synID(lnum, indent(lnum) + 1, 1), 'name') !~# '^uni\%(Keyword\|Structure\|Storage\|Statement\|Include\)$'
        let s:open += 1
        call s:Fail(file . ':' . lnum . ' starts with a keyword that is highlighted as ' . synIDattr(synID(lnum, indent(lnum) + 1, 1), 'name'))
      endif
    endfor
  endfor
  call s:Equal(s:open, 0, 'keyword-led lines highlighted as keywords in ' . len(s:files) . ' real files')

  " --- indentation: strip the indentation of well-formed files and reindent
  let s:indent_bad = 0
  let s:indent_lines = 0
  for file in [s:fixture] + s:files[0:24]
    execute 'silent edit ' . fnameescape(file)
    let want = getline(1, '$')
    silent %s/^\s\+//e
    silent normal! gg=G
    let got = getline(1, '$')
    for i in range(len(want))
      let s:indent_lines += 1
      if got[i] !=# want[i] && want[i] !~# '^\s*$'
        let s:indent_bad += 1
        if s:indent_bad <= 5
          call add(s:log, 'note indent differs at ' . fnamemodify(file, ':t') . ':' . (i + 1) . ': got ' . string(got[i]) . ', want ' . string(want[i]))
        endif
      endif
    endfor
    silent edit!
  endfor
  call add(s:log, 'note reindented ' . s:indent_lines . ' lines, ' . s:indent_bad . ' differ from the source')
  if s:indent_bad * 100 > s:indent_lines
    call s:Fail('more than 1% of reindented lines differ')
  else
    call add(s:log, 'ok   reindenting reproduces at least 99% of lines')
  endif
  execute 'silent edit ' . fnameescape(s:fixture)
  let want = getline(1, '$')
  silent %s/^\s\+//e
  silent normal! gg=G
  call s:Equal(getline(1, '$'), want, 'reindenting the fixture reproduces it')
  silent edit!

  " --- errorformat: Uni's error text fills the quickfix list
  compiler uni
  execute 'silent cgetfile ' . fnameescape(s:repo . '/examples/errors/const_assign.expected')
  let s:valid = filter(getqflist(), 'v:val.valid')
  call s:Equal(len(s:valid), 1, 'quickfix entries for const_assign.expected')
  if len(s:valid) == 1
    call s:Equal(bufname(s:valid[0].bufnr), 'examples/errors/const_assign.uni', 'quickfix file')
    call s:Equal([s:valid[0].lnum, s:valid[0].col], [3, 5], 'quickfix line and column')
    call s:Equal(s:valid[0].type, 'E', 'quickfix type')
    call s:Equal(s:valid[0].text, 'cannot assign to `total` because it is declared `const`', 'quickfix message')
  endif
catch
  call s:Fail('exception: ' . v:exception . ' at ' . v:throwpoint)
endtry

call add(s:log, s:failed == 0 ? 'PASSED' : 'FAILED: ' . s:failed)
call writefile(s:log, s:root . '/test/results.txt')
if s:failed
  cquit!
else
  qall!
endif
