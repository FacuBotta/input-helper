import { useCallback, useEffect, useState } from "react";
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

/**
 * Ajustes persistidos por Rust en `settings.json` (camelCase, igual que la
 * salida serde). La validación real vive en el backend.
 */
interface OllamaSettings {
  url: string;
  model: string;
  timeoutSecs: number;
}

interface OpenAISettings {
  baseUrl: string;
  model: string;
}

interface AppSettings {
  provider: string;
  ollama: OllamaSettings;
  openai: OpenAISettings;
}

/** Formulario de ajustes: el timeout se edita como texto para no perder lo tipeado. */
interface SettingsForm {
  url: string;
  model: string;
  timeout: string;
}

/** Valores por defecto, espejo de `config.rs`, para el primer render. */
const DEFAULT_SETTINGS: AppSettings = {
  provider: "ollama",
  ollama: {
    url: "http://127.0.0.1:11434",
    model: "gemma3:4b",
    timeoutSecs: 180,
  },
  openai: {
    baseUrl: "https://api.openai.com/v1",
    model: "",
  },
};

/** Modelo que se preselecciona si está instalado y no hay ajustes guardados. */
const PREFERRED_MODEL = "gemma3:4b";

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

function settingsToForm(settings: AppSettings): SettingsForm {
  return {
    url: settings.ollama.url,
    model: settings.ollama.model,
    timeout: String(settings.ollama.timeoutSecs),
  };
}

function App() {
  const [input, setInput] = useState("");
  const [result, setResult] = useState("");
  const [targetLanguage, setTargetLanguage] = useState<string>("es");
  const [status, setStatus] = useState<Status>({ kind: "idle", text: "" });

  const [models, setModels] = useState<ModelInfo[]>([]);
  const [selectedModel, setSelectedModel] = useState("");
  const [loadingModels, setLoadingModels] = useState(false);

  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsForm, setSettingsForm] = useState<SettingsForm>(() =>
    settingsToForm(DEFAULT_SETTINGS),
  );
  const [savingSettings, setSavingSettings] = useState(false);

  const [pending, setPending] = useState<TextAction | null>(null);
  const [copying, setCopying] = useState(false);

  const busy = pending !== null;

  /**
   * Pide a Rust los modelos instalados y actualiza la selección vigente.
   * `preferredModel` es el modelo default persistido: si está instalado se
   * preselecciona, si no se cae a `PREFERRED_MODEL` y luego al primero.
   * Con `forceSelection` (recién guardado el default) se ignora la selección
   * previa y se aplica el default guardado, o el primero si no está instalado.
   */
  const loadModels = useCallback(
    async (preferredModel?: string, forceSelection = false) => {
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
          if (
            !forceSelection &&
            current !== "" &&
            available.some((model) => model.name === current)
          ) {
            return current;
          }
          const preferred =
            available.find((model) => model.name === preferredModel) ??
            (forceSelection
              ? undefined
              : available.find((model) => model.name === PREFERRED_MODEL));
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
    },
    [],
  );

  useEffect(() => {
    let cancelled = false;

    async function bootstrap() {
      let loaded = DEFAULT_SETTINGS;
      try {
        loaded = await invoke<AppSettings>("get_settings");
      } catch (error) {
        setStatus({
          kind: "error",
          text: `No se pudieron cargar los ajustes guardados: ${
            error instanceof Error ? error.message : String(error)
          }`,
        });
      }
      if (cancelled) {
        return;
      }
      setSettings(loaded);
      setSettingsForm(settingsToForm(loaded));
      await loadModels(loaded.ollama.model);
    }

    void bootstrap();
    return () => {
      cancelled = true;
    };
    // Sólo al montar: las recargas son explícitas con el botón ⟳.
  }, [loadModels]);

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

  function openSettings() {
    setSettingsForm(settingsToForm(settings));
    setSettingsOpen(true);
  }

  function cancelSettings() {
    setSettingsForm(settingsToForm(settings));
    setSettingsOpen(false);
  }

  async function saveSettings() {
    const timeout = Number(settingsForm.timeout.trim());
    if (!Number.isInteger(timeout) || timeout < 5 || timeout > 600) {
      setStatus({
        kind: "error",
        text: "El timeout debe ser un número entero de segundos entre 5 y 600.",
      });
      return;
    }

    const next: AppSettings = {
      provider: settings.provider,
      ollama: {
        url: settingsForm.url.trim(),
        model: settingsForm.model.trim(),
        timeoutSecs: timeout,
      },
      openai: settings.openai,
    };

    setSavingSettings(true);
    try {
      await invoke("save_settings", { settings: next });
      setSettings(next);
      setSettingsForm(settingsToForm(next));
      setSettingsOpen(false);
      setStatus({ kind: "success", text: "Ajustes guardados." });
      // Recién guardado el default, la selección debe reflejarlo ya mismo.
      await loadModels(next.ollama.model, true);
    } catch (error) {
      setStatus({
        kind: "error",
        text: `No se pudieron guardar los ajustes: ${
          error instanceof Error ? error.message : String(error)
        }`,
      });
    } finally {
      setSavingSettings(false);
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
          onClick={() => void loadModels(settings.ollama.model)}
          disabled={busy || loadingModels}
          aria-label="Actualizar lista de modelos"
          title="Actualizar lista de modelos"
        >
          {loadingModels ? "…" : "⟳"}
        </button>
        <button
          type="button"
          className="ghost-button settings-toggle"
          onClick={() => (settingsOpen ? cancelSettings() : openSettings())}
          disabled={busy}
          aria-label="Ajustes"
          aria-expanded={settingsOpen}
          title="Ajustes"
        >
          ⚙
        </button>
      </section>

      {settingsOpen && (
        <section className="settings-panel" aria-label="Ajustes de la conexión">
          <div className="settings-grid">
            <label className="settings-field" htmlFor="settings-url">
              <span className="panel-label">URL de Ollama</span>
              <input
                id="settings-url"
                type="text"
                value={settingsForm.url}
                onChange={(event) =>
                  setSettingsForm((current) => ({
                    ...current,
                    url: event.currentTarget.value,
                  }))
                }
                placeholder="http://127.0.0.1:11434"
                spellCheck={false}
                disabled={savingSettings}
              />
            </label>
            <label className="settings-field" htmlFor="settings-model">
              <span className="panel-label">Modelo default</span>
              <input
                id="settings-model"
                type="text"
                value={settingsForm.model}
                onChange={(event) =>
                  setSettingsForm((current) => ({
                    ...current,
                    model: event.currentTarget.value,
                  }))
                }
                placeholder="gemma3:4b"
                spellCheck={false}
                disabled={savingSettings}
              />
            </label>
            <label className="settings-field" htmlFor="settings-timeout">
              <span className="panel-label">Timeout (seg)</span>
              <input
                id="settings-timeout"
                type="number"
                min={5}
                max={600}
                step={1}
                value={settingsForm.timeout}
                onChange={(event) =>
                  setSettingsForm((current) => ({
                    ...current,
                    timeout: event.currentTarget.value,
                  }))
                }
                disabled={savingSettings}
              />
            </label>
          </div>
          <div className="settings-actions">
            <button
              type="button"
              className="action-button"
              onClick={() => void saveSettings()}
              disabled={savingSettings}
            >
              {savingSettings ? "Guardando…" : "Guardar"}
            </button>
            <button
              type="button"
              className="ghost-button"
              onClick={cancelSettings}
              disabled={savingSettings}
            >
              Cancelar
            </button>
          </div>
        </section>
      )}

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
