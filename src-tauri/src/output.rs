//! Normalización de la respuesta cruda del modelo.
//!
//! El contrato del backend es devolver siempre texto plano: sin fences de
//! markdown y sin comillas envolventes que el modelo haya agregado.

/// Limpia la salida del modelo: recorta espacios, quita un bloque markdown
/// envolvente y quita comillas envolventes coincidentes.
///
/// No toca el contenido interno del texto.
pub fn clean_output(raw: &str) -> String {
    let trimmed = raw.trim();
    let unfenced = strip_markdown_fences(trimmed).trim();
    let unquoted = strip_quotes(unfenced).trim();
    unquoted.to_string()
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

/// Quita comillas envolventes coincidentes: `"…"`, `'…'`, `“…”`, `‘…’`.
fn strip_quotes(text: &str) -> &str {
    let mut chars = text.chars();
    let (Some(first), Some(last)) = (chars.next(), text.chars().last()) else {
        return text;
    };
    if chars.next().is_none() {
        // Un único carácter: no puede haber comillas envolventes.
        return text;
    }

    let matching = matches!(
        (first, last),
        ('"', '"') | ('\'', '\'') | ('“', '”') | ('‘', '’')
    );
    if !matching {
        return text;
    }

    let start = first.len_utf8();
    let end = text.len() - last.len_utf8();
    if start > end {
        return text;
    }
    &text[start..end]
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
    fn respeta_comillas_internas() {
        assert_eq!(
            clean_output("Ella dijo \"hola\" y se fue."),
            "Ella dijo \"hola\" y se fue."
        );
    }

    #[test]
    fn quita_fence_y_comillas_combinadas() {
        assert_eq!(clean_output("```\n\"Hola mundo\"\n```"), "Hola mundo");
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
