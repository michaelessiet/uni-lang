;;; uni-mode.el --- Major mode for the Uni programming language -*- lexical-binding: t; -*-

;; Version: 0.1.0
;; Package-Requires: ((emacs "27.1"))
;; Keywords: languages

;;; Commentary:

;; A major mode for Uni (`.uni' files): font-lock, `//' comments, brace-based
;; indentation, imenu, `M-x compile' with Uni's error format, formatting
;; (`uni-format-buffer') and an Eglot registration for `uni lsp'.
;;
;;   (add-to-list 'load-path "/path/to/uni-lang/editors/emacs")
;;   (require 'uni-mode)

;;; Code:

(require 'compile)

(defgroup uni nil
  "Major mode for the Uni programming language."
  :group 'languages
  :prefix "uni-")

(defcustom uni-indent-offset 4
  "Number of spaces for each level of indentation in Uni code."
  :type 'integer
  :safe #'integerp)

(defcustom uni-command "uni"
  "The Uni compiler, as a program name or a path."
  :type 'string)

(defcustom uni-format-on-save nil
  "When non-nil, format the buffer with `uni-format-buffer' after saving it."
  :type 'boolean)

(defface uni-interpolation-face
  '((t :inherit font-lock-variable-name-face))
  "Face for the expression inside a string interpolation, as in \"{name}\".")

(defface uni-interpolation-delimiter-face
  '((t :inherit font-lock-builtin-face))
  "Face for the braces and the format spec of a string interpolation.")

(defface uni-escape-face
  '((t :inherit font-lock-constant-face))
  "Face for escape sequences in strings, as in \"\\n\".")

(defface uni-attribute-face
  '((t :inherit font-lock-preprocessor-face))
  "Face for attributes, as in `@inline'.")

(defface uni-function-call-face
  '((t :inherit font-lock-function-name-face))
  "Face for the name of a called function.")

(defface uni-property-face
  '((t :inherit font-lock-variable-name-face))
  "Face for a name after a dot, as in `token.type'.")

(defconst uni-keywords
  '("any" "as" "assert" "async" "await" "break" "const" "continue" "defer" "else"
    "enum" "export" "extern" "fn" "for" "if" "implements" "import" "in" "interface" "match"
    "mut" "own" "pub" "return" "shared" "struct" "test" "type" "unsafe" "var"
    "void" "weak" "while")
  "Uni's keywords, without the constants `true', `false', `null' and `self'.")

(defconst uni-constants '("true" "false" "null" "None" "self")
  "Words highlighted as constants.")

(defconst uni-builtin-types
  '("i8" "i16" "i32" "i64" "u8" "u16" "u32" "u64" "f32" "f64" "bool" "char" "str"
    "String" "List" "Map" "Set" "Box" "Result" "Task" "Mutex" "Channel" "Error" "Arena")
  "Uni's built-in types.")

(defconst uni--name-regexp "[A-Za-z_][A-Za-z0-9_]*")

(defconst uni--format-spec-regexp
  ":\\(?:[<>][0-9]+\\|[0-9]*\\)\\(?:\\.[0-9]+\\)?x?}"
  "A format spec and the brace that closes its interpolation, as in `:.2}'.")

(defvar uni-mode-syntax-table
  (let ((table (make-syntax-table)))
    (modify-syntax-entry ?/ ". 12" table)
    (modify-syntax-entry ?\n ">" table)
    (modify-syntax-entry ?\" "\"" table)
    (modify-syntax-entry ?\\ "\\" table)
    (modify-syntax-entry ?' "." table)
    (modify-syntax-entry ?_ "_" table)
    (modify-syntax-entry ?@ "'" table)
    (dolist (char '(?+ ?- ?* ?% ?& ?| ?^ ?! ?= ?< ?> ?? ?~ ?. ?: ?, ?\;))
      (modify-syntax-entry char "." table))
    table)
  "Syntax table for `uni-mode'.")

(defun uni--syntax-propertize (start end)
  "Mark character literals between START and END as strings.
Without this the quote in \\='\"\\=' would open a string."
  (goto-char start)
  (while (re-search-forward "'\\(?:[^'\\\\\n]\\|\\\\\\(?:u{[^}'\n]*}\\|.\\)\\)'" end t)
    (let ((open (match-beginning 0))
          (close (1- (match-end 0))))
      (unless (nth 8 (save-excursion (syntax-ppss open)))
        (put-text-property open (1+ open) 'syntax-table (string-to-syntax "|"))
        (put-text-property close (1+ close) 'syntax-table (string-to-syntax "|"))))))

(defun uni--in-code-p (pos)
  "Non-nil if POS is outside strings and comments."
  (not (nth 8 (save-excursion (syntax-ppss pos)))))

(defun uni--match-word (regexp limit)
  "Search for REGEXP up to LIMIT where it stands as a keyword.
A word after a dot or before a colon is a member name instead, as in
`token.type', `fn any(self)' inside a type and `Token { type: \"x\" }'."
  (let (found)
    (while (and (not found) (re-search-forward regexp limit t))
      (let ((start (match-beginning 0)))
        (unless (or (eq (char-before start) ?.)
                    (save-match-data (looking-at "[ \t]*:")))
          (setq found t))))
    found))

(defun uni--match-interpolation (limit)
  "Find the next string interpolation before LIMIT.
Group 1 is the opening brace, group 2 the expression, group 3 the format
spec if there is one, group 4 the closing brace.  Braces inside the
expression pair up, and strings inside it are skipped."
  (let (found)
    (while (and (not found) (re-search-forward "\\\\.\\|{" limit t))
      (when (and (= (- (match-end 0) (match-beginning 0)) 1)
                 (eq (nth 3 (syntax-ppss)) ?\")
                 ;; Not a C string, which has no interpolation.
                 (not (eq (char-before (nth 8 (syntax-ppss))) ?c)))
        (let ((open (1- (point)))
              (line-end (line-end-position))
              (depth 1))
          (while (and (> depth 0) (< (point) line-end))
            (let ((char (char-after)))
              (forward-char)
              (cond ((eq char ?{) (setq depth (1+ depth)))
                    ((eq char ?}) (setq depth (1- depth)))
                    ((eq char ?\")
                     ;; A string inside the expression.
                     (while (and (< (point) line-end) (not (eq (char-after) ?\")))
                       (forward-char (if (eq (char-after) ?\\) 2 1)))
                     (when (< (point) line-end) (forward-char))))))
          (when (= depth 0)
            (let* ((close (1- (point)))
                   (spec (save-excursion
                           (goto-char close)
                           (when (re-search-backward ":" open t)
                             (and (looking-at uni--format-spec-regexp)
                                  (= (match-end 0) (1+ close))
                                  (> close (1+ (point)))
                                  (point))))))
              (set-match-data
               (list open (1+ close)
                     open (1+ open)
                     (1+ open) (or spec close)
                     spec (and spec close)
                     close (1+ close)))
              (setq found t))))))
    found))

(defun uni--match-escape (limit)
  "Find the next escape sequence inside a string before LIMIT."
  (let (found)
    (while (and (not found)
                (re-search-forward "\\\\\\(?:u{[0-9a-fA-F]*}\\|.\\)" limit t))
      (when (nth 3 (save-excursion (syntax-ppss (match-beginning 0))))
        (setq found t)))
    found))

(defconst uni--member-regexp
  "\\_<[A-Z][A-Za-z0-9_]*[a-z][A-Za-z0-9_]*\\_>"
  "A PascalCase name that is not ALL_CAPS: a type, a variant or a constructor.")

(defconst uni--not-members '("None" "Some" "Ok" "Err" "String" "List" "Map" "Set" "Box" "Result"
                             "Task" "Mutex" "Channel" "Error" "Arena")
  "PascalCase names with a meaning of their own, never implicit members.")

(defun uni--parameter-list-p (open)
  "Non-nil if the `(' at OPEN holds parameters or a variant's fields.
That is a function's parameters (`fn name<T>('), a closure's (the `)'
is followed by `=>') or the fields of a variant in an enum's body."
  (save-excursion
    (goto-char open)
    (or (looking-back "\\_<fn[ \t]+[A-Za-z_][A-Za-z0-9_]*[ \t]*\\(?:<[^()\n]*>\\)?[ \t]*"
                      (line-beginning-position))
        (save-excursion
          (condition-case nil
              (progn (forward-sexp) (looking-at "[ \t]*=>"))
            (scan-error nil)))
        (and (looking-back "^[ \t]*[A-Z][A-Za-z0-9_]*" (line-beginning-position))
             (let ((brace (nth 1 (syntax-ppss open))))
               (and brace
                    (progn (goto-char brace)
                           (looking-back "\\_<enum[ \t]+[A-Z][^{}\n]*" (line-beginning-position)))))))))

(defun uni--implicit-member-p (start end)
  "Non-nil if the PascalCase name from START to END stands where a value goes.
Then it is a variant or a constructor of the type expected there (an
implicit member): `return Sent', `== Sending', `= End', `=> Other',
`align: Center', `[Info, Warning]', or a line of a children block that
is a name alone."
  (save-excursion
    (let ((after (progn (goto-char end) (skip-chars-forward " \t") (point)))
          (value-end "$\\|[]}),]\\|//"))
      (goto-char start)
      (cond
       ((looking-back "^[ \t]*" (line-beginning-position))
        (progn (goto-char after) (looking-at "$\\|//")))
       ((looking-back "\\(?:\\_<return[ \t]+\\|=>[ \t]*\\|\\(?:^\\|[^-=!<>+*/%&|^]\\)=[ \t]*\\)"
                      (line-beginning-position))
        (progn (goto-char after) (looking-at value-end)))
       ;; After `==', a `{' opens the body of an `if'.
       ((looking-back "[=!]=[ \t]*" (line-beginning-position))
        (progn (goto-char after) (looking-at "$\\|[]{}),&|]\\|//")))
       ((looking-back "\\_<[a-z_][A-Za-z0-9_]*[ \t]*:[ \t]*" (line-beginning-position))
        (let ((open (nth 1 (syntax-ppss start))))
          (and open (eq (char-after open) ?\()
               (not (uni--parameter-list-p open))
               (progn (goto-char after) (looking-at "[,)]")))))
       (t
        (let ((open (nth 1 (syntax-ppss start))))
          (and open (eq (char-after open) ?\[)
               (progn (goto-char open)
                      (looking-at "\\[\\(?:[ \t]*[A-Z][A-Za-z0-9_]*[ \t]*,\\)+[ \t]*[A-Z][A-Za-z0-9_]*[ \t]*,?[ \t]*\\]")))))))))

(defun uni--match-implicit-member (limit)
  "Find the next implicit member before LIMIT (see `uni--implicit-member-p')."
  (let (found)
    (while (and (not found) (re-search-forward uni--member-regexp limit t))
      (let ((start (match-beginning 0))
            (end (match-end 0)))
        ;; Not a type before `.', `(', `<': `Shape.Circle', `Text(...)', `List<T>'.
        (when (and (not (member (match-string 0) uni--not-members))
                   (not (eq (char-before start) ?.))
                   (save-match-data (not (looking-at "[ \t]*[.(<]")))
                   (uni--in-code-p start)
                   (save-match-data (uni--implicit-member-p start end)))
          (setq found t))))
    found))

(defun uni--match-constructor-call (limit)
  "Find the next call of a variant or constructor before LIMIT, as `Text(\"Hi\")'."
  (let (found)
    (while (and (not found) (re-search-forward (concat "\\(" uni--member-regexp "\\)(") limit t))
      (when (and (not (member (match-string 1) uni--not-members))
                 (not (eq (char-before (match-beginning 1)) ?.))
                 (uni--in-code-p (match-beginning 1)))
        (setq found t)))
    found))

(defun uni--match-method-value (limit)
  "Find the next method of a type used as a value before LIMIT.
As in `Counter.increment'; group 1 is the method's name."
  (let (found)
    (while (and (not found)
                (re-search-forward "\\_<[A-Z][A-Za-z0-9_]*\\.\\([a-z_][A-Za-z0-9_]*\\)\\_>" limit t))
      (when (and (uni--in-code-p (match-beginning 0))
                 (save-match-data (not (looking-at "[ \t]*("))))
        (setq found t)))
    found))

(defconst uni--keyword-regexp (concat "\\_<" (regexp-opt uni-keywords) "\\_>"))
(defconst uni--constant-regexp (concat "\\_<" (regexp-opt uni-constants) "\\_>"))
(defconst uni--builtin-type-regexp (concat "\\_<" (regexp-opt uni-builtin-types) "\\_>"))

(defvar uni-font-lock-keywords
  `((,(concat "@" uni--name-regexp) . 'uni-attribute-face)
    ;; `fn name': the name of a function or method, even if it is a keyword.
    (,(concat "\\_<fn\\s-+\\(" uni--name-regexp "\\)") 1 font-lock-function-name-face)
    (,(concat "\\_<\\(?:struct\\|enum\\|interface\\|type\\)\\s-+\\([A-Z][A-Za-z0-9_]*\\)")
     1 font-lock-type-face)
    ;; `Counter.increment': a method of a type used as a value.
    (uni--match-method-value 1 font-lock-function-name-face)
    ;; A name after a dot: a property or a method, never a keyword.
    (,(concat "[^.]\\.\\([a-z_][A-Za-z0-9_]*\\)\\_>(") 1 'uni-function-call-face)
    (,(concat "[^.]\\.\\([a-z_][A-Za-z0-9_]*\\)\\_>") 1 'uni-property-face)
    ((lambda (limit) (uni--match-word uni--keyword-regexp limit)) . font-lock-keyword-face)
    ((lambda (limit) (uni--match-word uni--constant-regexp limit)) . font-lock-constant-face)
    (,uni--builtin-type-regexp . font-lock-type-face)
    ;; A variant or constructor written without its type where a value goes,
    ;; and a call of one: `align: Center', `return Sent', `Text("Hi")'.
    (uni--match-implicit-member . font-lock-constant-face)
    (uni--match-constructor-call 1 'uni-function-call-face)
    ("\\_<[A-Z][A-Z0-9_]+\\_>" . font-lock-constant-face)
    ("\\_<[A-Z][A-Za-z0-9_]*\\_>" . font-lock-type-face)
    ("\\_<\\([a-z_][A-Za-z0-9_]*\\)(" 1 'uni-function-call-face)
    ;; Inside strings: escapes, and `{expr}' or `{expr:spec}'.
    (uni--match-escape 0 'uni-escape-face t)
    (uni--match-interpolation
     (1 'uni-interpolation-delimiter-face t)
     (2 'uni-interpolation-face t)
     (3 'uni-interpolation-delimiter-face t t)
     (4 'uni-interpolation-delimiter-face t)))
  "Font-lock keywords for `uni-mode'.")

;;; Indentation

(defun uni--continuation-line-p ()
  "Non-nil if the current line starts with `.', `??', `&&' or `||'."
  (save-excursion
    (back-to-indentation)
    (looking-at "\\.[^.]\\|\\?\\?\\|&&\\|||")))

(defun uni-indent-line ()
  "Indent the current line of Uni code.
Each open `{', `(' or `[' adds `uni-indent-offset'; a line that starts
with a closing bracket goes back one level; a line that continues the
statement above (it starts with `.', `??', `&&' or `||') is indented once more."
  (interactive)
  (let* ((state (save-excursion (syntax-ppss (line-beginning-position))))
         (indent
          (if (nth 3 state)
              (current-indentation)
            (save-excursion
              (back-to-indentation)
              (let ((depth (car state)))
                (while (looking-at "[]})]")
                  (setq depth (1- depth))
                  (forward-char))
                (back-to-indentation)
                (when (uni--continuation-line-p)
                  (setq depth (1+ depth)))
                (* uni-indent-offset (max depth 0))))))
         (offset (- (current-column) (current-indentation))))
    (indent-line-to indent)
    (when (> offset 0)
      (forward-char offset))))

;;; Compilation, formatting, language server

(defconst uni-compilation-error-regexp
  '(uni "^\\(?:error\\|\\(warning\\)\\)\\[[A-Z0-9]+\\]: .*\n +--> \\(.+?\\):\\([0-9]+\\):\\([0-9]+\\)$"
        2 3 4 (1))
  "How `compilation-mode' finds Uni's errors:
error[E0201]: cannot assign to `total` because it is declared `const`
  --> examples/errors/const_assign.uni:3:5")

(add-to-list 'compilation-error-regexp-alist-alist uni-compilation-error-regexp)
(add-to-list 'compilation-error-regexp-alist 'uni)

(defun uni--buffer-file ()
  "The file of the current buffer, or an error if there is none."
  (or buffer-file-name (user-error "This buffer has no file")))

(defun uni-check ()
  "Run `uni check' on the current file, with errors in a compilation buffer."
  (interactive)
  (compile (concat uni-command " check " (shell-quote-argument (uni--buffer-file)))))

(defun uni-run ()
  "Run the current file with `uni run'."
  (interactive)
  (compile (concat uni-command " run " (shell-quote-argument (uni--buffer-file)))))

(defun uni-test ()
  "Run the tests of the current file with `uni test'."
  (interactive)
  (compile (concat uni-command " test " (shell-quote-argument (uni--buffer-file)))))

(declare-function eglot-managed-p "eglot")
(declare-function eglot-format-buffer "eglot")

(defun uni-format-buffer ()
  "Format the current buffer in Uni's one canonical format.
With Eglot running in the buffer the language server does it; otherwise
the buffer is saved and `uni fmt' rewrites its file."
  (interactive)
  (if (and (fboundp 'eglot-managed-p) (eglot-managed-p))
      (eglot-format-buffer)
    (let ((file (uni--buffer-file)))
      (when (buffer-modified-p)
        (let ((uni-format-on-save nil))
          (save-buffer)))
      (with-temp-buffer
        (unless (eq 0 (call-process uni-command nil t nil "fmt" file))
          (error "`%s fmt' failed: %s" uni-command (string-trim (buffer-string)))))
      (revert-buffer t t t))))

(defun uni--after-save ()
  "Format after saving when `uni-format-on-save' is set."
  (when uni-format-on-save
    (uni-format-buffer)))

(defvar eglot-server-programs)
(with-eval-after-load 'eglot
  (add-to-list 'eglot-server-programs '(uni-mode . ("uni" "lsp"))))

;;; The mode

(defvar uni-mode-map
  (let ((map (make-sparse-keymap)))
    (define-key map (kbd "C-c C-c") #'uni-check)
    (define-key map (kbd "C-c C-r") #'uni-run)
    (define-key map (kbd "C-c C-t") #'uni-test)
    (define-key map (kbd "C-c C-f") #'uni-format-buffer)
    map)
  "Keymap for `uni-mode'.")

(defvar uni-imenu-generic-expression
  `(("Functions" ,(concat "^\\s-*\\(?:\\(?:pub\\|export\\)\\s-+\\)?\\(?:extern\\s-+\\)?\\(?:unsafe\\s-+\\)?\\(?:async\\s-+\\)?fn\\s-+\\(" uni--name-regexp "\\)") 1)
    ("Types" "^\\s-*\\(?:\\(?:pub\\|export\\)\\s-+\\)?\\(?:extern\\s-+\\)?\\(?:struct\\|enum\\|interface\\|type\\)\\s-+\\([A-Z][A-Za-z0-9_]*\\)" 1)
    ("Tests" "^test\\s-+\"\\([^\"\n]*\\)\"" 1))
  "How imenu finds the declarations of a Uni file.")

;;;###autoload
(define-derived-mode uni-mode prog-mode "Uni"
  "Major mode for editing Uni code.

\\{uni-mode-map}"
  :syntax-table uni-mode-syntax-table
  (setq-local comment-start "// ")
  (setq-local comment-end "")
  (setq-local comment-start-skip "//+\\s-*")
  (setq-local comment-use-syntax t)
  (setq-local indent-tabs-mode nil)
  (setq-local tab-width 4)
  (setq-local indent-line-function #'uni-indent-line)
  (setq-local electric-indent-chars (append '(?} ?\) ?\]) electric-indent-chars))
  (setq-local syntax-propertize-function #'uni--syntax-propertize)
  (setq-local parse-sexp-ignore-comments t)
  (setq-local font-lock-defaults '(uni-font-lock-keywords nil nil nil nil))
  (setq-local imenu-generic-expression uni-imenu-generic-expression)
  (setq-local compile-command
              (concat uni-command " check "
                      (if buffer-file-name (shell-quote-argument buffer-file-name) "")))
  (add-hook 'after-save-hook #'uni--after-save nil t))

;;;###autoload
(add-to-list 'auto-mode-alist '("\\.uni\\'" . uni-mode))

(provide 'uni-mode)

;;; uni-mode.el ends here
