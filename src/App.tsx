import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import "./App.css";

/** Acciones soportadas por el comando `process_text` del backend. */
type TextAction = "orthography" | "style" | "translate";

const ACTIONS: { id: TextAction; label: string }[] = [
  { id: "orthography", label: "Ortografía" },
  { id: "style", label: "Estilo y gramática" },
];

const LANGUAGES = [
  { code: "es", label: "Español" },
  { code: "en", label: "Inglés" },
  { code: "fr", label: "Francés" },
  { code: "de", label: "Alemán" },
  { code: "it", label: "Italiano" },
  { code: "pt", label: "Portugués" },
] as const;

type StatusKind = "idle" | "busy" | "error" | "success";

interface Status {
  kind: StatusKind;
  text: string;
}

function App() {
  const [input, setInput] = useState("");
  const [result, setResult] = useState("");
  const [targetLanguage, setTargetLanguage] = useState<string>("es");
  const [status, setStatus] = useState<Status>({ kind: "idle", text: "" });

  const [pending, setPending] = useState<TextAction | null>(null);
  const [copying, setCopying] = useState(false);

  const busy = pending !== null;

  async function run(action: TextAction) {
    if (input.trim() === "") {
      setStatus({ kind: "error", text: "Pegá un texto antes de procesarlo." });
      return;
    }

    setPending(action);
    setStatus({ kind: "busy", text: "Procesando… puede tardar con modelos locales." });

    try {
      const processed = await invoke<string>("process_text", {
        action,
        text: input,
        targetLanguage: action === "translate" ? targetLanguage : null,
      });
      setResult(processed);
      setStatus({ kind: "success", text: "Listo." });
    } catch (error) {
      setStatus({
        kind: "error",
        text: error instanceof Error ? error.message : String(error),
      });
    } finally {
      setPending(null);
    }
  }

  async function copyResult() {
    if (result.trim() === "") {
      return;
    }
    setCopying(true);
    try {
      await writeText(result);
      setStatus({ kind: "success", text: "Copiado al portapapeles." });
    } catch (error) {
      setStatus({
        kind: "error",
        text: `No se pudo copiar: ${error instanceof Error ? error.message : String(error)}`,
      });
    } finally {
      setCopying(false);
    }
  }

  return (
    <main className="app">
      <header className="app-header">
        <h1>Input Helper</h1>
        <p className="subtitle">
          Pegá un texto, elegí una acción y editá el resultado antes de copiarlo.
        </p>
      </header>

      <section className="panel">
        <label className="panel-label" htmlFor="input-text">
          Texto de entrada
        </label>
        <textarea
          id="input-text"
          className="text-area"
          value={input}
          onChange={(event) => setInput(event.currentTarget.value)}
          placeholder="Pegá acá el texto que querés corregir o traducir…"
          spellCheck={false}
          disabled={busy}
        />
      </section>

      <section className="actions">
        {ACTIONS.map((action) => (
          <button
            key={action.id}
            type="button"
            className="action-button"
            disabled={busy}
            onClick={() => run(action.id)}
          >
            {pending === action.id ? "Procesando…" : action.label}
          </button>
        ))}

        {/* El idioma destino sólo aplica a Traducir: van agrupados. */}
        <div className="translate-group">
          <button
            type="button"
            className="action-button"
            disabled={busy}
            onClick={() => run("translate")}
          >
            {pending === "translate" ? "Traduciendo…" : "Traducir"}
          </button>
          <label className="language-field" htmlFor="target-language">
            a
            <select
              id="target-language"
              value={targetLanguage}
              onChange={(event) => setTargetLanguage(event.currentTarget.value)}
              disabled={busy}
            >
              {LANGUAGES.map((language) => (
                <option key={language.code} value={language.code}>
                  {language.label}
                </option>
              ))}
            </select>
          </label>
        </div>
      </section>

      <section className="panel">
        <label className="panel-label" htmlFor="result-text">
          Resultado (editable)
        </label>
        <textarea
          id="result-text"
          className="text-area"
          value={result}
          onChange={(event) => setResult(event.currentTarget.value)}
          placeholder="El resultado va a aparecer acá…"
          spellCheck={false}
        />
        <div className="result-footer">
          <button
            type="button"
            className="ghost-button"
            disabled={busy || copying || result.trim() === ""}
            onClick={copyResult}
          >
            {copying ? "Copiando…" : "Copiar"}
          </button>
        </div>
      </section>

      <p className={`status status-${status.kind}`} role="status" aria-live="polite">
        {status.text}
      </p>
    </main>
  );
}

export default App;
