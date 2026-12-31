//! FORMATO.md §5: largos máximos al escribir; al recibir no se rechaza nada.

mod comun;

use comun::*;
use nucleo::{Cambio, Error, Taller};
use serde_json::json;

fn cambio(tabla: &'static str, campo: &'static str, texto: String) -> Cambio {
    Cambio {
        tabla,
        id: "x".into(),
        campos: vec![(campo, json!(texto))],
    }
}

const TOPES: [(&str, &str, usize); 6] = [
    ("clienta", "nombre", 200),
    ("pedido_item", "descripcion", 200),
    ("clienta", "telefono", 100),
    ("clienta", "notas", 4000),
    ("clienta", "medidas", 6000),
    ("pedido", "notas", 4000),
];

#[test]
fn cada_campo_admite_justo_su_largo_en_caracteres() {
    for (tabla, campo, tope) in TOPES {
        let mut t = Taller::en_memoria().unwrap();
        // Caracteres de varios bytes: cuentan caracteres, no bytes.
        t.registrar(vec![cambio(tabla, campo, "ñ".repeat(tope))])
            .unwrap();
        let error = t
            .registrar(vec![cambio(tabla, campo, "a".repeat(tope + 1))])
            .unwrap_err();
        assert!(
            matches!(error, Error::DatoLargo(c) if c == campo),
            "{tabla}.{campo}: {error:?}"
        );
    }
}

#[test]
fn la_nota_de_un_movimiento_admite_mil_caracteres() {
    let mut t = Taller::en_memoria().unwrap();
    let gasto = |id: &str, largo: usize| Cambio {
        tabla: "mov_dinero",
        id: id.into(),
        campos: vec![
            ("tipo", json!("gasto")),
            ("importe", json!(100)),
            ("fecha", json!("2026-01-01")),
            ("pedido_id", json!(null)),
            ("grupo_id", json!(id)),
            ("nota", json!("n".repeat(largo))),
            ("creado_en", json!(1)),
        ],
    };
    t.registrar(vec![gasto("m1", 1000)]).unwrap();
    assert!(matches!(
        t.registrar(vec![gasto("m2", 1001)]),
        Err(Error::DatoLargo("nota"))
    ));
}

#[test]
fn ninguna_operacion_propia_pasa_de_48000_bytes() {
    let mut t = Taller::en_memoria().unwrap();
    // Dentro de cada largo, pero escapado ocupa seis bytes por carácter.
    let pesado = Cambio {
        tabla: "clienta",
        id: "c1".into(),
        campos: vec![
            ("nombre", json!("Ana")),
            ("notas", json!("\u{1}".repeat(4000))),
            ("medidas", json!("\u{1}".repeat(6000))),
        ],
    };
    assert!(matches!(
        t.registrar(vec![pesado]),
        Err(Error::DatoLargo("operación"))
    ));
    assert!(filas(&mut t, "SELECT * FROM operacion").is_empty());
}

#[test]
fn lo_que_llega_de_otro_equipo_no_se_rechaza_por_largo() {
    let mut t = Taller::en_memoria().unwrap();
    let largo = "a".repeat(60_000);
    t.aplicar(&[op(
        "o1",
        EQUIPO_B,
        0,
        "clienta",
        "c1",
        json!({"nombre": largo, "creado_en": T}),
    )])
    .unwrap();
    assert_eq!(
        filas(&mut t, "SELECT length(nombre) AS n FROM clienta"),
        ["n=60000"]
    );
}
