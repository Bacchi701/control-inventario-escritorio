//! Ayudas de las pruebas de base: operaciones de ejemplo y lectura de las tablas.

#![allow(dead_code)] // cada archivo de pruebas usa solo una parte

use nucleo::{Operacion, Taller};
use rusqlite::types::Value as Sql;
use serde_json::Value;

pub const EQUIPO_A: &str = "aaaaaaaa-0000-7000-8000-000000000001";
pub const EQUIPO_B: &str = "bbbbbbbb-0000-7000-8000-000000000002";
pub const EQUIPO_C: &str = "cccccccc-0000-7000-8000-000000000003";
/// Una hora pasada: nunca se rechaza por adelanto.
pub const T: i64 = 1_700_000_000_000;

pub const TABLAS: [&str; 11] = [
    "clienta",
    "articulo",
    "modelo",
    "modelo_material",
    "pedido",
    "pedido_item",
    "pedido_material",
    "ajustes",
    "mov_stock",
    "mov_dinero",
    "anulacion",
];

pub fn reloj(ms: i64, equipo: &str) -> String {
    format!("{ms:013}-0000-{equipo}")
}

/// Operación de `equipo` hecha `seg` segundos después de `T`.
pub fn op(op_id: &str, equipo: &str, seg: i64, tabla: &str, id: &str, campos: Value) -> Operacion {
    Operacion {
        v: 1,
        op_id: op_id.into(),
        equipo: equipo.into(),
        reloj: reloj(T + seg * 1000, equipo),
        tabla: tabla.into(),
        id: id.into(),
        campos: campos.as_object().unwrap().clone(),
    }
}

/// Las filas de una consulta, cada una como `columna=valor` separadas por `|`.
pub fn filas(t: &mut Taller, sql: &str) -> Vec<String> {
    t.registrar_con(|tx| {
        let mut consulta = tx.prepare(sql)?;
        let columnas: Vec<String> = consulta.column_names().map(|c| c.to_string()).collect();
        let filas = consulta
            .query_map([], |fila| {
                let mut partes = Vec::new();
                for (i, columna) in columnas.iter().enumerate() {
                    let valor = match fila.get::<_, Sql>(i)? {
                        Sql::Null => "null".into(),
                        Sql::Integer(n) => n.to_string(),
                        Sql::Text(s) => s,
                        otro => format!("{otro:?}"),
                    };
                    partes.push(format!("{columna}={valor}"));
                }
                Ok(partes.join("|"))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((Vec::new(), filas))
    })
    .unwrap()
}

/// Todas las tablas de negocio, `campo_version` y los conflictos.
pub fn volcado(t: &mut Taller) -> Vec<String> {
    let mut todo = Vec::new();
    for tabla in TABLAS {
        for fila in filas(t, &format!("SELECT * FROM {tabla} ORDER BY id")) {
            todo.push(format!("{tabla}: {fila}"));
        }
    }
    for fila in filas(t, "SELECT * FROM campo_version ORDER BY tabla, id, campo") {
        todo.push(format!("campo_version: {fila}"));
    }
    for c in t.conflictos().unwrap() {
        todo.push(format!("conflicto: {} {}", c.tabla, c.id));
    }
    todo
}
