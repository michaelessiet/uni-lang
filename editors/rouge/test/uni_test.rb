# frozen_string_literal: true

# Tests for the Uni Rouge lexer. Run: ruby test/uni_test.rb

require 'minitest/autorun'
require 'rouge'
require_relative '../uni'

REPO = File.expand_path('../../..', __dir__)
FIXTURE = File.read(File.join(REPO, 'editors/codemirror/test/fixture.uni'), encoding: 'utf-8')

def uni_files
  files = %w(examples compiler/std compiler/tests/programs docs/proposals/ui).flat_map do |dir|
    Dir.glob(File.join(REPO, dir, '**/*.uni')).sort
  end.reject { |path| path.include?('/errors/') || path.include?('/draft/') }
  # The conformance programs; one with a `.expected` is meant not to compile.
  files + Dir.glob(File.join(REPO, 'compiler/tests/conformance/*.uni')).sort.reject do |path|
    File.exist?(path.sub(/\.uni\z/, '.expected'))
  end
end

class UniLexerTest < Minitest::Test
  include Rouge::Token::Tokens

  def lex(text)
    Rouge::Lexers::Uni.new.lex(text).to_a
  end

  def fixture_tokens
    @@fixture_tokens ||= begin
      pos = 0
      lex(FIXTURE).map do |type, value|
        entry = [pos, type, value]
        pos += value.length
        entry
      end
    end
  end

  # The type of the token that holds `token` where it appears in `context`.
  def token_at(token, context = token)
    start = FIXTURE.index(context) + context.index(token)
    found = fixture_tokens.find { |pos, _, value| pos <= start && pos + value.length >= start + token.length }
    flunk "#{token.inspect} is split over several tokens" unless found
    found[1]
  end

  def test_real_files_have_no_error_tokens
    files = uni_files
    assert_operator files.length, :>=, 90
    files.each do |path|
      text = File.read(path, encoding: 'utf-8')
      tokens = lex(text)
      assert_equal text, tokens.map(&:last).join, path
      assert_empty tokens.select { |type, _| type == Error }, path
      tokens.each do |type, value|
        refute_includes value, "\n", path if type == Str::Double
      end
    end
    puts "lexed #{files.length} files with no Error tokens"
  end

  def test_registration
    assert_equal Rouge::Lexers::Uni, Rouge::Lexer.find('uni')
    assert_equal Rouge::Lexers::Uni, Rouge::Lexer.guess_by_filename('main.uni')
    assert_equal Rouge::Lexers::Uni, Rouge::Lexer.guess_by_mimetype('text/x-uni')
    html = Rouge::Formatters::HTML.new.format(Rouge::Lexers::Uni.new.lex('fn main() { print("hi {name}") }'))
    assert_includes html, '<span class="kd">fn</span>'
    assert_includes html, '<span class="si">{</span>'
  end

  def test_keywords_types_functions
    assert_equal Keyword::Declaration, token_at('fn', 'fn main')
    assert_equal Keyword, token_at('return', 'return self')
    assert_equal Keyword, token_at('export', 'export fn')
    assert_equal Keyword::Declaration, token_at('test', 'test "tokens')
    assert_equal Keyword::Namespace, token_at('import', 'import util')
    assert_equal Keyword::Namespace, token_at('link', 'link "m"')
    assert_equal Name::Namespace, token_at('util', 'import util')
    assert_equal Name::Function, token_at('main', 'fn main')
    assert_equal Name::Function, token_at('print', 'print(token')
    assert_equal Keyword::Type, token_at('i64', 'MAX_SIZE: i64')
    assert_equal Name::Class, token_at('Token', 'struct Token')
    assert_equal Name::Class, token_at('Shape', 'T: Shape')
    assert_equal Name::Constant, token_at('MAX_SIZE', 'const MAX_SIZE')
    assert_equal Keyword::Constant, token_at('None', '= None')
    assert_equal Keyword::Constant, token_at('true', 'assert true')
    assert_equal Name::Builtin::Pseudo, token_at('self', 'self.type')
  end

  def test_keyword_as_member_name
    assert_equal Name, token_at('type', 'type: str')
    assert_equal Name::Attribute, token_at('type', 'self.type')
    assert_equal Name, token_at('type', 'type: "name"')
    assert_equal Name::Attribute, token_at('type', 'token.type')
    assert_equal Name::Function, token_at('any', 'fn any(self')
    assert_equal Name::Function, token_at('any', 'token.any(')
  end

  def test_strings_interpolation_escapes
    assert_equal Str::Double, token_at('has area', '"{shape.name()} has area')
    assert_equal Str::Interpol, token_at('{', '{shape.name()}')
    assert_equal Name, token_at('shape', '{shape.name()}')
    assert_equal Name::Function, token_at('name', '{shape.name()}')
    assert_equal Str::Interpol, token_at(':.2', 'area():.2}')
    assert_equal Str::Escape, token_at('\\n', '.2}\\n"')
    assert_equal Keyword, token_at('if', '"{if grid.len')
    assert_equal Str::Double, token_at('full', '{ "full" }')
    assert_equal Keyword, token_at('else', '} else { "empty"')
    assert_equal Str::Escape, token_at('\\{', '\\{literal')
    assert_equal Str::Double, token_at('literal', '\\{literal')
    assert_equal Str::Interpol, token_at(':>8', '{MAX_SIZE:>8}')
    assert_equal Str::Interpol, token_at(':5', '{MASK:5}')
    assert_equal Str::Interpol, token_at(':<8.2', '{RATIO:<8.2}')
    assert_equal Keyword::Declaration, token_at('const', 'const path')
    assert_equal Str::Double, token_at('/tmp/file', 'c"/tmp/file"')
    assert_equal Str::Char, token_at("'\\n'", "letter = '\\n'")
    assert_equal Str::Char, token_at("'\"'", "quote = '\"'")
    assert_equal Keyword::Declaration, token_at('const', 'const double')
  end

  def test_comments_numbers_attributes
    assert_equal Comment::Single, token_at('// Tricky lines')
    assert_equal Num::Integer, token_at('1_000_000')
    assert_equal Num::Hex, token_at('0xFF_FF')
    assert_equal Num::Bin, token_at('0b1010')
    assert_equal Num::Oct, token_at('0o17')
    assert_equal Num::Float, token_at('3.14e-2')
    assert_equal Num::Integer, token_at('0', '0..10')
    assert_equal Num::Integer, token_at('10', '0..10')
    assert_equal Name::Decorator, token_at('@inline')
  end

  def test_c_interop
    assert_equal Name::Decorator, token_at('@export', '@export("lib_scale")')
    assert_equal Str::Double, token_at('lib_scale', '@export("lib_scale")')
    assert_equal Keyword::Declaration, token_at('extern', 'extern struct Vec2')
    assert_equal Name::Class, token_at('Vec2', 'extern struct Vec2')
    assert_equal Keyword::Declaration, token_at('extern', 'cmp: extern fn')
    assert_equal Keyword::Declaration, token_at('fn', 'cmp: extern fn')
    assert_equal Keyword::Type, token_at('i32', '*void): i32')
    assert_equal Name::Class, token_at('CGRect', 'c.CGRect {')
  end

  def test_children_blocks_implicit_members_constructors
    assert_equal Name::Function, token_at('Seconds', 'fn Seconds')
    assert_equal Name::Class, token_at('Window', 'Window("Clock")')
    assert_equal Name::Constant, token_at('Center', 'align: Center')
    assert_equal Name::Constant, token_at('Divider', '        Divider')
    assert_equal Name::Constant, token_at('Stopped', '== Stopped')
    assert_equal Name::Constant, token_at('Info', '[Info, Warning]')
    assert_equal Name::Constant, token_at('Warning', '[Info, Warning]')
    assert_equal Name::Function, token_at('plus', '.plus(Millis')
    assert_equal Name::Class, token_at('Clock', 'n: i64): Clock')
  end

  def test_types_of_parameters_and_fields_stay_types
    text = "fn f(s: Status, n: Note): Status {\n    const a: Align = End\n    return Sent\n}\n" \
           "enum E {\n    Pair(first: Point, second: Point)\n}\n" \
           "const g = (mut s: Counter, own t: String) => s.name = t\n"
    tokens = lex(text)
    kind = ->(name) { tokens.find { |_, value| value == name }[0] }
    %w(Status Note Align Point Counter).each { |name| assert_equal Name::Class, kind.(name), name }
    assert_equal Name::Constant, kind.('End')
    assert_equal Name::Constant, kind.('Sent')
    assert_equal [Name::Class, Name::Class], tokens.select { |_, value| value == 'Point' }.map(&:first)
  end

  def test_modes_method_values_field_calls_attributes
    assert_equal Name::Decorator, token_at('@state', '@state ticks')
    assert_equal Keyword, token_at('mut', 'fn(mut Clock, own')
    assert_equal Keyword, token_at('own', 'own String): bool')
    assert_equal Keyword, token_at('mut', '(mut app) =>')
    assert_equal Keyword, token_at('own', 'own why')
    assert_equal Name::Function, token_at('reset', 'Clock.reset')
    assert_equal Name::Function, token_at('on_tick', 'c.on_tick(')
  end
end
