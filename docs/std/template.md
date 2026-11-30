# `template`: text and HTML templates

> **Experimental.** This module is not covered by the stability guarantee yet and may change
> in a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import template` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

`import template`

Fills a template with data from a `json.Value`: the values a program has read with
`json.parse`, or built with `json.object()` and `set`. Values are escaped for HTML unless the
template says otherwise, so data cannot add markup to a page. A template is compiled once and
rendered as often as needed; errors name the line.

```uni
import fs
import json
@experimental import template

fn main(): Result<void> {
    const page = template.compile(fs.read_text("page.html")?)?
    var data = json.object()
    data.set("title", json.text("Tea & cake"))
    var items = json.array()
    items.push(json.text("Earl Grey"))
    items.push(json.text("Victoria sponge"))
    data.set("items", items)
    print(page.render(data)?)
}
```

with `page.html`:

```
<h1>{{title}}</h1>
{{! one line per item }}
<ul>
{{#each items}}
  <li>{{@index}}: {{this}}</li>
{{else}}
  <li>nothing yet</li>
{{/each}}
</ul>
```

prints

```
<h1>Tea &amp; cake</h1>
<ul>
  <li>0: Earl Grey</li>
  <li>1: Victoria sponge</li>
</ul>
```

A template written in a Uni string needs its braces escaped, since `{` starts an
interpolation there: `"Hello, \{\{name\}\}!"`. Templates kept in files need nothing.
Braces left unescaped are an error, except around a number alone, as in `"{0}"`, which puts
the number in the text; the compiler warns about that (W0001), and `uni fix` escapes them.

## Syntax

| Tag | |
|---|---|
| `{{name}}`, `{{user.name}}`, `{{items.0}}` | A value by its path: names joined by dots, and numbers for list elements. Escaped for HTML |
| `{{{name}}}`, `{{& name}}` | A value as it is, not escaped |
| `{{this}}`, `{{.}}` | The element `{{#each}}` is on; `{{this.name}}` is a field of it |
| `{{@index}}`, `{{@first}}`, `{{@last}}`, `{{@key}}` | Inside `{{#each}}`: the position from 0, whether it is the first or last, and an object's key |
| `{{#if path}} ... {{else}} ... {{/if}}` | The first part when the value is true, else the second. `{{else}}` may be left out |
| `{{#unless path}} ... {{else}} ... {{/unless}}` | The opposite of `#if` |
| `{{#each path}} ... {{else}} ... {{/each}}` | The body once for each element of a list, or each field of an object; the `{{else}}` part when there are none |
| `{{! comment }}`, `{{!-- comment --}}` | Nothing. The second form may hold `}}` |
| `\{{` | A literal `{{` |

- **Values.** Text is put in as it is; numbers as JSON writes them (`3`, `4.5`); `true` and
  `false` as words; `null` as nothing. A list or an object is an error: go through a list
  with `{{#each}}`, or name a field.
- **Names** are looked up in the element `{{#each}}` is on first, then in the elements of
  the loops around it, then in the data, so `{{user.name}}` works inside a loop over items.
- **True and false.** `null`, `false`, `0`, `""`, an empty list and an empty object are
  false, and so is a path that is not in the data; everything else is true.
- **Escaping** replaces `&`, `<`, `>`, `"` and `'` with `&amp;`, `&lt;`, `&gt;`, `&quot;`
  and `&#39;`.
- **Lines.** A block tag (`#if`, `#each`, `else`, `/if`, ...) or a comment alone on its line,
  with only spaces around it, takes the whole line with it, so that blocks can be laid out
  one tag per line without leaving blank lines in the output.

## Functions

| | |
|---|---|
| `template.compile(text, html = true): Result<Template>` | Compiles a template. With `html: false`, values are put in as they are, for plain text such as emails or configuration files |
| `template.render(text, data, html = true): Result<String>` | Compiles and renders in one step |
| `template.escape_html(text): String` | Text escaped for HTML, as `{{name}}` escapes it |

## `Template`

| | |
|---|---|
| `t.render(data: json.Value): Result<String>` | The template filled with `data` |

## Errors

`compile` and `render` return errors that name the line of the tag:

```
line 3: `{{` is never closed with `}}`
line 1: unknown block `{{#with}}`; the blocks are `#if`, `#unless` and `#each`
line 1: `{{#if}}` needs a value, as in `{{#if items}}`
line 4: `{{/if}}` does not close `{{#each}}` from line 3
line 1: `{{#if}}` is never closed with `{{/if}}`
line 1: `{{else}}` outside `{{#if}}`, `{{#unless}}` or `{{#each}}`
line 1: `a b` is not a path; write names joined by dots, as in `user.name`
line 2: `user.nope` is not in the data
line 1: `items` is a list; go through it with `{{#each items}}`
line 1: `{{#each zero}}` needs a list or an object
```

A value that is missing from the data is an error where it is put in, but false in
`{{#if}}`, so optional values are written `{{#if nickname}}{{nickname}}{{/if}}`. A `null`
list in `{{#each}}` has no elements.
