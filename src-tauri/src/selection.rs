//! Lectura de la selección de Wayland para el atajo de Hyprland.
//!
//! El keybind relanza el binario con `--from-selection`: se lee la selección
//! primaria (lo último que quedó seleccionado con el mouse o el teclado) y, si
//! no hay nada, el portapapeles normal. `wl-paste` se ejecuta como proceso
//! externo de `wl-clipboard` (nunca `xclip`, ver `AGENTS.md`). Un fallo no es
//! un error de la app: simplemente no hay texto para cargar.
//!
//! La ejecución del proceso se aísla detrás de [`ClipboardSource`] para poder
//! testear la elección primaria/portapapeles sin depender del compositor, y
//! `wl-paste` corre con timeout propio: puede quedarse esperando al compositor y
//! no debe colgar el arranque de la app.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::Duration;

/// Evento que la UI escucha para pedir el texto pendiente.
pub const SELECTION_EVENT: &str = "selection-received";

/// Backend de `wl-clipboard` usado con `--primary` y sin salto de línea final.
const WL_PASTE: &str = "wl-paste";

/// Argumentos de la lectura de la selección primaria (no deja salto de línea).
pub const PRIMARY_ARGS: &[&str] = &["--primary", "--no-newline"];

/// Argumentos de la lectura del portapapeles normal.
pub const CLIPBOARD_ARGS: &[&str] = &["--no-newline"];

/// Tope de espera para un `wl-paste` que no responde.
pub const WL_PASTE_TIMEOUT: Duration = Duration::from_secs(2);

/// Texto pendiente de entregar a la UI. El comando `take_selection_text` lo
/// devuelve y lo limpia, así un mismo texto no se aplica dos veces (p. ej. al
/// montar y al escuchar el evento).
#[derive(Default)]
pub struct SelectionState(Mutex<Option<String>>);

impl SelectionState {
    /// Guarda el texto pendiente (reemplaza al anterior).
    pub fn set(&self, text: String) {
        let mut slot = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = Some(text);
    }

    /// Devuelve y limpia el texto pendiente.
    pub fn take(&self) -> Option<String> {
        let mut slot = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        slot.take()
    }
}

/// Origen de texto del portapapeles. La implementación real es `wl-paste`; los
/// tests usan una fuente falsa para ejercitar la elección sin procesos.
pub trait ClipboardSource {
    /// Texto leído con los argumentos dados, o `None` si falla o viene vacío.
    fn paste(&self, args: &[&str]) -> Option<String>;
}

/// Fuente real: `wl-clipboard` por stdin/stdout y con timeout.
pub struct WlPaste;

impl ClipboardSource for WlPaste {
    fn paste(&self, args: &[&str]) -> Option<String> {
        paste_with(WL_PASTE, args, WL_PASTE_TIMEOUT)
    }
}

/// Ejecuta `program` con `args` y devuelve su stdout. Nunca panickea y corta a
/// los `timeout` matando el proceso: un `wl-paste` colgado no puede bloquear la
/// app. La salida vacía o no-UTF-8 se trata como "no hay texto".
fn paste_with(program: &str, args: &[&str], timeout: Duration) -> Option<String> {
    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        // stderr heredado: los diagnósticos de `wl-paste` salen tal cual y un
        // pipe de error que se llena no puede bloquear al hijo.
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            eprintln!("input-helper: no se pudo ejecutar {program} {args:?}: {err}");
            return None;
        }
    };

    let Some(mut stdout) = child.stdout.take() else {
        eprintln!("input-helper: {program} {args:?} no expone stdout");
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };

    // La lectura va en otro hilo para que el pipe no se llene (una selección
    // grande bloquearía al hijo) y este hilo sólo espera con deadline.
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        let _ = tx.send(buf);
    });

    let bytes = match rx.recv_timeout(timeout) {
        Ok(bytes) => bytes,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            eprintln!(
                "input-helper: {program} {args:?} no respondió en {} ms",
                timeout.as_millis()
            );
            return None;
        }
    };
    let _ = reader.join();

    match child.wait() {
        Ok(status) if status.success() => {}
        Ok(status) => {
            eprintln!("input-helper: {program} {args:?} terminó con {status}");
            return None;
        }
        Err(err) => {
            eprintln!("input-helper: no se pudo esperar a {program} {args:?}: {err}");
            return None;
        }
    }

    match String::from_utf8(bytes) {
        Ok(text) if !text.trim().is_empty() => Some(text),
        Ok(_) => None,
        Err(err) => {
            eprintln!("input-helper: la salida de {program} no es UTF-8: {err}");
            None
        }
    }
}

/// Elige el texto efectivo: primaria si tiene contenido, si no el portapapeles.
/// Es la misma función que usa [`read_selection_from`] en producción.
pub fn pick_selection(primary: Option<String>, clipboard: Option<String>) -> Option<String> {
    primary
        .filter(|text| !text.trim().is_empty())
        .or_else(|| clipboard.filter(|text| !text.trim().is_empty()))
}

/// Lee primaria y, sólo si no hay texto, el portapapeles; la elección final la
/// hace [`pick_selection`]. El portapapeles no se consulta cuando la primaria ya
/// trae texto (evita un proceso de más).
pub fn read_selection_from<S: ClipboardSource>(source: &S) -> Option<String> {
    let primary = source.paste(PRIMARY_ARGS);
    let clipboard = match primary.as_deref() {
        Some(text) if !text.trim().is_empty() => None,
        _ => source.paste(CLIPBOARD_ARGS),
    };
    pick_selection(primary, clipboard)
}

/// Lee la selección real del entorno con `wl-paste`.
pub fn read_selection() -> Option<String> {
    read_selection_from(&WlPaste)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::time::Instant;

    /// Fuente falsa: devuelve lo configurado y registra qué argumentos se usaron.
    #[derive(Default)]
    struct FakeSource {
        primary: Option<String>,
        clipboard: Option<String>,
        calls: RefCell<Vec<Vec<String>>>,
    }

    impl ClipboardSource for FakeSource {
        fn paste(&self, args: &[&str]) -> Option<String> {
            self.calls
                .borrow_mut()
                .push(args.iter().map(|arg| (*arg).to_string()).collect());
            if args.contains(&"--primary") {
                self.primary.clone()
            } else {
                self.clipboard.clone()
            }
        }
    }

    #[test]
    fn read_selection_usa_la_primaria_si_tiene_texto() {
        let source = FakeSource {
            primary: Some("primaria".into()),
            clipboard: Some("portapapeles".into()),
            ..FakeSource::default()
        };
        assert_eq!(read_selection_from(&source), Some("primaria".to_string()));
        // Con primaria válida no se consulta el portapapeles.
        assert_eq!(*source.calls.borrow(), vec![args_to_vec(PRIMARY_ARGS)]);
    }

    #[test]
    fn read_selection_cae_al_portapapeles_si_la_primaria_esta_vacia() {
        for vacia in ["", "   ", "\n\t "] {
            let source = FakeSource {
                primary: Some(vacia.into()),
                clipboard: Some("portapapeles".into()),
                ..FakeSource::default()
            };
            assert_eq!(
                read_selection_from(&source),
                Some("portapapeles".to_string())
            );
            assert_eq!(
                *source.calls.borrow(),
                vec![args_to_vec(PRIMARY_ARGS), args_to_vec(CLIPBOARD_ARGS)]
            );
        }
    }

    #[test]
    fn read_selection_sin_texto_devuelve_none() {
        let source = FakeSource::default();
        assert_eq!(read_selection_from(&source), None);
        assert_eq!(
            *source.calls.borrow(),
            vec![args_to_vec(PRIMARY_ARGS), args_to_vec(CLIPBOARD_ARGS)]
        );
    }

    #[test]
    fn read_selection_con_error_de_primaria_usa_el_portapapeles() {
        // "error" en la fuente = `None` (binario ausente, timeout o fallo).
        let source = FakeSource {
            primary: None,
            clipboard: Some("portapapeles".into()),
            ..FakeSource::default()
        };
        assert_eq!(
            read_selection_from(&source),
            Some("portapapeles".to_string())
        );
    }

    #[test]
    fn read_selection_con_error_en_ambas_no_panickea() {
        let source = FakeSource::default();
        assert_eq!(read_selection_from(&source), None);
    }

    #[test]
    fn pick_selection_prefiere_la_primaria() {
        assert_eq!(
            pick_selection(Some("primaria".into()), Some("portapapeles".into())),
            Some("primaria".to_string())
        );
    }

    #[test]
    fn pick_selection_cae_al_portapapeles_si_la_primaria_esta_vacia() {
        for vacia in ["", "   ", "\n\t "] {
            assert_eq!(
                pick_selection(Some(vacia.into()), Some("portapapeles".into())),
                Some("portapapeles".to_string())
            );
        }
        assert_eq!(
            pick_selection(None, Some("portapapeles".into())),
            Some("portapapeles".to_string())
        );
    }

    #[test]
    fn pick_selection_sin_texto_devuelve_none() {
        assert_eq!(pick_selection(None, None), None);
        assert_eq!(pick_selection(Some(" ".into()), Some("".into())), None);
    }

    fn args_to_vec(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_string()).collect()
    }

    #[cfg(unix)]
    #[test]
    fn paste_with_devuelve_el_stdout() {
        assert_eq!(
            paste_with("printf", &["hola"], Duration::from_secs(5)),
            Some("hola".to_string())
        );
    }

    #[cfg(unix)]
    #[test]
    fn paste_with_salida_vacia_o_comando_fallido_devuelve_none() {
        assert_eq!(paste_with("printf", &[""], Duration::from_secs(5)), None);
        assert_eq!(paste_with("false", &[], Duration::from_secs(5)), None);
        // Binario inexistente: no panickea.
        assert_eq!(
            paste_with(
                "input-helper-wl-paste-inexistente",
                &[],
                Duration::from_secs(5)
            ),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn paste_with_corta_por_timeout() {
        let started = Instant::now();
        assert_eq!(
            paste_with("sleep", &["5"], Duration::from_millis(150)),
            None
        );
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "el timeout no cortó la ejecución: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn state_take_devuelve_y_limpia() {
        let state = SelectionState::default();
        assert_eq!(state.take(), None);

        state.set("hola".to_string());
        assert_eq!(state.take(), Some("hola".to_string()));
        assert_eq!(state.take(), None);
    }

    #[test]
    fn state_set_reemplaza_el_pendiente() {
        let state = SelectionState::default();
        state.set("primero".to_string());
        state.set("segundo".to_string());
        assert_eq!(state.take(), Some("segundo".to_string()));
    }
}
