# Uni for Rouge

`uni.rb` is a Rouge lexer: class `Rouge::Lexers::Uni`, tag `uni`, files `*.uni`. Rouge
colours code in Jekyll, GitLab and Asciidoctor.

## Use

```ruby
require "rouge"
require "/path/to/uni-lang/editors/rouge/uni.rb"

html = Rouge::Formatters::HTML.new.format(Rouge::Lexers::Uni.new.lex(source))
```

From the command line: `rougify highlight -r ./uni.rb -l uni main.uni`.

In Jekyll, put `uni.rb` in `_plugins/`; fenced blocks marked `uni` are then highlighted.
In Asciidoctor: `asciidoctor -r ./uni.rb -a source-highlighter=rouge doc.adoc`.
GitLab uses the Rouge it ships, so the lexer has to be accepted into Rouge itself first.

## What it marks

The same as `../pygments`, with Rouge's token names: keywords, built-in types, class,
constant and function names, attributes, numbers, characters, comments, strings with
escapes, and interpolations lexed as code with nested braces and a format spec.

## Test

```sh
gem install rouge
ruby test/uni_test.rb
```

lexes every real `.uni` file with no `Error` token, checks token types on the shared
fixture (`../codemirror/test/fixture.uni`), and checks that Rouge finds the lexer by tag,
file name and MIME type. Tested with Rouge 5.1; not tried inside Jekyll or Asciidoctor.
