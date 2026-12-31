//! `registrar`, la apertura de la base y lo que pasa cuando algo falla.

mod comun;

use std::path::Path;

use comun::*;
use nucleo::{Cambio, Error, Taller};
use serde_json::{Value, json};

fn cambio(tabla: &'static str, id: &str, campos: Vec<(&'static str, Value)>) -> Cambio {
    Cambio {
        tabla,
        id: id.into(),
        campos,
    }
}

fn clienta(id: &str, nombre: &str) -> Cambio {
    cambio(
        "clienta",
        id,
        vec![("telefono", json!("1")), ("nombre", json!(nombre))],
    )
}

fn movimiento(id: &str, cantidad: i64, creado_en: i64) -> Cambio {
    let campos = vec![
        ("articulo_id", json!("a1")),
        ("tipo", json!("compra")),
        ("cantidad", json!(cantidad)),
        ("costo", json!(0)),
        ("fecha", json!("2026-01-10")),
        ("pedido_id", json!(null)),
        ("pedido_item_id", json!(null)),
        ("grupo_id", json!("g1")),
        ("nota", json!("")),
        ("creado_en", json!(creado_en)),
    ];
    cambio("mov_stock", id, campos)
}

fn nada_guardado(t: &mut Taller) {
    assert!(volcado(t).is_empty());
    assert!(filas(t, "SELECT * FROM operacion").is_empty());
}

#[test]
fn registrar_guarda_la_operacion_y_la_aplica() {
    let mut t = Taller::en_memoria().unwrap();
    t.registrar(vec![clienta("c1", "Ana")]).unwrap();
    assert_eq!(
        filas(&mut t, "SELECT nombre, telefono FROM clienta"),
        ["nombre=Ana|telefono=1"]
    );

    let equipo = filas(&mut t, "SELECT id FROM equipo")
        .remove(0)
        .replace("id=", "");
    let op = filas(&mut t, "SELECT contenido, aplicada, enviada FROM operacion").remove(0);
    assert!(op.ends_with("|aplicada=1|enviada=0"), "{op}");
    assert!(
        op.contains(r#""campos":{"nombre":"Ana","telefono":"1"}}"#),
        "{op}"
    );
    assert!(op.contains(&format!(r#""equipo":"{equipo}""#)), "{op}");
    let reloj = filas(&mut t, "SELECT reloj FROM operacion").remove(0);
    assert!(reloj.ends_with(&format!("-0000-{equipo}")), "{reloj}");
    assert_eq!(
        filas(&mut t, "SELECT ultimo_reloj AS reloj FROM equipo"),
        [reloj]
    );
}

#[test]
fn cada_cambio_lleva_su_propio_reloj_creciente() {
    let mut t = Taller::en_memoria().unwrap();
    t.registrar(vec![clienta("c1", "Ana"), clienta("c2", "Eva")])
        .unwrap();
    t.registrar(vec![clienta("c1", "Ana Paz")]).unwrap();
    let relojes = filas(&mut t, "SELECT reloj FROM operacion ORDER BY rowid");
    assert_eq!(relojes.len(), 3);
    assert!(
        relojes[0] < relojes[1] && relojes[1] < relojes[2],
        "{relojes:?}"
    );
    assert_eq!(
        filas(&mut t, "SELECT nombre FROM clienta ORDER BY id"),
        ["nombre=Ana Paz", "nombre=Eva"]
    );
}

#[test]
fn si_un_cambio_falla_no_queda_nada() {
    let mut t = Taller::en_memoria().unwrap();
    for malo in [
        cambio("clienta", "c2", vec![("apodo", json!("x"))]),
        cambio("clienta", "c2", vec![("nombre", json!(3))]),
        cambio("proveedor", "c2", vec![]),
    ] {
        let error = t.registrar(vec![clienta("c1", "Ana"), malo]).unwrap_err();
        assert!(matches!(error, Error::CambioInvalido(_)), "{error}");
        nada_guardado(&mut t);
    }
    assert!(
        filas(
            &mut t,
            "SELECT * FROM equipo WHERE ultimo_reloj IS NOT NULL"
        )
        .is_empty()
    );
}

#[test]
fn registrar_con_lee_y_escribe_en_la_misma_transaccion() {
    let mut t = Taller::en_memoria().unwrap();
    t.registrar(vec![clienta("c1", "Ana")]).unwrap();
    let antes = t
        .registrar_con(|tx| {
            let nombre: String = tx.query_row("SELECT nombre FROM clienta", [], |f| f.get(0))?;
            Ok((vec![clienta("c2", &format!("hija de {nombre}"))], nombre))
        })
        .unwrap();
    assert_eq!(antes, "Ana");
    assert_eq!(
        filas(&mut t, "SELECT nombre FROM clienta WHERE id = 'c2'"),
        ["nombre=hija de Ana"]
    );

    let fallo: nucleo::Result<()> = t.registrar_con(|tx| {
        tx.execute("DELETE FROM clienta", [])?;
        Err(Error::CambioInvalido("a propósito".into()))
    });
    assert!(fallo.is_err());
    assert_eq!(filas(&mut t, "SELECT count(*) AS n FROM clienta"), ["n=2"]);
}

#[test]
fn repetir_un_movimiento_propio_no_lo_duplica_ni_lo_marca() {
    let mut t = Taller::en_memoria().unwrap();
    t.registrar(vec![movimiento("m1", 2000, 10)]).unwrap();
    // Doble clic: mismo identificador, unos milisegundos después.
    t.registrar(vec![movimiento("m1", 2000, 11)]).unwrap();
    assert_eq!(
        filas(&mut t, "SELECT cantidad, creado_en FROM mov_stock"),
        ["cantidad=2000|creado_en=10"]
    );
    assert_eq!(
        filas(&mut t, "SELECT count(*) AS n FROM operacion"),
        ["n=1"]
    );
    assert!(t.conflictos().unwrap().is_empty());
}

#[test]
fn despues_de_recibir_un_reloj_mayor_lo_propio_gana() {
    let mut t = Taller::en_memoria().unwrap();
    let ahora = chrono::Utc::now().timestamp_millis();
    let mut ajena = op(
        "o1",
        EQUIPO_B,
        0,
        "clienta",
        "c1",
        json!({"nombre": "De B"}),
    );
    ajena.reloj = reloj(ahora + 3_600_000, EQUIPO_B);
    t.aplicar(&[ajena]).unwrap();
    t.registrar(vec![clienta("c1", "Mío")]).unwrap();
    assert_eq!(filas(&mut t, "SELECT nombre FROM clienta"), ["nombre=Mío"]);
}

#[test]
fn al_reabrir_siguen_el_equipo_el_reloj_y_los_datos() {
    let carpeta = tempfile::tempdir().unwrap();
    let ruta = carpeta.path().join("taller.db");
    let ahora = chrono::Utc::now().timestamp_millis();
    let (equipo, futuro) = {
        let mut t = Taller::abrir(&ruta).unwrap();
        t.registrar(vec![clienta("c1", "Ana")]).unwrap();
        let mut ajena = op("o1", EQUIPO_B, 0, "clienta", "c9", json!({}));
        ajena.reloj = reloj(ahora + 3_600_000, EQUIPO_B);
        t.aplicar(std::slice::from_ref(&ajena)).unwrap();
        (filas(&mut t, "SELECT id FROM equipo"), ajena.reloj)
    };
    let mut t = Taller::abrir(&ruta).unwrap();
    assert_eq!(filas(&mut t, "SELECT id FROM equipo"), equipo);
    assert_eq!(filas(&mut t, "PRAGMA journal_mode"), ["journal_mode=wal"]);
    assert_eq!(filas(&mut t, "PRAGMA foreign_keys"), ["foreign_keys=0"]);
    assert_eq!(filas(&mut t, "PRAGMA user_version"), ["user_version=2"]);
    t.registrar(vec![clienta("c2", "Eva")]).unwrap();
    let ultimo = filas(
        &mut t,
        "SELECT reloj FROM operacion ORDER BY rowid DESC LIMIT 1",
    )
    .remove(0);
    assert!(ultimo > format!("reloj={futuro}"), "{ultimo}");
    assert_eq!(filas(&mut t, "SELECT count(*) AS n FROM clienta"), ["n=3"]);
}

/// Abre, comprueba el error y que ningún byte haya cambiado.
fn se_rechaza(ruta: &Path, es_esperado: fn(&Error) -> bool) {
    let antes = std::fs::read(ruta).unwrap();
    let error = Taller::abrir(ruta).map(|_| ()).unwrap_err();
    assert!(es_esperado(&error), "{error:?}");
    assert_eq!(std::fs::read(ruta).unwrap(), antes, "el archivo cambió");
}

fn base_con_datos(ruta: &Path) {
    let mut t = Taller::abrir(ruta).unwrap();
    let cambios = (0..200)
        .map(|i| clienta(&format!("c{i}"), &"nombre largo ".repeat(10)))
        .collect();
    t.registrar(cambios).unwrap();
}

#[test]
fn una_base_de_una_version_mas_nueva_se_rechaza_sin_tocarla() {
    let carpeta = tempfile::tempdir().unwrap();
    let ruta = carpeta.path().join("taller.db");
    base_con_datos(&ruta);
    rusqlite::Connection::open(&ruta)
        .unwrap()
        .pragma_update(None, "user_version", 3)
        .unwrap();
    se_rechaza(&ruta, |e| matches!(e, Error::VersionNueva));
}

#[test]
fn un_archivo_que_no_es_una_base_da_base_danada() {
    let carpeta = tempfile::tempdir().unwrap();
    let ruta = carpeta.path().join("taller.db");
    std::fs::write(&ruta, "esto no es una base de datos\n".repeat(500)).unwrap();
    se_rechaza(&ruta, |e| matches!(e, Error::BaseDanada));
}

#[test]
fn una_base_con_paginas_rotas_da_base_danada() {
    let carpeta = tempfile::tempdir().unwrap();
    let ruta = carpeta.path().join("taller.db");
    base_con_datos(&ruta);
    let mut bytes = std::fs::read(&ruta).unwrap();
    assert!(bytes.len() > 40_000);
    // La primera página (cabecera y esquema) queda; se rompe el resto.
    bytes[8192..].fill(0xAB);
    std::fs::write(&ruta, &bytes).unwrap();
    se_rechaza(&ruta, |e| matches!(e, Error::BaseDanada));
}

#[test]
fn un_archivo_vacio_no_pasa_por_base_nueva() {
    let carpeta = tempfile::tempdir().unwrap();
    let ruta = carpeta.path().join("taller.db");
    std::fs::write(&ruta, "").unwrap();
    se_rechaza(&ruta, |e| matches!(e, Error::BaseDanada));
}

#[test]
fn una_base_cortada_da_base_danada() {
    let carpeta = tempfile::tempdir().unwrap();
    let ruta = carpeta.path().join("taller.db");
    base_con_datos(&ruta);
    let bytes = std::fs::read(&ruta).unwrap();
    std::fs::write(&ruta, &bytes[..bytes.len() / 2]).unwrap();
    se_rechaza(&ruta, |e| matches!(e, Error::BaseDanada));
}

#[test]
fn si_la_hora_del_equipo_retrocede_lo_propio_se_aplica_igual() {
    let carpeta = tempfile::tempdir().unwrap();
    let ruta = carpeta.path().join("taller.db");
    let en_dos_dias = chrono::Utc::now().timestamp_millis() + 48 * 3_600_000;
    Taller::abrir(&ruta)
        .unwrap()
        .registrar_con(|tx| {
            tx.execute(
                "UPDATE equipo SET ultimo_reloj = ?1",
                [reloj(en_dos_dias, EQUIPO_B)],
            )?;
            Ok((Vec::new(), ()))
        })
        .unwrap();
    let mut t = Taller::abrir(&ruta).unwrap();
    t.registrar(vec![clienta("c1", "Ana")]).unwrap();
    assert_eq!(filas(&mut t, "SELECT nombre FROM clienta"), ["nombre=Ana"]);
    assert_eq!(
        filas(&mut t, "SELECT aplicada FROM operacion"),
        ["aplicada=1"]
    );
}
