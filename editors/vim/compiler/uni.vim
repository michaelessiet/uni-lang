" Vim compiler file
" Compiler: uni check

if exists("current_compiler")
  finish
endif
let current_compiler = "uni"

if exists(":CompilerSet") != 2
  command -nargs=* CompilerSet setlocal <args>
endif

let s:cpo_save = &cpo
set cpo&vim

CompilerSet makeprg=uni\ check\ %:S

" error[E0201]: cannot assign to `total` because it is declared `const`
"   --> examples/errors/const_assign.uni:3:5
"    |
"  3 |     total += 5
" fix: change `const` to `var` on line 2
CompilerSet errorformat=
      \%Eerror[%*[A-Z0-9]]:\ %m,
      \%Wwarning[%*[A-Z0-9]]:\ %m,
      \%Z\ %#-->\ %f:%l:%c,
      \%-G%.%#

let &cpo = s:cpo_save
unlet s:cpo_save
