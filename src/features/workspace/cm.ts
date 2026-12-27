import { basicSetup } from "codemirror";
import { indentLess, indentMore } from "@codemirror/commands";
import { Compartment, countColumn, EditorSelection, EditorState, type Extension } from "@codemirror/state";
import { type Command, EditorView, keymap } from "@codemirror/view";
import { oneDark } from "@codemirror/theme-one-dark";
import { languages } from "@codemirror/language-data";
import { indentUnit, LanguageDescription } from "@codemirror/language";
import { unifiedMergeView } from "@codemirror/merge";
import { diagnostics } from "./diagnostics";

export interface CreateStateOptions {
  /** Called with the editor's new state after every edit or selection change. */
  onUpdate?: (state: EditorState, docChanged: boolean) => void;
  onSave?: () => void;
}

export const themeCompartment = new Compartment();

export function themeExtension(theme: "dark" | "light"): Extension {
  return theme === "dark" ? oneDark : [];
}

export function setEditorTheme(
  view: EditorView,
  theme: "dark" | "light",
): void {
  view.dispatch({
    effects: themeCompartment.reconfigure(themeExtension(theme)),
  });
}

/**
 * Loads the grammar for `filename`'s language the first time it is needed.
 * `language-data` keeps it on the shared description, so `createState` and
 * `mountDiff` find it ready afterwards. A grammar that fails to load leaves
 * the file as plain text.
 */
export async function loadLanguage(filename: string): Promise<void> {
  const desc = LanguageDescription.matchFilename(languages, filename);
  await desc?.load().catch(() => undefined);
}

/** The file's language if `loadLanguage` has loaded it; plain text otherwise. */
function languageFor(filename: string): Extension {
  return LanguageDescription.matchFilename(languages, filename)?.support ?? [];
}

/**
 * One level of indentation as the file has it: a tab, or its smallest run of leading
 * spaces. Lines of a block comment (" * ") don't count, nor does a single space.
 */
export function indentOf(doc: string, filename: string): string {
  let tabs = 0;
  let spaced = 0;
  let width = 8;
  for (const line of doc.split("\n", 1000)) {
    const spaces = /^( {2,8})[^\s*]/.exec(line)?.[1].length;
    if (line.startsWith("\t")) tabs += 1;
    else if (spaces) {
      spaced += 1;
      width = Math.min(width, spaces);
    }
  }
  if (tabs > spaced) return "\t";
  if (spaced > 0) return " ".repeat(width);
  // ponytail: a file with no indented line goes by its name; a setting if people ask.
  if (/(^|\/)makefile$|\.(go|mk)$/i.test(filename)) return "\t";
  return /\.(py|rs)$/i.test(filename) ? "    " : "  ";
}

/** Tab: indents the selected lines, or moves the text at the cursor to the next stop. */
const tab: Command = (view) => {
  const { state } = view;
  if (state.readOnly) return false;
  if (state.selection.ranges.some((range) => !range.empty)) return indentMore(view);
  const unit = state.facet(indentUnit);
  const insertAt = (pos: number) => {
    if (unit === "\t") return unit;
    const line = state.doc.lineAt(pos);
    const column = countColumn(line.text.slice(0, pos - line.from), state.tabSize);
    return " ".repeat(unit.length - (column % unit.length));
  };
  view.dispatch(
    state.changeByRange(({ head }) => {
      const insert = insertAt(head);
      return { changes: { from: head, insert }, range: EditorSelection.cursor(head + insert.length) };
    }),
    { scrollIntoView: true, userEvent: "input" },
  );
  return true;
};

export function createState(
  doc: string,
  filename: string,
  options: CreateStateOptions = {},
  theme: "dark" | "light" = "dark",
): EditorState {
  const extensions: Extension[] = [
    basicSetup,
    themeCompartment.of(themeExtension(theme)),
    languageFor(filename),
    diagnostics(filename),
    indentUnit.of(indentOf(doc, filename)),
    // Escape, then Tab, still leaves the editor (CodeMirror's own way out for keyboards).
    keymap.of([{ key: "Tab", run: tab, shift: indentLess }]),
  ];

  if (options.onUpdate) {
    extensions.push(
      EditorView.updateListener.of((update) => {
        if (update.docChanged || update.selectionSet) {
          options.onUpdate?.(update.state, update.docChanged);
        }
      }),
    );
  }

  if (options.onSave) {
    extensions.push(
      keymap.of([
        {
          key: "Mod-s",
          run: () => {
            options.onSave?.();
            return true;
          },
        },
      ]),
    );
  }

  return EditorState.create({
    doc,
    extensions,
  });
}

export function mountView(parent: HTMLElement, state: EditorState): EditorView {
  return new EditorView({
    state,
    parent,
  });
}

export function mountDiff(
  parent: HTMLElement,
  original: string,
  proposed: string,
  theme: "dark" | "light" = "dark",
  filename = "",
): EditorView {
  const state = EditorState.create({
    doc: proposed,
    extensions: [
      basicSetup,
      themeCompartment.of(themeExtension(theme)),
      languageFor(filename),
      EditorState.readOnly.of(true),
      EditorView.editable.of(false),
      unifiedMergeView({ original, mergeControls: false }),
    ],
  });

  return new EditorView({
    state,
    parent,
  });
}
