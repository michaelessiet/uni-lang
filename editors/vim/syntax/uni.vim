" Vim syntax file
" Language: Uni

if exists("b:current_syntax")
  finish
endif

let s:cpo_save = &cpo
set cpo&vim

syn case match

" Names. Later items win over earlier ones that start at the same place, so
" the order here matters: plain calls, then keywords, then member names.
syn match uniFuncCall "\<\l\w*\ze("
syn match uniType "\<\u\w*\>"
syn match uniConstant "\<\u[A-Z0-9_]\+\>"

" Keywords are matches, not `syn keyword`, so that a keyword after a dot or
" before a colon can be a plain name: `token.type`, `Token { type: "x" }`.
syn match uniConditional "\<\%(if\|else\|match\)\>"
syn match uniRepeat "\<\%(while\|for\|in\)\>"
syn match uniStatement "\<\%(break\|continue\|return\|defer\|await\|assert\)\>"
syn match uniKeyword "\<fn\>" nextgroup=uniFuncDef skipwhite
syn match uniStructure "\<\%(struct\|enum\|interface\|type\)\>" nextgroup=uniTypeDef skipwhite
syn match uniStorage "\<\%(const\|var\|test\|extern\)\>"
syn match uniModifier "\<\%(pub\|export\|mut\|own\|shared\|weak\|unsafe\|async\|any\|implements\|as\)\>"
syn match uniInclude "\<import\>"
syn match uniBoolean "\<\%(true\|false\)\>"
syn match uniNull "\<\%(null\|None\)\>"
syn match uniSelf "\<self\>"
syn match uniBuiltinType "\<\%(i8\|i16\|i32\|i64\|u8\|u16\|u32\|u64\|f32\|f64\|bool\|char\|str\|void\|String\|List\|Map\|Set\|Box\|Result\|Task\|Mutex\|Channel\|Error\|Arena\)\>"
syn match uniBuiltinFunc "\<\%(Some\|Ok\|Err\)\>"

syn match uniFuncDef "\h\w*" contained

" A variant or constructor written without its type where a value goes
" (implicit members): `return Sent`, `== Sending`, `= End`, `=> Other`,
" `[Info, Warning]`, and a line of a children block that is a name alone. A
" member is PascalCase, not ALL_CAPS, and not a name with a meaning of its own.
let s:member = '\%(\%(None\|Some\|Ok\|Err\|String\|List\|Map\|Set\|Box\|Result\|Task\|Mutex\|Channel\|Error\|Arena\)\>\)\@!\u\w*\l\w*\>'
let s:end = '\ze\s*\%($\|[}),]\|//\)'
execute 'syn match uniMemberValue "\%(\<return\s\+\|=>\s*\|\%(^\|[^=!<>+\-*/%&|^]\)=\s*\)\@<=' . s:member . s:end . '"'
" After `==`, a `{` opens the body of an `if`.
execute 'syn match uniMemberValue "\%([=!]=\s*\)\@<=' . s:member . '\ze\s*\%($\|[{}),&|]\|//\)"'
execute 'syn match uniMemberValue "\%(^\s*\)\@<=' . s:member . '\ze\s*\%(//.*\)\=$"'
execute 'syn match uniMemberValue "\%(\[\%(\s*\u\w*\s*,\)*\s*\)\@<=' . s:member . '\ze\%(\s*,\s*\u\w*\)\+\s*,\=\s*]"'
execute 'syn match uniMemberValue "\%(\[\%(\s*\u\w*\s*,\)\+\s*\)\@<=' . s:member . '\ze\s*,\=\s*]"'
" `Text("Hi")`, `Seconds(5)`: a call of a variant or constructor.
execute 'syn match uniConstructor "\<' . s:member . '\ze("'
syn match uniTypeDef "\u\w*" contained

" A member starts at its dot, so it is found before the keyword rules look
" at the name. `hs=s+1` leaves the dot itself unhighlighted.
syn match uniMember "\.\@1<!\.\l\w*"hs=s+1
syn match uniMethodCall "\.\@1<!\.\l\w*\ze("hs=s+1
" `Counter.increment`: a method of a type used as a value.
syn match uniMethodValue "\%(\<\u\w*\)\@<=\.\l\w*\>\%(\s*(\)\@!"hs=s+1
syn match uniField "\<\%(any\|as\|assert\|async\|await\|break\|const\|continue\|defer\|else\|enum\|export\|extern\|fn\|for\|if\|implements\|import\|in\|interface\|match\|mut\|own\|pub\|return\|shared\|struct\|test\|type\|unsafe\|var\|void\|weak\|while\)\>\ze[ \t]*:"

syn match uniOperator "=>\|??\|&&\|||\|\.\.=\=\|<<=\=\|>>=\=\|[-+*]%\|[-+*/%&|^!=<>]=\=\|[~?]"
syn match uniAttribute "@\h\w*"

syn match uniNumber "\<\d[0-9_]*\>"
syn match uniNumber "\<0[xX][0-9a-fA-F_]\+\>"
syn match uniNumber "\<0[bB][01_]\+\>"
syn match uniNumber "\<0[oO][0-7_]\+\>"
syn match uniFloat "\<\d[0-9_]*\.\d[0-9_]*\%([eE][+-]\=\d\+\)\=\>"
syn match uniFloat "\<\d[0-9_]*[eE][+-]\=\d\+\>"

" Strings. `{expr}` and `{expr:spec}` hold code; braces inside pair up, as in
" "{if ok { "yes" } else { "no" }}". A string ends with its line.
syn match uniEscape contained "\\\%(u{\x*}\|.\)"
syn region uniString start=+"+ end=+"+ end=+$+ contains=uniEscape,uniInterpolation,@Spell
syn region uniCString start=+\<c"+ end=+"+ end=+$+ contains=uniEscape
" A multi-line string runs to the next three quotes.
syn region uniMultiString start=+"""+ end=+"""+ contains=uniEscape,uniInterpolation,@Spell
syn region uniInterpolation matchgroup=uniInterpolationDelimiter start="{" end="}" end="$" contained contains=@uniCode,uniFormatSpec
syn match uniFormatSpec contained ":\%([<>.x0-9]\)\@=\%([<>]\d\+\|\d*\)\%(\.\d\+\)\=x\=}\@="
syn match uniCharacter "'\%([^'\\]\|\\\%(u{\x*}\|.\)\)'" contains=uniEscape

syn keyword uniTodo contained TODO FIXME XXX NOTE
syn match uniComment "//.*$" contains=uniTodo,@Spell
syn match uniDocComment "//[/!].*$" contains=uniTodo,@Spell

syn region uniBlock start="{" end="}" transparent fold

" Everything that can stand in an expression, for interpolations.
syn cluster uniCode contains=uniFuncCall,uniType,uniMemberValue,uniConstructor,uniMethodValue,uniConstant,uniConditional,uniRepeat,uniStatement,uniKeyword,uniStructure,uniStorage,uniModifier,uniInclude,uniBoolean,uniNull,uniSelf,uniBuiltinType,uniBuiltinFunc,uniMember,uniMethodCall,uniField,uniOperator,uniAttribute,uniNumber,uniFloat,uniString,uniCString,uniCharacter,uniBlock

syn sync minlines=200

hi def link uniConditional Conditional
hi def link uniRepeat Repeat
hi def link uniStatement Statement
hi def link uniKeyword Keyword
hi def link uniStructure Structure
hi def link uniStorage StorageClass
hi def link uniModifier StorageClass
hi def link uniInclude Include
hi def link uniBoolean Boolean
hi def link uniNull Constant
hi def link uniSelf Identifier
hi def link uniBuiltinType Type
hi def link uniBuiltinFunc Function
hi def link uniType Type
hi def link uniTypeDef Type
hi def link uniConstant Constant
hi def link uniFuncDef Function
hi def link uniFuncCall Function
hi def link uniConstructor Function
hi def link uniMethodValue Function
hi def link uniMemberValue Constant
hi def link uniMethodCall Function
hi def link uniMember Identifier
hi def link uniField Identifier
hi def link uniOperator Operator
hi def link uniAttribute PreProc
hi def link uniNumber Number
hi def link uniFloat Float
hi def link uniString String
hi def link uniCString String
hi def link uniMultiString String
hi def link uniCharacter Character
hi def link uniEscape SpecialChar
hi def link uniInterpolationDelimiter Special
hi def link uniFormatSpec Special
hi def link uniComment Comment
hi def link uniDocComment SpecialComment
hi def link uniTodo Todo

let b:current_syntax = "uni"

let &cpo = s:cpo_save
unlet s:cpo_save
