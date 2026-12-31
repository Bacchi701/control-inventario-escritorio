//! Movimientos de stock y de dinero: sus tipos, cómo se leen, cómo se escriben y lo que
//! cuesta una cantidad hoy.

use chrono::NaiveDate;
use rusqlite::{Connection, Params, Row};
use serde_json::json;

use super::{ahora_ms, leer_dia, texto_fecha};
use crate::calculo::{Entrada, StockArticulo, costo_actual, saturar};
use crate::error::Result;
use crate::operaciones::{Cambio, identificadores};

macro_rules! con_clave {
    ($(#[$doc:meta])* $nombre:ident { $($variante:ident = $clave:literal),+ }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
        pub enum $nombre {
            #[default]
            $($variante),+
        }

        impl $nombre {
            /// Texto con que se guarda y se sincroniza.
            pub fn clave(self) -> &'static str {
                match self {
                    $($nombre::$variante => $clave),+
                }
            }

            pub fn desde_clave(clave: &str) -> Option<$nombre> {
                match clave {
                    $($clave => Some($nombre::$variante),)+
                    _ => None,
                }
            }
        }
    };
}

con_clave!(TipoArticulo {
    Material = "material",
    Prenda = "prenda"
});
con_clave!(TipoStock {
    Inicial = "inicial",
    Compra = "compra",
    Consumo = "consumo",
    Produccion = "produccion",
    Venta = "venta",
    Ajuste = "ajuste",
    Recuperado = "recuperado",
    Merma = "merma"
});
con_clave!(TipoDinero {
    PagoPedido = "pago_pedido",
    PagoPrevio = "pago_previo",
    Venta = "venta",
    Compra = "compra",
    Gasto = "gasto",
    Devolucion = "devolucion"
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaseMovimiento {
    Stock,
    Dinero,
}

impl ClaseMovimiento {
    pub(crate) fn tabla(self) -> &'static str {
        match self {
            ClaseMovimiento::Stock => "mov_stock",
            ClaseMovimiento::Dinero => "mov_dinero",
        }
    }
}

/// Un movimiento vigente de stock. `cantidad` en milésimas, con signo.
#[derive(Debug, Clone, PartialEq)]
pub struct MovimientoStock {
    pub id: String,
    pub articulo_id: String,
    pub articulo: String,
    pub unidad: String,
    pub tipo: TipoStock,
    pub cantidad: i64,
    pub costo: i64,
    pub fecha: NaiveDate,
    pub pedido_id: Option<String>,
    pub pedido_item_id: Option<String>,
    pub clienta: Option<String>,
    pub grupo_id: String,
    pub nota: String,
    pub creado_en: i64,
    pub se_puede_deshacer: bool,
    /// Los de una producción no: se deshace y se vuelve a anotar.
    pub se_puede_corregir: bool,
}

/// Un movimiento vigente de dinero.
#[derive(Debug, Clone, PartialEq)]
pub struct MovimientoDinero {
    pub id: String,
    pub tipo: TipoDinero,
    pub importe: i64,
    pub fecha: NaiveDate,
    pub pedido_id: Option<String>,
    pub clienta: Option<String>,
    pub grupo_id: String,
    pub nota: String,
    pub creado_en: i64,
    pub se_puede_deshacer: bool,
    pub se_puede_corregir: bool,
}

/// Movimientos vigentes de stock, del más nuevo al más viejo. `donde` usa el alias `m`;
/// uno de un tipo desconocido se omite.
pub(crate) fn stock(
    conn: &Connection,
    donde: &str,
    params: impl Params,
) -> Result<Vec<MovimientoStock>> {
    let sql = format!(
        "SELECT m.id, m.articulo_id, coalesce(a.nombre, ''), coalesce(a.unidad, ''), m.tipo,
                m.cantidad, m.costo, m.fecha, m.pedido_id, m.pedido_item_id, c.nombre,
                m.grupo_id, m.nota, m.creado_en
         FROM stock_vigente m
         LEFT JOIN articulo a ON a.id = m.articulo_id
         LEFT JOIN pedido p ON p.id = m.pedido_id
         LEFT JOIN clienta c ON c.id = p.clienta_id
         WHERE {donde}
         ORDER BY m.fecha DESC, m.creado_en DESC, m.id DESC"
    );
    let leer = |f: &Row| {
        let Some(tipo) = TipoStock::desde_clave(&f.get::<_, String>(4)?) else {
            return Ok(None);
        };
        Ok(Some(MovimientoStock {
            id: f.get(0)?,
            articulo_id: f.get(1)?,
            articulo: f.get(2)?,
            unidad: f.get(3)?,
            tipo,
            cantidad: f.get(5)?,
            costo: f.get(6)?,
            fecha: leer_dia(&f.get::<_, String>(7)?),
            pedido_id: f.get(8)?,
            pedido_item_id: f.get(9)?,
            clienta: f.get(10)?,
            grupo_id: f.get(11)?,
            nota: f.get(12)?,
            creado_en: f.get(13)?,
            se_puede_deshacer: true,
            se_puede_corregir: tipo != TipoStock::Produccion,
        }))
    };
    let mut consulta = conn.prepare_cached(&sql)?;
    let filas = consulta.query_map(params, leer)?;
    Ok(filas
        .filter_map(rusqlite::Result::transpose)
        .collect::<rusqlite::Result<_>>()?)
}

/// Movimientos vigentes de dinero, del más nuevo al más viejo. `donde` usa el alias `m`.
pub(crate) fn dinero(
    conn: &Connection,
    donde: &str,
    params: impl Params,
) -> Result<Vec<MovimientoDinero>> {
    let sql = format!(
        "SELECT m.id, m.tipo, m.importe, m.fecha, m.pedido_id, c.nombre, m.grupo_id, m.nota,
                m.creado_en
         FROM dinero_vigente m
         LEFT JOIN pedido p ON p.id = m.pedido_id
         LEFT JOIN clienta c ON c.id = p.clienta_id
         WHERE {donde}
         ORDER BY m.fecha DESC, m.creado_en DESC, m.id DESC"
    );
    let leer = |f: &Row| {
        let Some(tipo) = TipoDinero::desde_clave(&f.get::<_, String>(1)?) else {
            return Ok(None);
        };
        Ok(Some(MovimientoDinero {
            id: f.get(0)?,
            tipo,
            importe: f.get(2)?,
            fecha: leer_dia(&f.get::<_, String>(3)?),
            pedido_id: f.get(4)?,
            clienta: f.get(5)?,
            grupo_id: f.get(6)?,
            nota: f.get(7)?,
            creado_en: f.get(8)?,
            se_puede_deshacer: true,
            se_puede_corregir: true,
        }))
    };
    let mut consulta = conn.prepare_cached(&sql)?;
    let filas = consulta.query_map(params, leer)?;
    Ok(filas
        .filter_map(rusqlite::Result::transpose)
        .collect::<rusqlite::Result<_>>()?)
}

pub(crate) struct NuevoStock {
    pub id: String,
    pub articulo_id: String,
    pub tipo: TipoStock,
    pub cantidad: i64,
    pub costo: i64,
    pub fecha: NaiveDate,
    pub pedido_id: Option<String>,
    pub pedido_item_id: Option<String>,
    pub grupo_id: String,
    pub nota: String,
}

impl NuevoStock {
    pub(crate) fn cambio(self) -> Cambio {
        Cambio {
            tabla: "mov_stock",
            id: self.id,
            campos: vec![
                ("articulo_id", json!(self.articulo_id)),
                ("tipo", json!(self.tipo.clave())),
                ("cantidad", json!(self.cantidad)),
                ("costo", json!(self.costo)),
                ("fecha", json!(texto_fecha(self.fecha))),
                ("pedido_id", json!(self.pedido_id)),
                ("pedido_item_id", json!(self.pedido_item_id)),
                ("grupo_id", json!(self.grupo_id)),
                ("nota", json!(self.nota)),
                ("creado_en", json!(ahora_ms())),
            ],
        }
    }
}

pub(crate) struct NuevoDinero {
    pub id: String,
    pub tipo: TipoDinero,
    pub importe: i64,
    pub fecha: NaiveDate,
    pub pedido_id: Option<String>,
    pub grupo_id: String,
    pub nota: String,
}

impl NuevoDinero {
    pub(crate) fn cambio(self) -> Cambio {
        Cambio {
            tabla: "mov_dinero",
            id: self.id,
            campos: vec![
                ("tipo", json!(self.tipo.clave())),
                ("importe", json!(self.importe)),
                ("fecha", json!(texto_fecha(self.fecha))),
                ("pedido_id", json!(self.pedido_id)),
                ("grupo_id", json!(self.grupo_id)),
                ("nota", json!(self.nota)),
                ("creado_en", json!(ahora_ms())),
            ],
        }
    }
}

pub(crate) fn anulacion(clase: ClaseMovimiento, movimiento_id: &str) -> Cambio {
    Cambio {
        tabla: "anulacion",
        id: identificadores::anulacion(movimiento_id),
        campos: vec![
            ("tabla", json!(clase.tabla())),
            ("movimiento_id", json!(movimiento_id)),
            ("creado_en", json!(ahora_ms())),
        ],
    }
}

/// La clave de un formulario ya se usó, aunque después se haya deshecho.
pub(crate) fn ya_anotado(conn: &Connection, clave: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT 1 FROM mov_stock WHERE id = ?1 UNION ALL SELECT 1 FROM mov_dinero WHERE id = ?1",
        )?
        .exists([clave])?)
}

/// Dos columnas `sum(x / 1000000)` y `sum(x % 1000000)` juntas. `sum(x)` fallaría con lo
/// que no cabe en 64 bits; así se satura.
pub(crate) fn suma(f: &Row, columna: usize) -> rusqlite::Result<i64> {
    let alto: Option<i64> = f.get(columna)?;
    let bajo: Option<i64> = f.get(columna + 1)?;
    Ok(saturar(
        i128::from(alto.unwrap_or(0)) * 1_000_000 + i128::from(bajo.unwrap_or(0)),
    ))
}

pub(crate) fn existencia(conn: &Connection, articulo: &str) -> Result<i64> {
    Ok(conn
        .prepare_cached(
            "SELECT sum(cantidad / 1000000), sum(cantidad % 1000000)
             FROM stock_vigente WHERE articulo_id = ?1",
        )?
        .query_row([articulo], |f| suma(f, 0))?)
}

/// Entradas y existencia de un artículo, tal como están antes de la acción que se anota.
pub(crate) fn stock_de(conn: &Connection, articulo: &str) -> Result<StockArticulo> {
    let mut consulta = conn.prepare_cached(
        "SELECT id, fecha, cantidad, costo FROM stock_vigente
         WHERE articulo_id = ?1 AND tipo IN ('inicial', 'compra', 'produccion') AND cantidad > 0",
    )?;
    let entradas = consulta
        .query_map([articulo], |f| {
            Ok(Entrada {
                id: f.get(0)?,
                fecha: leer_dia(&f.get::<_, String>(1)?),
                cantidad: f.get(2)?,
                costo: f.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(StockArticulo {
        entradas,
        existencia: existencia(conn, articulo)?,
    })
}

/// El costo de la cantidad que reemplaza a la de `original`: con la existencia que habría
/// sin él, porque el reemplazo ocupa su lugar.
pub(crate) fn costo_en_su_lugar(
    conn: &Connection,
    original: &MovimientoStock,
    cantidad: i64,
) -> Result<i64> {
    let stock = stock_de(conn, &original.articulo_id)?;
    Ok(costo_actual(
        &stock.entradas,
        stock.existencia.saturating_sub(original.cantidad),
        cantidad.saturating_abs(),
    ))
}

/// Lo que cuesta hoy esa cantidad, sin importar su signo.
pub(crate) fn costo(conn: &Connection, articulo: &str, cantidad: i64) -> Result<i64> {
    let stock = stock_de(conn, articulo)?;
    Ok(costo_actual(
        &stock.entradas,
        stock.existencia,
        cantidad.saturating_abs(),
    ))
}
