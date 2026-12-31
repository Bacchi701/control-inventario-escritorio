use super::{Reloj, identificadores};

const EQUIPO: &str = "aaaaaaaa-0000-7000-8000-000000000001";
const OTRO: &str = "bbbbbbbb-0000-7000-8000-000000000002";
const T: i64 = 1_798_100_000_000;
const DIA: i64 = 86_400_000;

#[test]
fn el_limite_de_adelanto_es_de_24_horas() {
    let mut reloj = Reloj::new(EQUIPO, None);
    assert!(!reloj.recibir(&format!("{}-0000-{OTRO}", T + DIA + 1), T));
    assert_eq!(reloj.actual(), None);
    assert!(reloj.recibir(&format!("{}-0000-{OTRO}", T + DIA), T));
}

#[test]
fn con_la_hora_retrocediendo_cada_reloj_ordena_despues() {
    let mut reloj = Reloj::new(EQUIPO, None);
    let mut anterior = String::new();
    for i in 0..70_000 {
        let nuevo = reloj.siguiente(T - i);
        assert!(nuevo > anterior, "{nuevo} no va después de {anterior}");
        anterior = nuevo;
    }
    // 65.536 en el primer milisegundo y el resto en el siguiente.
    assert_eq!(anterior, format!("{}-116f-{EQUIPO}", T + 1));
}

#[test]
fn un_texto_que_no_es_exacto_se_rechaza() {
    let mut reloj = Reloj::new(EQUIPO, None);
    for malo in [
        format!("{T}-000A-{OTRO}"),
        format!("{T}-0000-{}", OTRO.to_uppercase()),
        format!("{T}-000-{OTRO}"),
        format!("+{}-0000-{OTRO}", T / 10),
        format!("{T}-0000-{OTRO} "),
        format!("{T}-0000-{}", &OTRO[1..]),
        "ñ".repeat(28),
    ] {
        assert!(!reloj.recibir(&malo, T), "se aceptó {malo}");
    }
    assert_eq!(reloj.actual(), None);
}

#[test]
fn un_identificador_nuevo_es_uuid_v7_en_minusculas_y_no_se_repite() {
    let a = identificadores::nuevo();
    let b = identificadores::nuevo();
    let u = uuid::Uuid::parse_str(&a).unwrap();
    assert_eq!(u.get_version_num(), 7);
    assert_eq!(a, a.to_lowercase());
    assert_eq!(a.len(), 36);
    assert!(b > a);
}
