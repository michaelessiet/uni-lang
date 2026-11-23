" Vim indent file
" Language: Uni

if exists("b:did_indent")
  finish
endif
let b:did_indent = 1

setlocal indentexpr=GetUniIndent(v:lnum)
setlocal indentkeys=0{,0},0),0],!^F,o,O,0=else,0.
setlocal autoindent nosmartindent nocindent

let b:undo_indent = "setlocal indentexpr< indentkeys< autoindent< smartindent< cindent<"

if exists("*GetUniIndent")
  finish
endif

let s:cpo_save = &cpo
set cpo&vim

" Whether the character at this position is in a string or a comment.
function! s:Skip(lnum, col) abort
  return synIDattr(synID(a:lnum, a:col, 1), "name") =~? 'string\|comment\|character\|escape'
endfunction

" The line without its trailing comment, strings and character literals blanked.
function! s:Code(lnum) abort
  let line = getline(a:lnum)
  let out = ''
  let i = 0
  while i < strlen(line)
    if s:Skip(a:lnum, i + 1)
      if line[i : i + 1] ==# '//'
        break
      endif
      let out .= ' '
    else
      let out .= line[i]
    endif
    let i += 1
  endwhile
  return out
endfunction

" How many brackets the line opens minus how many it closes after its leading closers.
function! s:Net(code) abort
  let body = substitute(a:code, '^\s*[})\]]*', '', '')
  let opens = strlen(substitute(body, '[^{(\[]', '', 'g'))
  let closes = strlen(substitute(body, '[^})\]]', '', 'g'))
  return opens - closes
endfunction

function! GetUniIndent(lnum) abort
  let prev = prevnonblank(a:lnum - 1)
  if prev == 0
    return 0
  endif
  " Skip back over comment lines and continuation lines to the statement's start.
  let prevcode = s:Code(prev)
  while prev > 1 && prevcode =~# '^\s*$'
    let prev = prevnonblank(prev - 1)
    if prev == 0
      return 0
    endif
    let prevcode = s:Code(prev)
  endwhile

  let ind = indent(prev)
  let sw = shiftwidth()
  let line = getline(a:lnum)

  " A line that starts with `.`, `??`, `&&` or `||` continues the statement above.
  let continues = line =~# '^\s*\%(\.\.\@!\|??\|&&\|||\)'
  let prev_continues = prevcode =~# '^\s*\%(\.\.\@!\|??\|&&\|||\)'
  if prev_continues
    let ind -= sw
  endif

  let net = s:Net(prevcode)
  if net > 0
    let ind += sw
  elseif net < 0
    let ind -= sw
  endif

  " Closing brackets at the start of this line go back one level each.
  let closers = strlen(matchstr(line, '^\s*\zs[})\]]\+'))
  if closers > 0
    let ind -= sw
  endif
  if continues
    let ind += sw
  endif
  return ind < 0 ? 0 : ind
endfunction

let &cpo = s:cpo_save
unlet s:cpo_save
