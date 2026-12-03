;;; uni-mode-test.el --- Tests for uni-mode -*- lexical-binding: t; -*-

;; Run from editors/emacs:
;;   emacs --batch -L . -l ert -l test/uni-mode-test.el -f ert-run-tests-batch-and-exit

(require 'ert)
(require 'compile)
(require 'uni-mode)

(defconst uni-test-repo
  (expand-file-name "../../../" (file-name-directory (or load-file-name buffer-file-name))))

(defconst uni-test-fixture
  (expand-file-name "editors/codemirror/test/fixture.uni" uni-test-repo))

(defmacro uni-test-with-fixture (&rest body)
  "Run BODY in a fontified `uni-mode' buffer holding the shared fixture."
  `(with-temp-buffer
     (insert-file-contents uni-test-fixture)
     (uni-mode)
     (font-lock-ensure)
     ,@body))

(defun uni-test-faces (token &optional context)
  "The faces of TOKEN where it appears in CONTEXT, as a list without duplicates."
  (let ((context (or context token)))
    (goto-char (point-min))
    (search-forward context)
    (goto-char (match-beginning 0))
    (search-forward token)
    (let (faces)
      (dolist (pos (number-sequence (match-beginning 0) (1- (match-end 0))))
        (let ((face (get-text-property pos 'face)))
          (dolist (f (if (listp face) face (list face)))
            (cl-pushnew f faces))))
      (nreverse faces))))

(defun uni-test-face (token &optional context)
  "The one face of TOKEN in CONTEXT; nil if it has none."
  (let ((faces (uni-test-faces token context)))
    (should (<= (length faces) 1))
    (car faces)))

(ert-deftest uni-test-auto-mode ()
  (should (eq (cdr (assoc "\\.uni\\'" auto-mode-alist)) 'uni-mode))
  (with-temp-buffer
    (uni-mode)
    (should (derived-mode-p 'prog-mode))
    (should (equal comment-start "// "))
    (should-not indent-tabs-mode)))

(ert-deftest uni-test-keywords-types-functions ()
  (uni-test-with-fixture
   (should (eq (uni-test-face "fn" "fn main") 'font-lock-keyword-face))
   (should (eq (uni-test-face "return" "return self") 'font-lock-keyword-face))
   (should (eq (uni-test-face "export" "export fn") 'font-lock-keyword-face))
   (should (eq (uni-test-face "test" "test \"tokens") 'font-lock-keyword-face))
   (should (eq (uni-test-face "main" "fn main") 'font-lock-function-name-face))
   (should (eq (uni-test-face "describe" "fn describe") 'font-lock-function-name-face))
   (should (eq (uni-test-face "print" "print(token") 'uni-function-call-face))
   (should (eq (uni-test-face "i64" "MAX_SIZE: i64") 'font-lock-type-face))
   (should (eq (uni-test-face "Token" "struct Token") 'font-lock-type-face))
   (should (eq (uni-test-face "Shape" "T: Shape") 'font-lock-type-face))
   (should (eq (uni-test-face "MAX_SIZE" "const MAX_SIZE") 'font-lock-constant-face))
   (should (eq (uni-test-face "None" "= None") 'font-lock-constant-face))
   (should (eq (uni-test-face "true" "assert true") 'font-lock-constant-face))
   (should (eq (uni-test-face "@inline") 'uni-attribute-face))
   (should (eq (uni-test-face "Tricky lines") 'font-lock-comment-face))
   (should (eq (uni-test-face "shifted" "const shifted") nil))))

(ert-deftest uni-test-keyword-as-member-name ()
  (uni-test-with-fixture
   (should (eq (uni-test-face "type" "type: str") nil))
   (should (eq (uni-test-face "type" "self.type") 'uni-property-face))
   (should (eq (uni-test-face "type" "type: \"name\"") nil))
   (should (eq (uni-test-face "type" "token.type") 'uni-property-face))
   (should (eq (uni-test-face "any" "fn any(self") 'font-lock-function-name-face))
   (should (eq (uni-test-face "any" "token.any(") 'uni-function-call-face))))

(ert-deftest uni-test-strings-and-interpolation ()
  (uni-test-with-fixture
   (should (eq (uni-test-face "has area" "\"{shape.name()} has area") 'font-lock-string-face))
   (should (eq (uni-test-face "{" "{shape.name()}") 'uni-interpolation-delimiter-face))
   (should (eq (uni-test-face "shape.name()" "{shape.name()}") 'uni-interpolation-face))
   (should (eq (uni-test-face ":.2}" "area():.2}") 'uni-interpolation-delimiter-face))
   (should (eq (uni-test-face "\\n" ".2}\\n\"") 'uni-escape-face))
   ;; Nested braces and strings stay inside one interpolation.
   (should (eq (uni-test-face "if grid.len > 0 { \"full\" } else { \"empty\" }") 'uni-interpolation-face))
   (should (eq (uni-test-face "\\{" "\\{literal") 'uni-escape-face))
   (should (eq (uni-test-face "literal" "\\{literal") 'font-lock-string-face))
   (should (eq (uni-test-face "MAX_SIZE" "{MAX_SIZE:>8}") 'uni-interpolation-face))
   (should (eq (uni-test-face ":>8" "{MAX_SIZE:>8}") 'uni-interpolation-delimiter-face))
   (should (eq (uni-test-face ":5" "{MASK:5}") 'uni-interpolation-delimiter-face))
   (should (eq (uni-test-face ":<8.2" "{RATIO:<8.2}") 'uni-interpolation-delimiter-face))
   ;; The string ends where it should.
   (should (eq (uni-test-face "const" "const path") 'font-lock-keyword-face))
   (should (eq (uni-test-face "/tmp/file" "c\"/tmp/file\"") 'font-lock-string-face))
   (should (equal (uni-test-faces "'\\n'" "letter = '\\n'") '(font-lock-string-face uni-escape-face)))
   (should (eq (uni-test-face "'\"'" "quote = '\"'") 'font-lock-string-face))
   (should (eq (uni-test-face "const" "const double") 'font-lock-keyword-face))))

(defun uni-test-reindent (file)
  "Strip the indentation of FILE, indent it again, and count the lines that differ."
  (with-temp-buffer
    (insert-file-contents file)
    (let ((want (split-string (buffer-string) "\n"))
          (differ 0))
      (uni-mode)
      (goto-char (point-min))
      (while (re-search-forward "^[ \t]+" nil t)
        (replace-match ""))
      (indent-region (point-min) (point-max))
      (let ((got (split-string (buffer-string) "\n")))
        (cl-mapc (lambda (g w)
                   (unless (or (string= g w) (string-match-p "\\`[ \t]*\\'" w))
                     (setq differ (1+ differ))))
                 got want))
      (cons differ (length want)))))

(ert-deftest uni-test-indentation ()
  (should (equal (car (uni-test-reindent uni-test-fixture)) 0))
  (let ((differ 0) (lines 0) (files 0))
    (dolist (file (seq-take (directory-files (expand-file-name "examples" uni-test-repo) t "\\.uni\\'") 25))
      (let ((result (uni-test-reindent file)))
        (setq differ (+ differ (car result))
              lines (+ lines (cdr result))
              files (1+ files))))
    (message "reindented %d lines of %d example files, %d differ" lines files differ)
    (should (< (* differ 100) lines))))

(ert-deftest uni-test-comments ()
  (with-temp-buffer
    (uni-mode)
    (insert "fn main() {}\n")
    (comment-region (point-min) (point-max))
    (should (equal (buffer-string) "// fn main() {}\n"))
    (uncomment-region (point-min) (point-max))
    (should (equal (buffer-string) "fn main() {}\n"))))

(ert-deftest uni-test-compilation-regexp ()
  (with-temp-buffer
    (insert-file-contents (expand-file-name "examples/errors/const_assign.expected" uni-test-repo))
    (let ((regexp (nth 1 uni-compilation-error-regexp)))
      (goto-char (point-min))
      (should (re-search-forward regexp nil t))
      (should (equal (match-string 2) "examples/errors/const_assign.uni"))
      (should (equal (match-string 3) "3"))
      (should (equal (match-string 4) "5"))
      (should-not (match-string 1))))
  (should (memq 'uni compilation-error-regexp-alist))
  ;; The real thing: compilation-mode finds the error and its place.
  (with-temp-buffer
    (insert-file-contents (expand-file-name "examples/errors/const_assign.expected" uni-test-repo))
    (let ((compilation-error-regexp-alist '(uni))
          (inhibit-read-only t))
      (compilation-mode)
      (compilation-parse-errors (point-min) (point-max))
      (goto-char (point-min))
      (let ((message (get-text-property (text-property-not-all (point-min) (point-max) 'compilation-message nil)
                                        'compilation-message)))
        (should message)
        (should (equal (caar (compilation--loc->file-struct (compilation--message->loc message)))
                       "examples/errors/const_assign.uni"))
        (should (equal (compilation--loc->line (compilation--message->loc message)) 3))))))

(ert-deftest uni-test-eglot-registration ()
  (skip-unless (require 'eglot nil t))
  (should (equal (cdr (assq 'uni-mode eglot-server-programs)) '("uni" "lsp"))))

(ert-deftest uni-test-imenu ()
  (uni-test-with-fixture
   (let* ((index (funcall imenu-create-index-function))
          (functions (mapcar #'car (cdr (assoc "Functions" index))))
          (types (mapcar #'car (cdr (assoc "Types" index)))))
     (should (member "main" functions))
     (should (member "describe" functions))
     (should (member "Token" types))
     (should (member "scale" functions))
     (should (member "sort" functions))
     (should (member "Vec2" types)))))

(ert-deftest uni-test-c-interop ()
  (uni-test-with-fixture
   (should (eq (uni-test-face "@export" "@export(\"lib_scale\")") 'uni-attribute-face))
   (should (eq (uni-test-face "lib_scale" "@export(\"lib_scale\")") 'font-lock-string-face))
   (should (eq (uni-test-face "extern" "extern struct Vec2") 'font-lock-keyword-face))
   (should (eq (uni-test-face "struct" "extern struct Vec2") 'font-lock-keyword-face))
   (should (eq (uni-test-face "Vec2" "extern struct Vec2") 'font-lock-type-face))
   (should (eq (uni-test-face "sort" "extern fn sort") 'font-lock-function-name-face))
   (should (eq (uni-test-face "extern" "cmp: extern fn") 'font-lock-keyword-face))
   (should (eq (uni-test-face "fn" "cmp: extern fn") 'font-lock-keyword-face))
   (should (eq (uni-test-face "i32" "*void): i32") 'font-lock-type-face))
   (should (eq (uni-test-face "CGRect" "c.CGRect {") 'font-lock-type-face))))

(ert-deftest uni-test-implicit-members-and-constructors ()
  (uni-test-with-fixture
   (should (eq (uni-test-face "Seconds" "fn Seconds") 'font-lock-function-name-face))
   (should (eq (uni-test-face "Window" "Window(\"Clock\")") 'uni-function-call-face))
   (should (eq (uni-test-face "Center" "align: Center") 'font-lock-constant-face))
   (should (eq (uni-test-face "Divider" "        Divider") 'font-lock-constant-face))
   (should (eq (uni-test-face "Stopped" "== Stopped") 'font-lock-constant-face))
   (should (eq (uni-test-face "Info" "[Info, Warning]") 'font-lock-constant-face))
   (should (eq (uni-test-face "Warning" "[Info, Warning]") 'font-lock-constant-face))
   (should (eq (uni-test-face "Millis" "plus(Millis") 'uni-function-call-face))
   (should (eq (uni-test-face "plus" ".plus(Millis") 'uni-function-call-face))
   (should (eq (uni-test-face "Clock" "n: i64): Clock") 'font-lock-type-face))
   (should (eq (uni-test-face "Clock" "app: Clock, own") 'font-lock-type-face)))
  ;; The types of parameters, closure parameters and a variant's fields stay types.
  (with-temp-buffer
    (insert "fn f(s: Status, n: Note): Status {\n    const a: Align = End\n"
            "    const p = Point { x: 1 }\n    return Sent\n}\n"
            "enum E {\n    Pair(first: Point, second: Point)\n}\n"
            "const g = (mut s: Counter, own t: String) => s.name = t\n"
            "const s: [Shape] = []\n")
    (uni-mode)
    (font-lock-ensure)
    (dolist (case '(("Note" . font-lock-type-face) ("Align" . font-lock-type-face)
                    ("End" . font-lock-constant-face) ("Point {" . font-lock-type-face)
                    ("Sent" . font-lock-constant-face) ("Point," . font-lock-type-face)
                    ("Point)" . font-lock-type-face) ("Counter" . font-lock-type-face)
                    ("Shape" . font-lock-type-face)))
      (goto-char (point-min))
      (search-forward (car case))
      (should (equal (list (car case) (get-text-property (match-beginning 0) 'face))
                     (list (car case) (cdr case)))))))

(ert-deftest uni-test-modes-method-values-field-calls ()
  (uni-test-with-fixture
   (should (eq (uni-test-face "@state" "@state ticks") 'uni-attribute-face))
   (should (eq (uni-test-face "mut" "fn(mut Clock, own") 'font-lock-keyword-face))
   (should (eq (uni-test-face "own" "own String): bool") 'font-lock-keyword-face))
   (should (eq (uni-test-face "mut" "(mut app) =>") 'font-lock-keyword-face))
   (should (eq (uni-test-face "own" "own why") 'font-lock-keyword-face))
   (should (eq (uni-test-face "reset" "Clock.reset") 'font-lock-function-name-face))
   (should (eq (uni-test-face "on_tick" "c.on_tick(") 'uni-function-call-face))))

(ert-deftest uni-test-new-syntax-files ()
  ;; The conformance programs that compile and the interface proposal's examples
  ;; fontify, and their `fn', `struct' and `return' keep their faces.
  (let ((files (append (directory-files (expand-file-name "docs/proposals/ui" uni-test-repo) t "\\.uni\\'")
                       (seq-remove (lambda (f) (file-exists-p (concat (file-name-sans-extension f) ".expected")))
                                   (directory-files (expand-file-name "compiler/tests/conformance" uni-test-repo)
                                                    t "\\.uni\\'")))))
    (should (> (length files) 20))
    (dolist (file files)
      (with-temp-buffer
        (insert-file-contents file)
        (uni-mode)
        (font-lock-ensure)
        (goto-char (point-min))
        (while (re-search-forward "^[ \t]*\\(fn\\|struct\\|return\\)\\_>" nil t)
          (should (equal (list file (line-number-at-pos) (get-text-property (match-beginning 1) 'face))
                         (list file (line-number-at-pos) 'font-lock-keyword-face))))))
    (message "fontified %d files" (length files))))

;;; uni-mode-test.el ends here
