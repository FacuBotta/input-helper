import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import "./App.css";

/** Acciones soportadas por el comando `process_text` del backend. */
type TextAction = "orthography" | "style" | "translate";

/** Modelo instalado en Ollama, tal como lo devuelve el comando `list_models`. */
interface ModelInfo {
  name: string;
  parameterSize: string | null;
}

/** Modelo que se preselecciona si está instalado. */
const PREFERRED_MODEL = "qwen3.8:latest";

const MODELS_ERROR_PREFIX = "No se pudieron obtener los modelos";
const MODELS_EMPTY_PREFIX = "Ollama no tiene modelos instalados";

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

  const [models, setModels] = useState<ModelInfo[]>([]);
  const [selectedModel, setSelectedModel] = useState("");
  const [loadingModels, setLoadingModels] = useState(false);

  const [pending, setPending] = useState<TextAction | null>(null);
  const [copying, setCopying] = useState(false);

  const busy = pending !== null;

  /** Pide a Rust los modelos instalados y actualiza la selección vigente. */
  async function loadModels() {
    setLoadingModels(true);
    try {
      const available = await invoke<ModelInfo[]>("list_models");
      setModels(available);

      setStatus((current) =>
        current.kind === "error" &&
        (current.text.startsWith(MODELS_ERROR_PREFIX) ||
          current.text.startsWith(MODELS_EMPTY_PREFIX))
          ? { kind: "idle", text: "" }
          : current,
      );

      if (available.length === 0) {
        setSelectedModel("");
        setStatus({
          kind: "error",
          text: `${MODELS_EMPTY_PREFIX}. Instalá uno con Ollama y volvé a actualizar.`,
        });
        return;
      }

      setSelectedModel((current) => {
        if (current !== "" && available.some((model) => model.name === current)) {
          return current;
        }
        const preferred = available.find((model) => model.name === PREFERRED_MODEL);
        return (preferred ?? available[0]).name;
      });
    } catch (error) {
      setStatus({
        kind: "error",
        text: `${MODELS_ERROR_PREFIX}: ${error instanceof Error ? error.message : String(error)}`,
      });
    } finally {
      setLoadingModels(false);
    }
  }

  useEffect(() => {
    void loadModels();
    // Sólo al montar: las recargas son explícitas con el botón ⟳.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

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
        model: selectedModel === "" ? null : selectedModel,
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

      <section className="model-bar">
        <label className="model-field" htmlFor="model-select">
          <span className="panel-label">Modelo</span>
          <select
            id="model-select"
            value={selectedModel}
            onChange={(event) => setSelectedModel(event.currentTarget.value)}
            disabled={busy || loadingModels || models.length === 0}
          >
            {models.length === 0 && (
              <option value="">{loadingModels ? "Cargando…" : "Sin modelos"}</option>
            )}
            {models.map((model) => (
              <option key={model.name} value={model.name}>
                {model.name}
                {model.parameterSize ? ` · ${model.parameterSize}` : ""}
              </option>
            ))}
          </select>
        </label>
        <button
          type="button"
          className="ghost-button model-refresh"
          onClick={() => void loadModels()}
          disabled={busy || loadingModels}
          aria-label="Actualizar lista de modelos"
          title="Actualizar lista de modelos"
        >
          {loadingModels ? "…" : "⟳"}
        </button>
      </section>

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
