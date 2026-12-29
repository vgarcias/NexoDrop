//! Textos en varios idiomas, uno por archivo en `locales/`.
//!
//! El núcleo y el protocolo hablan siempre en español. Cada equipo traduce al
//! suyo justo antes de mostrar un mensaje: así se entienden dos equipos con
//! idiomas distintos, y también con versiones que solo tenían español.

use serde_json::Value;
use std::{collections::BTreeMap, sync::LazyLock};

pub const DEFAULT: &str = "en";

/// Código, nombre en su propio idioma y textos.
const SOURCES: [(&str, &str, &str); 10] = [
    ("en", "English", include_str!("../locales/en.json")),
    ("es", "Español", include_str!("../locales/es.json")),
    ("zh-CN", "简体中文", include_str!("../locales/zh-CN.json")),
    ("hi", "हिन्दी", include_str!("../locales/hi.json")),
    ("ar", "العربية", include_str!("../locales/ar.json")),
    ("pt-BR", "Português (Brasil)", include_str!("../locales/pt-BR.json")),
    ("fr", "Français", include_str!("../locales/fr.json")),
    ("ru", "Русский", include_str!("../locales/ru.json")),
    ("de", "Deutsch", include_str!("../locales/de.json")),
    ("ja", "日本語", include_str!("../locales/ja.json")),
];

pub type Texts = BTreeMap<String, Value>;

static ALL: LazyLock<Vec<Texts>> = LazyLock::new(|| {
    SOURCES.iter().map(|(code, _, json)| serde_json::from_str(json).unwrap_or_else(|e| panic!("{code}: {e}"))).collect()
});

/// Mensajes del núcleo en español con su clave; antes los más concretos.
static CORE: LazyLock<Vec<(&'static str, &'static str)>> = LazyLock::new(|| {
    let mut all: Vec<_> = texts("es")
        .iter()
        .filter(|(k, _)| k.starts_with("core."))
        .filter_map(|(k, v)| Some((k.as_str(), v.as_str()?)))
        .collect();
    all.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
    all
});

pub fn languages() -> Vec<(&'static str, &'static str)> {
    SOURCES.iter().map(|(code, name, _)| (*code, *name)).collect()
}

pub fn is_known(lang: &str) -> bool {
    SOURCES.iter().any(|(code, ..)| *code == lang)
}

pub fn texts(lang: &str) -> &'static Texts {
    let i = SOURCES.iter().position(|(code, ..)| *code == lang).unwrap_or(0);
    &ALL[i]
}

/// Texto fijo con sus huecos `{nombre}` rellenos.
pub fn text(lang: &str, key: &str, args: &[(&str, &str)]) -> String {
    fill(texts(lang).get(key).and_then(Value::as_str).unwrap_or(key), lang, args)
}

/// Una sola pasada: un nombre que contenga `{0}` no se vuelve a rellenar.
fn fill(template: &str, lang: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some((before, name, after)) = next_gap(rest) {
        out += before;
        match args.iter().find(|(n, _)| *n == name) {
            // En árabe, un nombre latino se aísla para que no desordene la frase.
            Some((_, v)) if lang == "ar" => out += &format!("\u{2068}{v}\u{2069}"),
            Some((_, v)) => out += v,
            None => out += &format!("{{{name}}}"),
        }
        rest = after;
    }
    out + rest
}

fn next_gap(s: &str) -> Option<(&str, &str, &str)> {
    let open = s.find('{')?;
    let close = open + s[open..].find('}')?;
    Some((&s[..open], &s[open + 1..close], &s[close + 1..]))
}

/// Traduce un mensaje del núcleo, propio o llegado del otro equipo. Lo que no
/// se reconoce, como un error de Windows, se deja tal cual.
pub fn message(lang: &str, msg: &str) -> String {
    for &(key, template) in CORE.iter() {
        let Some(found) = parse(template, msg) else { continue };
        let args: Vec<(&str, String)> = found
            .into_iter()
            .map(|(name, quoted, v)| (name, if quoted { v.to_string() } else { message(lang, v) }))
            .collect();
        let args: Vec<(&str, &str)> = args.iter().map(|(n, v)| (*n, v.as_str())).collect();
        return text(lang, key, &args);
    }
    msg.into()
}

/// Línea de un archivo que ha fallado: `ruta: motivo`. Una ruta de Windows no
/// puede contener dos puntos.
pub fn failed_line(lang: &str, line: &str) -> String {
    match line.split_once(": ") {
        Some((path, why)) => format!("{path}: {}", message(lang, why)),
        None => line.into(),
    }
}

/// Huecos de `template` en `msg`: nombre, si va entre «comillas» (es un nombre
/// de archivo y no se traduce) y contenido.
fn parse<'a>(template: &'a str, msg: &'a str) -> Option<Vec<(&'a str, bool, &'a str)>> {
    let mut found = vec![];
    let (mut t, mut m) = (template, msg);
    while let Some((before, name, after)) = next_gap(t) {
        m = m.strip_prefix(before)?;
        let literal = &after[..after.find('{').unwrap_or(after.len())];
        let end = match (literal.is_empty(), after.contains('{')) {
            (true, _) => m.len(),
            (false, true) => m.find(literal)?,
            (false, false) => m.strip_suffix(literal)?.len(),
        };
        found.push((name, before.ends_with('«'), &m[..end]));
        (t, m) = (after, &m[end..]);
    }
    (t == m).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn gaps(mut s: &str) -> BTreeSet<&str> {
        let mut all = BTreeSet::new();
        while let Some((_, name, after)) = next_gap(s) {
            all.insert(name);
            s = after;
        }
        all
    }

    fn forms(v: &Value) -> Vec<&str> {
        match v {
            Value::String(s) => vec![s],
            Value::Object(o) => o.values().map(|v| v.as_str().unwrap()).collect(),
            _ => panic!("tipo inesperado"),
        }
    }

    #[test]
    fn every_language_is_complete() {
        for (code, ..) in SOURCES {
            assert!(texts(code).keys().eq(texts(DEFAULT).keys()), "{code}: claves distintas");
            for (key, v) in texts(code) {
                let base = &texts(DEFAULT)[key];
                assert_eq!(v.is_object(), base.is_object(), "{code} {key}");
                assert!(v.is_string() || v.get("other").is_some(), "{code} {key}: falta «other»");
                let expected = gaps(base.get("other").unwrap_or(base).as_str().unwrap());
                for form in forms(v) {
                    assert!(!form.trim().is_empty(), "{code} {key}: vacío");
                    // «Un archivo» puede no llevar número; ninguna forma inventa huecos.
                    assert!(gaps(form).is_subset(&expected), "{code} {key}: {form}");
                }
                let other = v.get("other").unwrap_or(v).as_str().unwrap();
                assert_eq!(gaps(other), expected, "{code} {key}: huecos");
            }
        }
    }

    #[test]
    fn core_messages_are_recognised() {
        for (key, v) in texts("es").iter().filter(|(k, _)| k.starts_with("core.")) {
            let v = v.as_str().unwrap();
            let sample = fill(v, "es", &[("0", "x1"), ("1", "x2")]);
            assert_eq!(message("es", &sample), sample, "{key}");
            assert_eq!(message("en", &sample), text("en", key, &[("0", "x1"), ("1", "x2")]), "{key}");
        }
    }

    #[test]
    fn reasons_inside_are_translated_but_names_are_not() {
        assert_eq!(message("en", "No se puede leer «ya no existe»: ya no existe"), "Can't read “ya no existe”: it no longer exists");
        assert_eq!(message("en", "El otro equipo no admite este envío: «a{0}»: ruta no permitida."), "The other computer does not accept this transfer: “a{0}”: path not allowed.");
        assert_eq!(failed_line("en", "Fotos/a.jpg: no queda espacio en el disco"), "Fotos/a.jpg: there is no space left on the disk");
        assert_eq!(message("en", "Access is denied. (os error 5)"), "Access is denied. (os error 5)");
    }

    #[test]
    fn unknown_language_uses_english() {
        assert_eq!(text("xx", "history", &[]), "History");
    }
}
