" Vim filetype plugin
" Language: Uni

if exists("b:did_ftplugin")
  finish
endif
let b:did_ftplugin = 1

let s:cpo_save = &cpo
set cpo&vim

setlocal comments=:///,://!,://
setlocal commentstring=//\ %s
setlocal formatoptions-=t formatoptions+=croql
setlocal shiftwidth=4 softtabstop=4 expandtab
setlocal suffixesadd=.uni
setlocal includeexpr=substitute(v:fname,'\\.','/','g')
setlocal include=^\\s*import\\s\\+\\%(pkg\\s\\+\\)\\=

" `:make` runs `uni check` on the file and fills the quickfix list.
if !exists("current_compiler")
  compiler uni
endif

let b:undo_ftplugin = "setlocal comments< commentstring< formatoptions< shiftwidth< softtabstop< expandtab< suffixesadd< includeexpr< include< makeprg< errorformat<"

let &cpo = s:cpo_save
unlet s:cpo_save
