# -*- coding: utf-8 -*- #
# frozen_string_literal: true

# Rouge lexer for the Uni programming language.
# Load it with `require_relative "uni"` after `require "rouge"`.

require 'rouge' unless defined?(::Rouge::RegexLexer)

module Rouge
  module Lexers
    class Uni < RegexLexer
      title 'Uni'
      desc 'The Uni programming language'
      tag 'uni'
      filenames '*.uni'
      mimetypes 'text/x-uni'

      def self.keywords
        @keywords ||= Set.new %w(
          any as assert async await break continue defer else export for if implements in
          match mut own pub return shared unsafe weak while
        )
      end

      def self.declarations
        @declarations ||= Set.new %w(
          const enum extern fn interface struct test type var
        )
      end

      def self.constants
        @constants ||= Set.new %w(true false null None)
      end

      def self.builtin_types
        @builtin_types ||= Set.new %w(
          i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 bool char str String void
          List Map Set Box Result Task Mutex Channel Error Arena
        )
      end

      def self.builtins
        @builtins ||= Set.new %w(Some Ok Err)
      end

      all_keywords = %w(
        any as assert async await break const continue defer else enum export extern fn
        for if implements import in interface match mut own pub return shared
        struct test type unsafe var void weak while
      ).join('|')

      escape = /\\(?:u\{[0-9a-fA-F]*\}|.)/
      format_spec = /:(?=[<>.x\d])(?:[<>]\d+|\d*)(?:\.\d+)?x?(?=\})/
      # A PascalCase name that is a variant or a constructor where it stands alone:
      # not ALL_CAPS (a constant), nor a name with a meaning of its own.
      member = /(?!(?:None|Some|Ok|Err|String|List|Map|Set|Box|Result|Task|Mutex|Channel|Error|Arena)\b)[A-Z](?![A-Z0-9_]*\b)\w*/
      value_end = %r/(?=[ \t]*(?:$|[}),]|\/\/))/

      state :root do
        mixin :code
        rule %r/[{}]/, Punctuation
      end

      state :code do
        # A line of a children block that is a name alone: `Divider`.
        rule %r/^([ \t]*)(#{member})(?=[ \t]*(?:\/\/[^\n]*)?$)/ do
          groups Text, Name::Constant
        end
        rule %r/\n/, Text
        rule %r/[ \t\r]+/, Text
        rule %r(//[^\n]*), Comment::Single
        rule %r/c"/, Str::Double, :cstring
        rule %r/"""/, Str::Heredoc, :multiline
        rule %r/"/, Str::Double, :string
        rule %r/'(?:[^'\\\n]|\\(?:u\{[0-9a-fA-F]*\}|.))'/, Str::Char
        rule %r/0[xX][0-9a-fA-F_]+/, Num::Hex
        rule %r/0[bB][01_]+/, Num::Bin
        rule %r/0[oO][0-7_]+/, Num::Oct
        rule %r/\d[\d_]*\.\d[\d_]*(?:[eE][+-]?\d+)?/, Num::Float
        rule %r/\d[\d_]*[eE][+-]?\d+/, Num::Float
        rule %r/\d[\d_]*/, Num::Integer
        rule %r/@[A-Za-z_]\w*/, Name::Decorator

        # A name after a dot or before a colon is never a keyword:
        # `token.type`, `items.any(f)`, `Token { type: "x" }`.
        rule %r/\.\.=?/, Operator
        rule %r/(\.)([a-z_]\w*)(?=\()/ do
          groups Punctuation, Name::Function
        end
        rule %r/(\.)([a-z_]\w*)/ do
          groups Punctuation, Name::Attribute
        end
        rule %r/(\.)(\d+)/ do
          groups Punctuation, Num::Integer
        end
        rule %r/\b(?:#{all_keywords})\b(?=[ \t]*:)/, Name

        # A variant or constructor written without its type where a value goes
        # (implicit members): `return Sent`, `== Sending`, `= End`, `=> Other`,
        # `align: Center` and `[Info, Warning]`.
        rule %r/(return)([ \t]+)(#{member})#{value_end}/ do
          groups Keyword, Text, Name::Constant
        end
        rule %r/(==|!=)([ \t]*)(#{member})(?=[ \t]*(?:$|[{}),&|]|\/\/))/ do
          groups Operator, Text, Name::Constant
        end
        rule %r/(=>)([ \t]*)(#{member})(?=[ \t]*(?:$|[,}]|\/\/))/ do
          groups Operator, Text, Name::Constant
        end
        rule %r/(=)([ \t]*)(#{member})#{value_end}/ do
          groups Operator, Text, Name::Constant
        end
        rule %r/([a-z_]\w*)([ \t]*)(:)([ \t]*)(#{member})(?=[ \t]*[,)])/ do
          groups Name, Text, Punctuation, Text, Name::Constant
        end
        rule %r/\[(?=(?:[ \t]*[A-Z]\w*[ \t]*,)+[ \t]*[A-Z]\w*[ \t]*,?[ \t]*\])/, Punctuation, :member_list
        # `(mut s: Counter, own t: String) =>`: a closure's parameters.
        rule %r/\((?=[^()\n]*\)[ \t]*=>)/, Punctuation, :params

        # A function's parameters, and an enum's variants' fields: `name: Type`
        # there is a type, not a named argument.
        rule %r/(fn)(\s+)([A-Za-z_]\w*)/ do
          groups Keyword::Declaration, Text, Name::Function
          push :signature
        end
        rule %r/(enum)(\s+)([A-Z]\w*)/ do
          groups Keyword::Declaration, Text, Name::Class
          push :enum_head
        end
        # `Counter.increment`: a method of a type used as a value.
        rule %r/([A-Z]\w*)(\.)([a-z_]\w*)(?![ \t]*\()/ do
          groups Name::Class, Punctuation, Name::Function
        end
        rule %r/(struct|enum|interface|type)(\s+)([A-Z]\w*)/ do
          groups Keyword::Declaration, Text, Name::Class
        end
        rule %r/(import)(\s+)((?:pkg|c)\b(?=\s+[\w"]))?/ do
          groups Keyword::Namespace, Text, Keyword::Namespace
          push :import
        end

        rule %r/[A-Z][A-Z0-9_]+\b/ do |m|
          if self.class.builtin_types.include?(m[0])
            token Keyword::Type
          else
            token Name::Constant
          end
        end
        rule %r/[A-Z]\w*/ do |m|
          if self.class.constants.include?(m[0])
            token Keyword::Constant
          elsif self.class.builtin_types.include?(m[0])
            token Keyword::Type
          elsif self.class.builtins.include?(m[0])
            token Name::Builtin
          else
            token Name::Class
          end
        end
        rule %r/[a-z_]\w*/ do |m|
          name = m[0]
          if self.class.declarations.include?(name)
            token Keyword::Declaration
          elsif self.class.keywords.include?(name)
            token Keyword
          elsif self.class.constants.include?(name)
            token Keyword::Constant
          elsif name == 'self'
            token Name::Builtin::Pseudo
          elsif name == 'import'
            token Keyword::Namespace
          elsif self.class.builtin_types.include?(name)
            token Keyword::Type
          elsif m.post_match.start_with?('(')
            token Name::Function
          else
            token Name
          end
        end

        rule %r/=>|\?\?|&&|\|\||<<=?|[+\-*]%|[-+*\/%&|^!=<>]=?|[~?]/, Operator
        rule %r/[()\[\],.:;@]/, Punctuation
      end

      state :signature do
        rule %r/\(/ do
          token Punctuation
          goto :params
        end
        rule(/(?=[{=])/) { pop! }
        mixin :code
      end

      state :params do
        rule %r/\)/, Punctuation, :pop!
        rule %r/\(/, Punctuation, :params
        rule %r/\{/, Punctuation, :block
        rule %r/[a-z_]\w*(?=[ \t]*:)/, Name
        mixin :code
      end

      state :enum_head do
        rule %r/\{/ do
          token Punctuation
          goto :enum_body
        end
        mixin :code
      end

      state :enum_body do
        rule %r/\}/, Punctuation, :pop!
        rule %r/\{/, Punctuation, :block
        rule %r/\(/, Punctuation, :params
        mixin :code
      end

      state :block do
        rule %r/\}/, Punctuation, :pop!
        rule %r/\{/, Punctuation, :block
        mixin :code
      end

      state :member_list do
        rule %r/\]/, Punctuation, :pop!
        rule %r/[ \t]+/, Text
        rule %r/,/, Punctuation
        rule %r/[A-Z]\w*/ do |m|
          if self.class.constants.include?(m[0])
            token Keyword::Constant
          elsif self.class.builtin_types.include?(m[0])
            token Keyword::Type
          else
            token Name::Constant
          end
        end
      end

      state :import do
        rule %r/[ \t]+/, Text
        rule %r/(?:link|as)\b/, Keyword::Namespace
        rule %r/"/, Str::Double, :string
        rule %r/[a-z_]\w*/, Name::Namespace
        rule %r/\.(?=\{)/ do
          token Punctuation
          goto :import_list
        end
        rule %r/\./, Punctuation
        rule %r/[A-Z]\w*/, Name::Class
        rule(//) { pop! }
      end

      state :import_list do
        rule %r/\{/, Punctuation
        rule %r/\}/, Punctuation, :pop!
        rule %r/\s+/, Text
        rule %r/as\b/, Keyword::Namespace
        rule %r/[A-Z][A-Z0-9_]+\b/, Name::Constant
        rule %r/[A-Z]\w*/, Name::Class
        rule %r/[a-z_]\w*/, Name
        rule %r/,/, Punctuation
        rule(//) { pop! }
      end

      state :string do
        rule %r/"/, Str::Double, :pop!
        rule escape, Str::Escape
        rule %r/\{/, Str::Interpol, :interpolation
        rule %r/[^"\\{\n]+/, Str::Double
        rule %r/\}/, Str::Double
        # A string never runs past its line.
        rule %r/\n/, Text, :pop!
        rule %r/\\/, Str::Double
      end

      # A multi-line string runs to the next three quotes; `"` and `""` are text.
      state :multiline do
        rule %r/"""/, Str::Heredoc, :pop!
        rule escape, Str::Escape
        rule %r/\{/, Str::Interpol, :interpolation
        rule %r/[^"\\{}]+/, Str::Heredoc
        rule %r/["}\\]/, Str::Heredoc
      end

      state :cstring do
        rule %r/"/, Str::Double, :pop!
        rule escape, Str::Escape
        rule %r/[^"\\\n]+/, Str::Double
        rule %r/\n/, Text, :pop!
        rule %r/\\/, Str::Double
      end

      # The expression of "{expr}" or "{expr:spec}". Braces inside it pair
      # up: "{if ok { "yes" } else { "no" }}".
      state :interpolation do
        rule %r/\}/, Str::Interpol, :pop!
        rule format_spec, Str::Interpol
        rule %r/\{/, Punctuation, :braces
        rule %r/\n/ do
          token Text
          pop! 2
        end
        mixin :code
      end

      state :braces do
        rule %r/\}/, Punctuation, :pop!
        rule %r/\{/, Punctuation, :braces
        rule %r/\n/, Text, :pop!
        mixin :code
      end
    end
  end
end
