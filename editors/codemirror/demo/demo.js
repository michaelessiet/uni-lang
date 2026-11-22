import {EditorView, basicSetup} from "codemirror"
import {keymap} from "@codemirror/view"
import {indentWithTab} from "@codemirror/commands"
import {indentUnit} from "@codemirror/language"
import {uni} from "../src/index.js"

const doc = document.getElementById("source").textContent.replace(/^\n/, "")

window.view = new EditorView({
  doc,
  extensions: [basicSetup, keymap.of([indentWithTab]), indentUnit.of("    "), uni()],
  parent: document.getElementById("editor")
})
