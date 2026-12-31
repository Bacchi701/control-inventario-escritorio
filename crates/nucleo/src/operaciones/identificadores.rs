//! Identificadores de filas y operaciones, siempre en minúsculas.

use uuid::Uuid;

const ESPACIO: Uuid = Uuid::from_u128(0x6f1c0b52_4f0e_5c0a_9b57_2d3f6a8e1c01);

/// UUID v7 para una fila u operación nueva.
pub fn nuevo() -> String {
    Uuid::now_v7().to_string()
}

/// Consumo inicial: el mismo en los dos equipos para el mismo ciclo del pedido.
pub fn consumo(pedido: &str, item: &str, articulo: &str, ciclo: i64) -> String {
    calculado(&format!("consumo|{pedido}|{item}|{articulo}|{ciclo}"))
}

pub fn anulacion(mov: &str) -> String {
    calculado(&format!("anula|{mov}"))
}

pub fn reemplazo(mov: &str) -> String {
    calculado(&format!("corrige|{mov}"))
}

fn calculado(nombre: &str) -> String {
    Uuid::new_v5(&ESPACIO, nombre.as_bytes()).to_string()
}

/// El movimiento número `n`, desde 1, que acompaña al principal de la acción `clave`.
pub fn acompanante(clave: &str, n: usize) -> String {
    calculado(&format!("grupo|{clave}|{n}"))
}
