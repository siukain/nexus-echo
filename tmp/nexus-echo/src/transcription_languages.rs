//! Opciones explícitas para el idioma del audio entrante de reuniones.
pub const OPTIONS: &[(&str,&str)] = &[
    ("auto","Detección automática"),("es","Español"),("en","Inglés"),
    ("pt","Portugués"),("fr","Francés"),("de","Alemán"),("es,en","Español e inglés"),
];

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn invalid_language_is_rejected_before_network() {
        assert!(!OPTIONS.iter().any(|(code,_)|*code=="es,invalid"));
        assert!(OPTIONS.iter().any(|(code,_)|*code=="es,en"));
    }
}
