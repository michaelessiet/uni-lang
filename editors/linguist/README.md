# Uni on github.com

GitHub chooses a file's language and highlighting with
[Linguist](https://github.com/github-linguist/linguist). Linguist does not know Uni yet, so
`.uni` files are shown as plain text.

## Meanwhile: approximate highlighting

Add this line to the `.gitattributes` at the root of a repository (it is in
[`gitattributes`](gitattributes) here):

```
*.uni linguist-language=Rust
```

GitHub then highlights `.uni` files as Rust. This is an approximation, not Uni highlighting:
Rust is the closest language Linguist has (`fn`, `struct`, `enum`, `match`, `mut`, `pub`,
`//` comments), but `{name}` inside strings, `test "..."` blocks, `var`, `import` and
`c"..."` are not coloured as Uni. The repository's language bar also counts the files as
Rust. Remove the line once Linguist knows Uni.

## Adding Uni to Linguist

Linguist takes a language once it is in use on GitHub: at the time of writing, about 2000
files with the extension in public repositories, forks not counted. Its
[CONTRIBUTING.md](https://github.com/github-linguist/linguist/blob/main/CONTRIBUTING.md) has
the rule as it stands. When Uni is there:

1. Put the grammar where Linguist can fetch it: a public repository with a licence, holding
   `editors/textmate/uni.tmLanguage.json`. Its scope name is `source.uni`.
2. Fork `github-linguist/linguist`, and run `script/bootstrap`.
3. Add the entry in [`languages.yml`](languages.yml) to `lib/linguist/languages.yml`, in
   alphabetical order. Check first that no other language has taken `.uni`; if one has, both
   need samples and a heuristic in `lib/linguist/heuristics.yml`.
4. Run `script/add-grammar https://github.com/OWNER/REPOSITORY` to add the grammar and its
   licence.
5. Add real files to `samples/Uni/`: a few from `examples/` do, such as `06_enums_match.uni`,
   `19_tests.uni` and `21_async.uni`. They must be under a licence that allows it.
6. Run `script/update-ids` to give the entry its `language_id`, then `bundle exec rake test`.
   The tests reject a colour too close to another language's; change `color` if they do.
7. Open the pull request with its template filled in, with a search link that shows the use
   of `.uni` files on GitHub.

Highlighting on github.com changes with the next Linguist release after the merge.
