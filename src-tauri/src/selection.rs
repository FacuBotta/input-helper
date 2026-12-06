//! Lectura de la selección de Wayland para el atajo de Hyprland.
//!
//! El keybind relanza el binario con `--from-selection`: se lee la selección
//! primaria (lo último que quedó seleccionado con el mouse o el teclado) y, si
//! no hay nada, el portapapeles normal. `wl-paste` se ejecuta como proceso
//! externo de `wl-clipboard` (nunca `xclip`, ver `AGENTS.md`). Un fallo no es
//! un error de la app: simplemente no hay texto para cargar.

use std::process::Command;
use std::sync::Mutex;

/// Evento que la UI escucha para pedir el texto pendiente.
pub const SELECTION_EVENT: &str = "selection-received";

/// Backend de `wl-clipboard` usado con `--primary` y sin salto de línea final.
const WL_PASTE: &str = "wl-paste";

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

/// Ejecuta `wl-paste` con los argumentos dados. Devuelve `None` (nunca panickea)
/// si el binario no existe, si el comando falla o si el texto viene vacío.
fn wl_paste(args: &[&str]) -> Option<String> {
    let output = match Command::new(WL_PASTE).args(args).output() {
        Ok(output) => output,
        Err(err) => {
            eprintln!("input-helper: no se pudo ejecutar {WL_PASTE} {args:?}: {err}");
            return None;
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        eprintln!(
            "input-helper: {WL_PASTE} {args:?} terminó con {}: {}",
            output.status,
            stderr.trim()
        );
        return None;
    }

    match String::from_utf8(output.stdout) {
        Ok(text) if !text.trim().is_empty() => Some(text),
        Ok(_) => None,
        Err(err) => {
            eprintln!("input-helper: la salida de {WL_PASTE} no es UTF-8: {err}");
            None
        }
    }
}

/// Elige el texto efectivo: primaria si tiene contenido, si no el portapapeles.
/// Separado de la ejecución de procesos para poder testearlo.
pub fn pick_selection(primary: Option<String>, clipboard: Option<String>) -> Option<String> {
    primary
        .filter(|text| !text.trim().is_empty())
        .or_else(|| clipboard.filter(|text| !text.trim().is_empty()))
}

/// Lee la selección con `wl-paste --primary --no-newline` y cae al portapapeles
/// normal si la primaria falla o está vacía.
pub fn read_selection() -> Option<String> {
    let primary = wl_paste(&["--primary", "--no-newline"]);
    if primary.is_some() {
        return primary;
    }
    wl_paste(&["--no-newline"])
}

#[cfg(test)]
mod tests {
    use super::*;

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
