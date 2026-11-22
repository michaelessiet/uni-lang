# Uni for Emacs

`uni-mode.el` is a major mode for `.uni` files, derived from `prog-mode`:

- font-lock: keywords, types, constants, function names, attributes, comments, strings
  with escapes and `{interpolation}`;
- `//` comments (`M-;`), indentation by brackets with four spaces, imenu;
- `C-c C-c` `uni check`, `C-c C-r` `uni run`, `C-c C-t` `uni test`, with Uni's errors
  clickable in the compilation buffer;
- `C-c C-f` `uni-format-buffer`: through the language server when Eglot manages the
  buffer, otherwise by saving and running `uni fmt` on the file. Set `uni-format-on-save`
  to format on every save;
- Eglot knows `uni lsp` for `uni-mode` once `uni-mode` is loaded.

## Install

```elisp
(add-to-list 'load-path "/path/to/uni-lang/editors/emacs")
(require 'uni-mode)
(add-hook 'uni-mode-hook #'eglot-ensure)   ; optional: the language server
```

`uni-mode` registers itself with Eglot as
`(add-to-list 'eglot-server-programs '(uni-mode . ("uni" "lsp")))`. With lsp-mode instead:

```elisp
(with-eval-after-load 'lsp-mode
  (add-to-list 'lsp-language-id-configuration '(uni-mode . "uni"))
  (lsp-register-client
   (make-lsp-client :new-connection (lsp-stdio-connection '("uni" "lsp"))
                    :activation-fn (lsp-activate-on "uni")
                    :server-id 'uni-lsp)))
(add-hook 'uni-mode-hook #'lsp-deferred)
```

Options: `uni-indent-offset` (4), `uni-command` (`"uni"`), `uni-format-on-save` (nil).

## Limits

A keyword after a dot or before a colon is not coloured as a keyword. Inside a string,
`{expr}` gets one face for the whole expression rather than being coloured as code.
Emacs finds strings by its syntax table, which does not know about interpolation: in
`"{if ok { "yes" } else { "no" }}"` it sees three strings. The interpolation face covers
that case, and the string still ends at the right quote.

## Test

```sh
emacs --batch -L . --eval '(setq byte-compile-error-on-warn t)' -f batch-byte-compile uni-mode.el
emacs --batch -L . -l ert -l test/uni-mode-test.el -f ert-run-tests-batch-and-exit
```

The first must print no warning. The ERT tests check faces on the shared fixture
(`../codemirror/test/fixture.uni`), reindent 24 example files from nothing, and check
comments, imenu, the compilation regexp on `examples/errors/const_assign.expected` and the
Eglot registration. Tested with Emacs 29.3. Not tested: a live Eglot session, and the
lsp-mode snippet.
