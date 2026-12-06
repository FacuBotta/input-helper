//! Normalización de la respuesta cruda del modelo.
//!
//! El contrato del backend es devolver siempre texto plano: sin fences de
//! markdown y sin comillas envolventes que el modelo haya agregado.

/// Cantidad máxima de pasadas de limpieza (cubre combinaciones como
/// comillas por fuera de un fence). Es un tope duro: nunca hay loops.
const MAX_PASSES: usize = 3;

/// Limpia la salida del modelo aplicando la limpieza hasta llegar a un punto
/// fijo: recorta espacios, quita bloques markdown envolventes y comillas
/// envolventes. No toca el contenido interno del texto.
pub fn clean_output(raw: &str) -> String {
    let mut current = raw.trim().to_string();
    for _ in 0..MAX_PASSES {
        let next = clean_once(&current);
        if next == current {
            break;
        }
        current = next;
    }
    current
}

/// Una pasada de limpieza: fence envolvente y comillas envolventes.
fn clean_once(text: &str) -> String {
    let trimmed = text.trim();
    let unfenced = strip_markdown_fences(trimmed).trim();
    strip_quotes(unfenced).trim().to_string()
}

/// Si el texto es un único bloque ```...```, devuelve su contenido interior.
fn strip_markdown_fences(text: &str) -> &str {
    let Some(after_open) = text.strip_prefix("```") else {
        return text;
    };

    // El fence de apertura puede llevar un tag de lenguaje (```text, ```md…).
    let inner = match after_open.find('\n') {
        Some(newline) => &after_open[newline + 1..],
        None => return text,
    };

    // Sólo quitamos las fences si hay un cierre; si no, el texto no es un bloque.
    let trimmed_end = inner.trim_end();
    match trimmed_end.strip_suffix("```") {
        Some(closing) => closing.trim_start_matches('\n'),
        None => text,
    }
}

/// Quita comillas que envuelven **todo** el texto: `"…"`, `'…'`, `“…”`, `‘’`.
///
/// Sólo se quitan si el delimitador de cierre no aparece en el interior; si
/// vuelve a aparecer, el texto es un diálogo u otro uso legítimo y se deja
/// intacto (nunca se mutila el contenido interno).
fn strip_quotes(text: &str) -> &str {
    let Some((_, open)) = text.char_indices().next() else {
        return text;
    };
    let Some((close_index, close)) = text.char_indices().next_back() else {
        return text;
    };
    if close_index == 0 {
        // Un único carácter: no puede haber comillas envolventes.
        return text;
    }

    let expected_close = match open {
        '"' => '"',
        '\'' => '\'',
        '“' => '”',
        '‘' => '’',
        _ => return text,
    };
    if close != expected_close {
        return text;
    }

    let interior = &text[open.len_utf8()..close_index];
    if interior.is_empty() || interior.contains(close) {
        return text;
    }
    interior
}

#[cfg(test)]
mod tests {
    use super::clean_output;

    #[test]
    fn texto_normal_intacto() {
        assert_eq!(
            clean_output("La casa es verde y el jardín, grande."),
            "La casa es verde y el jardín, grande."
        );
    }

    #[test]
    fn quita_espacios_y_saltos_extra() {
        assert_eq!(clean_output("\n\n  Hola mundo  \n\n"), "Hola mundo");
    }

    #[test]
    fn quita_fence_simple() {
        assert_eq!(clean_output("```\nHola mundo\n```"), "Hola mundo");
    }

    #[test]
    fn quita_fence_con_tag_de_lenguaje() {
        assert_eq!(clean_output("```text\nHola mundo\n```"), "Hola mundo");
    }

    #[test]
    fn quita_comillas_dobles() {
        assert_eq!(clean_output("\"Hola mundo\""), "Hola mundo");
    }

    #[test]
    fn quita_comillas_simples() {
        assert_eq!(clean_output("'Hola mundo'"), "Hola mundo");
    }

    #[test]
    fn quita_comillas_tipograficas() {
        assert_eq!(clean_output("“Hola mundo”"), "Hola mundo");
    }

    #[test]
    fn quita_comillas_tipograficas_simples() {
        assert_eq!(clean_output("‘Hola mundo’"), "Hola mundo");
    }

    #[test]
    fn respeta_comillas_internas() {
        assert_eq!(
            clean_output("Ella dijo \"hola\" y se fue."),
            "Ella dijo \"hola\" y se fue."
        );
    }

    #[test]
    fn dialogo_con_comillas_dobles_intacto() {
        let dialogue = "\"Hola\", dijo ella, \"chau\"";
        assert_eq!(clean_output(dialogue), dialogue);
    }

    #[test]
    fn dialogo_con_comillas_simples_intacto() {
        let dialogue = "'Hola' y 'chau'";
        assert_eq!(clean_output(dialogue), dialogue);
    }

    #[test]
    fn dialogo_con_comillas_tipograficas_intacto() {
        let dialogue = "“Hola”, dijo ella, “chau”";
        assert_eq!(clean_output(dialogue), dialogue);
    }

    #[test]
    fn comillas_vacias_no_se_fuerzan() {
        assert_eq!(clean_output("\"\""), "\"\"");
    }

    #[test]
    fn quita_fence_y_comillas_combinadas() {
        assert_eq!(clean_output("```\n\"Hola mundo\"\n```"), "Hola mundo");
    }

    #[test]
    fn quita_comillas_alrededor_de_un_fence() {
        assert_eq!(clean_output("\"```\nHola mundo\n```\""), "Hola mundo");
    }

    #[test]
    fn fence_sin_cierre_no_se_rompe() {
        assert_eq!(clean_output("```text\nHola"), "```text\nHola");
    }

    #[test]
    fn solo_una_comilla_no_se_quita() {
        assert_eq!(clean_output("\""), "\"");
    }
}
