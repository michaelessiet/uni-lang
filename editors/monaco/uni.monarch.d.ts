import type * as monaco from "monaco-editor"

export declare const languageId: "uni"
export declare const conf: monaco.languages.LanguageConfiguration
export declare const language: monaco.languages.IMonarchLanguage
/** Registers the language id, the tokenizer and the configuration. Returns their disposables. */
export declare function register(api: typeof monaco): monaco.IDisposable[]
declare const _default: {languageId: "uni"; conf: typeof conf; language: typeof language; register: typeof register}
export default _default
