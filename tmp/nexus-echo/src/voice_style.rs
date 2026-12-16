//! Etiquetas e instrucciones de estilo breves que el usuario puede combinar.
pub const SPEEDS:&[(f64,&str)]=&[(0.8,"Lenta"),(0.9,"Un poco más lenta"),(1.0,"Normal"),(1.1,"Un poco más rápida"),(1.2,"Rápida")];
pub const TONES:&[(&str,&str)]=&[
    ("","Sin estilo adicional"),
    ("Habla con calidez y naturalidad, de manera clara.","Cálida"),
    ("Habla con serenidad, de forma clara y pausada.","Serena"),
    ("Habla de manera profesional, clara y cercana.","Profesional"),
    ("Habla con energía moderada y claridad, sin exagerar.","Animada"),
];
pub fn validate_personality(text:&str)->Result<&str,&'static str> {
    let trimmed=text.trim();
    if trimmed.chars().count()>300 || trimmed.chars().any(|c|c.is_control()) {return Err(crate::i18n::text("Usa un texto de hasta 300 caracteres en una línea."))}
    Ok(trimmed)
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn validates_style_without_silently_truncating() {
        assert_eq!(validate_personality("  cálida  ").unwrap(),"cálida");
        assert!(validate_personality(&"x".repeat(301)).is_err());
        assert!(validate_personality("one\ntwo").is_err());
    }
}
