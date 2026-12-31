//! Lo que la ventana pide y anota, como métodos de `Taller`, un archivo por tema.
//!
//! Los identificadores (`clave` o `id`) los crea la ventana con `identificadores::nuevo()`
//! al abrir el formulario: repetir la llamada no duplica nada.

mod ajustes;
mod carga;
mod clientas;
mod dinero;
mod historial;
mod inventario;
mod movimientos;
mod pedidos;

pub use ajustes::Ajustes;
pub use clientas::{Clienta, ClientaResumen, Medida};
pub use dinero::{DesgloseCaja, ResumenDinero};
pub use historial::Suceso;
pub use inventario::{
    ArticuloEditable, ArticuloResumen, Faltante, MaterialModelo, MaterialModeloEditable, Modelo,
    ModeloEditable,
};
pub use movimientos::{
    ClaseMovimiento, MovimientoDinero, MovimientoStock, TipoArticulo, TipoDinero, TipoStock,
};
pub use pedidos::{
    ConsumoPrevisto, ConsumoReal, Destino, DetalleItem, FiltroPedidos, ItemEditable,
    MaterialEditable, MaterialPedido, Motivo, MovimientoEnConflicto, PedidoDetalle, PedidoEditable,
    PedidoResumen, VersionMovimiento,
};

pub use crate::calculo::CantidadArticulo;

use chrono::NaiveDate;
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::formato::{TOPE, TOPE_UNIDADES};
use crate::operaciones::Cambio;

pub(crate) fn ahora_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub(crate) fn texto_fecha(fecha: NaiveDate) -> String {
    fecha.format("%Y-%m-%d").to_string()
}

/// Una fecha mal escrita en los datos queda como la más antigua.
pub(crate) fn leer_dia(texto: &str) -> NaiveDate {
    texto.parse().unwrap_or(NaiveDate::MIN)
}

/// Para buscar: sin mayúsculas ni tildes, y la ñ como n, porque mucha gente escribe sin ella.
pub(crate) fn para_buscar(texto: &str) -> String {
    plegar(texto).replace('ñ', "n")
}

/// Para ordenar: como el abecedario, con la ñ después de toda la n.
pub(crate) fn para_ordenar(texto: &str) -> String {
    // DEL va después de las letras ASCII: "nz" < "ñ" < "o".
    plegar(texto).replace('ñ', "n\u{7f}")
}

/// Sin mayúsculas ni tildes, con la ñ compuesta.
fn plegar(texto: &str) -> String {
    let mut plegado = String::with_capacity(texto.len());
    for c in texto.chars().flat_map(char::to_lowercase) {
        match c {
            'á' | 'à' => plegado.push('a'),
            'é' | 'è' => plegado.push('e'),
            'í' | 'ì' => plegado.push('i'),
            'ó' | 'ò' => plegado.push('o'),
            'ú' | 'ù' | 'ü' => plegado.push('u'),
            // Tildes escritas como carácter aparte.
            '\u{0303}' if plegado.ends_with('n') => {
                plegado.pop();
                plegado.push('ñ');
            }
            '\u{0300}'..='\u{036f}' => {}
            otro => plegado.push(otro),
        }
    }
    plegado
}

pub(crate) fn positivo(n: i64, dato: &'static str) -> Result<()> {
    exigir((1..=TOPE).contains(&n), dato)
}

pub(crate) fn no_negativo(n: i64, dato: &'static str) -> Result<()> {
    exigir((0..=TOPE).contains(&n), dato)
}

/// Los minutos de un ítem o de un modelo.
pub(crate) fn minutos_validos(n: i64) -> Result<()> {
    exigir((0..=TOPE_UNIDADES).contains(&n), "minutos")
}

pub(crate) fn exigir(vale: bool, dato: &'static str) -> Result<()> {
    if vale {
        Ok(())
    } else {
        Err(Error::DatoInvalido(dato))
    }
}

/// Falla si no hay una ficha completa con ese `id`.
pub(crate) fn exigir_ficha(conn: &Connection, tabla: &'static str, id: &str) -> Result<()> {
    let sql = format!("SELECT 1 FROM {tabla} WHERE id = ?1 AND creado_en IS NOT NULL");
    if conn.prepare_cached(&sql)?.exists([id])? {
        Ok(())
    } else {
        Err(Error::NoExiste(tabla))
    }
}

/// El cambio que deja la ficha con estos valores: completa si es nueva, solo lo distinto
/// si ya existe, y ninguno si no cambia nada.
pub(crate) fn ficha(
    conn: &Connection,
    tabla: &'static str,
    id: &str,
    mut campos: Vec<(&'static str, Value)>,
) -> Result<Option<Cambio>> {
    let mut columnas = vec!["creado_en"];
    columnas.extend(campos.iter().map(|(columna, _)| *columna));
    let sql = format!("SELECT {} FROM {tabla} WHERE id = ?1", columnas.join(", "));
    let guardada: Option<Vec<Sql>> = conn
        .prepare_cached(&sql)?
        .query_row([id], |f| (0..columnas.len()).map(|i| f.get(i)).collect())
        .optional()?;
    match guardada {
        Some(valores) if valores.first() != Some(&Sql::Null) => {
            let mut viejos = valores.into_iter().skip(1);
            campos.retain(|(_, nuevo)| {
                let viejo = match viejos.next() {
                    Some(Sql::Integer(n)) => json!(n),
                    Some(Sql::Text(s)) => json!(s),
                    _ => Value::Null,
                };
                viejo != *nuevo
            });
        }
        _ => campos.push(("creado_en", json!(ahora_ms()))),
    }
    Ok((!campos.is_empty()).then(|| Cambio {
        tabla,
        id: id.into(),
        campos,
    }))
}
