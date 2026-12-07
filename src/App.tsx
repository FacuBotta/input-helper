import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import "./App.css";

/** Evento que emite Rust cuando hay texto nuevo de la selección de Wayland. */
const SELECTION_EVENT = "selection-received";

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
  timeoutSecs: number;
}

interface AppSettings {
  provider: string;
  ollama: OllamaSettings;
  openai: OpenAISettings;
}

/**
 * Formulario de ajustes. Los timeouts se editan como texto para no perder lo
 * tipeado; cada proveedor conserva sus propios campos. El modelo de Ollama no
 * vive acá: el selector de modelos instalados (`selectedModel`) es la única
 * fuente de verdad y Guardar lo persiste como default.
 */
interface SettingsForm {
  provider: string;
  ollamaUrl: string;
  ollamaTimeout: string;
  openaiBaseUrl: string;
  openaiModel: string;
  openaiTimeout: string;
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
    timeoutSecs: 120,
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
    provider: settings.provider,
    ollamaUrl: settings.ollama.url,
    ollamaTimeout: String(settings.ollama.timeoutSecs),
    openaiBaseUrl: settings.openai.baseUrl,
    openaiModel: settings.openai.model,
    openaiTimeout: String(settings.openai.timeoutSecs),
  };
}

/** Timeout válido (entero entre 5 y 600) o `null` si no lo es. */
function parseTimeout(value: string): number | null {
  const timeout = Number(value.trim());
  return Number.isInteger(timeout) && timeout >= 5 && timeout <= 600 ? timeout : null;
}

function isOpenAiProvider(provider: string): boolean {
  return provider.trim().toLowerCase() === "openai";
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

  /** Estado de la API key en el llavero del SO (nunca se guarda ni se muestra). */
  const [apiKeyState, setApiKeyState] = useState<
    "unknown" | "present" | "absent" | "error"
  >("unknown");
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [apiKeyBusy, setApiKeyBusy] = useState(false);

  const [pending, setPending] = useState<TextAction | null>(null);
  const [copying, setCopying] = useState(false);

  const busy = pending !== null;

  /** Botón ⚙ y primer campo del sidebar, para devolver y tomar el foco. */
  const settingsButtonRef = useRef<HTMLButtonElement>(null);
  const providerSelectRef = useRef<HTMLSelectElement>(null);
  const settingsOpenRef = useRef(false);

  /** Textarea de entrada: recibe el foco cuando llega una selección de Wayland. */
  const inputRef = useRef<HTMLTextAreaElement>(null);

  /**
   * Toma el texto pendiente que dejó Rust (selección de Wayland vía
   * `--from-selection` o single instance) y lo pone en el input con el cursor al
   * final. `take_selection_text` limpia el pendiente, así que llamarlo de más es
   * inofensivo. Sin texto no se toca nada ni se muestra estado.
   */
  const applySelection = useCallback(async () => {
    let text: string | null = null;
    try {
      text = await invoke<string | null>("take_selection_text");
    } catch {
      // Diagnóstico sólo en Rust: un fallo de lectura no ensucia la UI.
      return;
    }
    if (text === null || text.trim() === "") {
      return;
    }

    setInput(text);
    // El foco y el caret se aplican después del render con el nuevo valor.
    requestAnimationFrame(() => {
      const textarea = inputRef.current;
      if (textarea) {
        textarea.focus();
        textarea.setSelectionRange(text.length, text.length);
      }
    });
  }, []);

  /** Proveedor efectivo guardado y el que se está editando en el panel. */
  const activeProvider = isOpenAiProvider(settings.provider) ? "openai" : "ollama";
  const formProvider = isOpenAiProvider(settingsForm.provider) ? "openai" : "ollama";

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
      // El selector de modelos sólo existe para Ollama; con OpenAI-compatible
      // la barra muestra el modelo configurado y no se consulta `list_models`.
      if (!isOpenAiProvider(loaded.provider)) {
        await loadModels(loaded.ollama.model);
      } else {
        setSelectedModel("");
      }
    }

    void bootstrap();
    return () => {
      cancelled = true;
    };
    // Sólo al montar: las recargas son explícitas con el botón ⟳.
  }, [loadModels]);

  /**
   * Selección de Wayland: primero se registra el listener y recién después se
   * toma lo pendiente (primer arranque con `--from-selection`). Ese orden cubre
   * el hueco entre el montaje y el alta del listener: lo que llegue ahí queda en
   * el estado de Rust y lo recoge el `take` posterior; lo que llegue después lo
   * trae el evento. `take_selection_text` limpia el pendiente, así que el texto
   * nunca se aplica dos veces.
   */
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;

    listen(SELECTION_EVENT, () => {
      void applySelection();
    })
      .then((stop) => {
        if (cancelled) {
          stop();
          return;
        }
        unlisten = stop;
        void applySelection();
      })
      .catch(() => {
        // Sin listener la app sigue usable: igual se intenta tomar el pendiente.
        if (!cancelled) {
          void applySelection();
        }
      });

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [applySelection]);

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
        // El modelo elegido en la UI sólo aplica a Ollama; para
        // OpenAI-compatible el backend resuelve el modelo desde ajustes/env.
        model: activeProvider === "ollama" && selectedModel !== "" ? selectedModel : null,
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
    // La clave nunca se rellena con el valor guardado: el input arranca vacío.
    setApiKeyInput("");
    setApiKeyState("unknown");
    setSettingsOpen(true);
    // Sólo se consulta el llavero si el proveedor activo es OpenAI-compatible:
    // con Ollama el fieldset de la clave queda oculto y no se toca el llavero.
    if (isOpenAiProvider(settings.provider)) {
      void refreshApiKeyState();
    }
  }

  /** Cierra el sidebar descartando los cambios sin guardar. */
  const cancelSettings = useCallback(() => {
    setSettingsForm(settingsToForm(settings));
    // El modelo elegido sin guardar se descarta: vuelve al default persistido
    // si está instalado (si no, se conserva la selección vigente para no dejar
    // el selector apuntando a un modelo inexistente).
    setSelectedModel((current) =>
      models.some((model) => model.name === settings.ollama.model)
        ? settings.ollama.model
        : current,
    );
    setApiKeyInput("");
    setApiKeyState("unknown");
    setSettingsOpen(false);
  }, [settings, models]);

  // Al abrir, el foco va al primer campo; al cerrar vuelve al botón ⚙.
  useEffect(() => {
    if (settingsOpen) {
      providerSelectRef.current?.focus();
    } else if (settingsOpenRef.current) {
      settingsButtonRef.current?.focus();
    }
    settingsOpenRef.current = settingsOpen;
  }, [settingsOpen]);

  // Escape cierra el sidebar sin guardar.
  useEffect(() => {
    if (!settingsOpen) {
      return;
    }
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        event.preventDefault();
        cancelSettings();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [settingsOpen, cancelSettings]);

  // Con el sidebar abierto la página de fondo no scrollea.
  useEffect(() => {
    if (!settingsOpen) {
      return;
    }
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    return () => {
      document.body.style.overflow = previousOverflow;
    };
  }, [settingsOpen]);

  /** Consulta al llavero si hay clave, sin traerla a la UI. */
  async function refreshApiKeyState() {
    try {
      const has = await invoke<boolean>("has_api_key");
      setApiKeyState(has ? "present" : "absent");
    } catch (error) {
      // Se muestra un estado explícito para no dejar "Consultando llavero…"
      // colgado cuando el llavero no responde.
      setApiKeyState("error");
      setStatus({
        kind: "error",
        text: `No se pudo consultar la API key guardada: ${
          error instanceof Error ? error.message : String(error)
        }`,
      });
    }
  }

  /** Guarda la clave en el llavero del SO; después limpia el input. */
  async function saveApiKey() {
    const key = apiKeyInput.trim();
    if (key === "") {
      setStatus({ kind: "error", text: "Pegá la API key antes de guardarla." });
      return;
    }

    setApiKeyBusy(true);
    try {
      await invoke("save_api_key", { key });
      setApiKeyInput("");
      setApiKeyState("present");
      setStatus({ kind: "success", text: "Clave guardada en el llavero del SO." });
    } catch (error) {
      setStatus({
        kind: "error",
        text: `No se pudo guardar la API key: ${
          error instanceof Error ? error.message : String(error)
        }`,
      });
    } finally {
      setApiKeyBusy(false);
    }
  }

  /** Borra la clave del llavero, con confirmación simple. */
  async function clearApiKey() {
    if (!window.confirm("¿Borrar la API key guardada del llavero del SO?")) {
      return;
    }

    setApiKeyBusy(true);
    try {
      await invoke("clear_api_key");
      setApiKeyInput("");
      setApiKeyState("absent");
      setStatus({ kind: "success", text: "Clave borrada del llavero del SO." });
    } catch (error) {
      setStatus({
        kind: "error",
        text: `No se pudo borrar la API key: ${
          error instanceof Error ? error.message : String(error)
        }`,
      });
    } finally {
      setApiKeyBusy(false);
    }
  }

  async function saveSettings() {
    // Validación por proveedor: sólo los campos del proveedor activo bloquean
    // el guardado (el backend revalida URL y formato).
    const provider = isOpenAiProvider(settingsForm.provider) ? "openai" : "ollama";
    // El selector de modelos instalados es la fuente de verdad; si la lista no
    // se pudo cargar se conserva el default ya persistido.
    const ollamaModel = selectedModel.trim() || settings.ollama.model.trim();

    if (provider === "ollama") {
      if (settingsForm.ollamaUrl.trim() === "") {
        setStatus({ kind: "error", text: "La URL de Ollama no puede estar vacía." });
        return;
      }
      if (ollamaModel === "") {
        setStatus({
          kind: "error",
          text: "Elegí un modelo instalado de Ollama antes de guardar.",
        });
        return;
      }
      if (parseTimeout(settingsForm.ollamaTimeout) === null) {
        setStatus({
          kind: "error",
          text: "El timeout de Ollama debe ser un número entero de segundos entre 5 y 600.",
        });
        return;
      }
    } else {
      if (settingsForm.openaiBaseUrl.trim() === "") {
        setStatus({
          kind: "error",
          text: "La base URL de OpenAI-compatible no puede estar vacía.",
        });
        return;
      }
      if (settingsForm.openaiModel.trim() === "") {
        setStatus({
          kind: "error",
          text: "El modelo de OpenAI-compatible no puede estar vacío.",
        });
        return;
      }
      if (parseTimeout(settingsForm.openaiTimeout) === null) {
        setStatus({
          kind: "error",
          text: "El timeout de OpenAI-compatible debe ser un número entero de segundos entre 5 y 600.",
        });
        return;
      }
    }

    const next: AppSettings = {
      provider,
      ollama: {
        url: settingsForm.ollamaUrl.trim(),
        model: ollamaModel,
        timeoutSecs: parseTimeout(settingsForm.ollamaTimeout) ?? settings.ollama.timeoutSecs,
      },
      openai: {
        baseUrl: settingsForm.openaiBaseUrl.trim(),
        model: settingsForm.openaiModel.trim(),
        timeoutSecs: parseTimeout(settingsForm.openaiTimeout) ?? settings.openai.timeoutSecs,
      },
    };

    setSavingSettings(true);
    try {
      await invoke("save_settings", { settings: next });
      setSettings(next);
      setSettingsForm(settingsToForm(next));
      setSettingsOpen(false);
      setStatus({ kind: "success", text: "Ajustes guardados." });
      if (provider === "ollama") {
        // Recién guardado el default, la selección debe reflejarlo ya mismo.
        await loadModels(next.ollama.model, true);
      } else {
        setSelectedModel("");
      }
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
    <>
      <main className="app" inert={settingsOpen}>
        <header className="action-bar">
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
              <span aria-hidden="true">→</span> a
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

          <button
            ref={settingsButtonRef}
            type="button"
            className="ghost-button settings-toggle"
            onClick={() => (settingsOpen ? cancelSettings() : openSettings())}
            disabled={busy}
            aria-label="Ajustes"
            aria-expanded={settingsOpen}
            aria-controls="settings-sidebar"
            title="Ajustes"
          >
            ⚙
          </button>
        </header>

        <section className="panel">
          <label className="panel-label" htmlFor="input-text">
            Texto de entrada
          </label>
          <textarea
            ref={inputRef}
            id="input-text"
            className="text-area"
            value={input}
            onChange={(event) => setInput(event.currentTarget.value)}
            placeholder="Pegá acá el texto que querés corregir o traducir…"
            spellCheck={false}
            disabled={busy}
          />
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

      {/* Scrim detrás del sidebar: cubre la página y cierra al hacer click. */}
      <div
        className={`settings-scrim${settingsOpen ? " is-open" : ""}`}
        onClick={cancelSettings}
        aria-hidden="true"
      />

      {/*
        Sidebar fijo (no participa del layout): entra y sale con translateX.
        Queda montado siempre para animar la salida; cerrado es `inert` y
        `aria-hidden`, así no entra al orden de tabulación.
      */}
      <aside
        id="settings-sidebar"
        className={`settings-sidebar${settingsOpen ? " is-open" : ""}`}
        role="dialog"
        aria-modal={settingsOpen ? true : undefined}
        aria-label="Ajustes"
        aria-hidden={!settingsOpen}
        inert={!settingsOpen}
      >
        <div className="sidebar-header">
          <h2>Ajustes</h2>
          <button
            type="button"
            className="ghost-button sidebar-close"
            onClick={cancelSettings}
            aria-label="Cerrar ajustes"
            title="Cerrar"
          >
            ×
          </button>
        </div>

        <div className="sidebar-body">
          <label className="settings-field" htmlFor="settings-provider">
            <span className="panel-label">Proveedor</span>
            <select
              ref={providerSelectRef}
              id="settings-provider"
              value={formProvider}
              onChange={(event) => {
                const provider = event.currentTarget.value;
                setSettingsForm((current) => ({ ...current, provider }));
                setApiKeyState("unknown");
                if (isOpenAiProvider(provider)) {
                  // Al pasar a OpenAI-compatible se consulta el llavero para
                  // no dejar el estado de la clave sin resolver.
                  void refreshApiKeyState();
                } else if (selectedModel === "" && !loadingModels) {
                  // Al volver a Ollama sin modelo seleccionado (p. ej. tras
                  // guardar con OpenAI) se recarga para no dejar el selector vacío.
                  void loadModels(settings.ollama.model);
                }
              }}
              disabled={savingSettings}
            >
              <option value="ollama">Ollama</option>
              <option value="openai">OpenAI-compatible</option>
            </select>
          </label>

          {formProvider === "ollama" ? (
            <>
              <label className="settings-field" htmlFor="settings-ollama-url">
                <span className="panel-label">URL de Ollama</span>
                <input
                  id="settings-ollama-url"
                  type="text"
                  value={settingsForm.ollamaUrl}
                  onChange={(event) =>
                    setSettingsForm((current) => ({
                      ...current,
                      ollamaUrl: event.currentTarget.value,
                    }))
                  }
                  placeholder="http://127.0.0.1:11434"
                  spellCheck={false}
                  disabled={savingSettings}
                />
              </label>
              <div className="settings-field">
                <label className="panel-label" htmlFor="settings-ollama-model">
                  Modelo instalado
                </label>
                <div className="model-select-row">
                  <select
                    id="settings-ollama-model"
                    value={selectedModel}
                    onChange={(event) => setSelectedModel(event.currentTarget.value)}
                    disabled={busy || savingSettings || loadingModels || models.length === 0}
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
                  <button
                    type="button"
                    className="ghost-button model-refresh"
                    onClick={() => void loadModels(settings.ollama.model)}
                    disabled={busy || savingSettings || loadingModels}
                    aria-label="Actualizar lista de modelos"
                    title="Actualizar lista de modelos"
                  >
                    {loadingModels ? "…" : "⟳"}
                  </button>
                </div>
                <p className="field-hint">
                  El modelo elegido se usa para procesar y Guardar lo deja como default.
                </p>
              </div>
              <label className="settings-field" htmlFor="settings-ollama-timeout">
                <span className="panel-label">Timeout (seg)</span>
                <input
                  id="settings-ollama-timeout"
                  type="number"
                  min={5}
                  max={600}
                  step={1}
                  value={settingsForm.ollamaTimeout}
                  onChange={(event) =>
                    setSettingsForm((current) => ({
                      ...current,
                      ollamaTimeout: event.currentTarget.value,
                    }))
                  }
                  disabled={savingSettings}
                />
              </label>
            </>
          ) : (
            <>
              <label className="settings-field" htmlFor="settings-openai-url">
                <span className="panel-label">Base URL</span>
                <input
                  id="settings-openai-url"
                  type="text"
                  value={settingsForm.openaiBaseUrl}
                  onChange={(event) =>
                    setSettingsForm((current) => ({
                      ...current,
                      openaiBaseUrl: event.currentTarget.value,
                    }))
                  }
                  placeholder="https://api.openai.com/v1"
                  spellCheck={false}
                  disabled={savingSettings}
                />
              </label>
              <label className="settings-field" htmlFor="settings-openai-model">
                <span className="panel-label">Modelo</span>
                <input
                  id="settings-openai-model"
                  type="text"
                  value={settingsForm.openaiModel}
                  onChange={(event) =>
                    setSettingsForm((current) => ({
                      ...current,
                      openaiModel: event.currentTarget.value,
                    }))
                  }
                  placeholder="gpt-4o-mini"
                  spellCheck={false}
                  disabled={savingSettings}
                />
              </label>
              <label className="settings-field" htmlFor="settings-openai-timeout">
                <span className="panel-label">Timeout (seg)</span>
                <input
                  id="settings-openai-timeout"
                  type="number"
                  min={5}
                  max={600}
                  step={1}
                  value={settingsForm.openaiTimeout}
                  onChange={(event) =>
                    setSettingsForm((current) => ({
                      ...current,
                      openaiTimeout: event.currentTarget.value,
                    }))
                  }
                  disabled={savingSettings}
                />
              </label>
              <label className="settings-field" htmlFor="settings-openai-key">
                <span className="panel-label">API key</span>
                <input
                  id="settings-openai-key"
                  type="password"
                  value={apiKeyInput}
                  onChange={(event) => setApiKeyInput(event.currentTarget.value)}
                  placeholder="sk-…"
                  autoComplete="off"
                  spellCheck={false}
                  disabled={savingSettings || apiKeyBusy}
                />
              </label>
              <div className="api-key-actions">
                <button
                  type="button"
                  className="ghost-button"
                  onClick={() => void saveApiKey()}
                  disabled={savingSettings || apiKeyBusy}
                >
                  {apiKeyBusy ? "Guardando…" : "Guardar clave"}
                </button>
                <span
                  className={`api-key-state api-key-state-${apiKeyState}`}
                  aria-live="polite"
                >
                  {apiKeyState === "present"
                    ? "Clave guardada"
                    : apiKeyState === "absent"
                      ? "No configurada"
                      : apiKeyState === "error"
                        ? "No se pudo consultar el llavero"
                        : "Consultando llavero…"}
                </span>
                <button
                  type="button"
                  className="ghost-button"
                  onClick={() => void clearApiKey()}
                  disabled={savingSettings || apiKeyBusy || apiKeyState !== "present"}
                >
                  Borrar clave
                </button>
              </div>
              <p className="provider-note">
                La clave se guarda en el llavero del SO, nunca en{" "}
                <code>settings.json</code> ni en la UI. También podés usar la variable de
                entorno <code>INPUT_HELPER_OPENAI_API_KEY</code>.
              </p>
            </>
          )}
        </div>

        <div className="sidebar-footer">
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
      </aside>
    </>
  );
}

export default App;
