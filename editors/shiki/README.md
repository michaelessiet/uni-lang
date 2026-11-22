# Uni for Shiki

`uni.mjs` gives [Shiki](https://shiki.style) the Uni language, made from the TextMate
grammar in `editors/textmate`. Tools built on Shiki take the same object: VitePress, Astro,
Nuxt Content, Docusaurus through a Shiki plugin, and others.

```js
import { createHighlighter } from 'shiki'
import uni from './editors/shiki/uni.mjs'

const highlighter = await createHighlighter({ themes: ['github-dark'], langs: [uni] })
const html = highlighter.codeToHtml('fn main() {\n    print("hello")\n}', { lang: 'uni', theme: 'github-dark' })
```

Code blocks marked `uni` in Markdown are then highlighted.

VitePress, in `.vitepress/config.mjs`:

```js
import uni from '../editors/shiki/uni.mjs'

export default {
    markdown: { languages: uni },
}
```

Astro, in `astro.config.mjs`:

```js
import uni from './editors/shiki/uni.mjs'

export default {
    markdown: { shikiConfig: { langs: uni } },
}
```

The module imports the JSON grammar with an import attribute (`with { type: 'json' }`), which
Node 20.10 and later and current bundlers understand.

## Test

```
npm install
npm test
```

`test/run.mjs` highlights `examples/19_tests.uni` and checks the scopes and colours of some
tokens. It was run with Shiki 3.
