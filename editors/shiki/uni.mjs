// Uni for Shiki: the language registration, made from the TextMate grammar in ../textmate.
//
//     import { createHighlighter } from 'shiki'
//     import uni from './uni.mjs'
//     const highlighter = await createHighlighter({ themes: ['github-dark'], langs: [uni] })
//     highlighter.codeToHtml(source, { lang: 'uni', theme: 'github-dark' })
import grammar from '../textmate/uni.tmLanguage.json' with { type: 'json' };

export const uni = {
    ...grammar,
    name: 'uni',
    displayName: 'Uni',
    scopeName: 'source.uni',
};

// An array, as Shiki's own language modules export.
export default [uni];
