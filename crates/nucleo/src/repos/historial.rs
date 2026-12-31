//! Todo lo anotado, por acción, y cómo deshacerlo o corregirlo sin borrar nada.

use std::collections::{BTreeSet, HashMap};

use chrono::NaiveDate;
use rusqlite::{Connection, params};
use serde_json::json;

use super::movimientos::{
    self, ClaseMovimiento, MovimientoDinero, MovimientoStock, NuevoDinero, NuevoStock, TipoDinero,
    TipoStock, anulacion, costo_en_su_lugar,
};
use super::pedidos::costo_de_recuperar;
use super::{exigir, leer_dia, no_negativo, positivo};
use crate::error::{Error, Result};
use crate::operaciones::Cambio;
use crate::operaciones::identificadores;
use crate::taller::{self, Taller};

/// Lo que se anotó junto y se deshace junto.
#[derive(Debug, Clone, PartialEq)]
pub struct Suceso {
    pub grupo_id: String,
    pub fecha: NaiveDate,
    pub creado_en: i64,
    pub stock: Vec<MovimientoStock>,
    pub dinero: Vec<MovimientoDinero>,
}

fn en_conflicto(conn: &Connection, clase: ClaseMovimiento, id: &str) -> Result<bool> {
    let conflictos = taller::conflictos(conn)?;
    Ok(conflictos
        .iter()
        .any(|c| c.tabla == clase.tabla() && c.id == id))
}

/// El pedido vuelve a empezar su consumo con otro identificador.
fn subir_ciclos(conn: &Connection, pedidos: BTreeSet<&str>) -> Result<Vec<Cambio>> {
    let mut cambios = Vec::new();
    let mut consulta =
        conn.prepare("SELECT ciclo FROM pedido WHERE id = ?1 AND creado_en IS NOT NULL")?;
    for pedido in pedidos {
        for ciclo in consulta.query_map([pedido], |f| f.get::<_, i64>(0))? {
            cambios.push(Cambio {
                tabla: "pedido",
                id: pedido.into(),
                campos: vec![("ciclo", json!(ciclo?.saturating_add(1)))],
            });
        }
    }
    Ok(cambios)
}

/// El vigente con ese `id`. `None` si ya estaba anulado, que no es un error.
fn vigente<T>(
    conn: &Connection,
    clase: ClaseMovimiento,
    id: &str,
    mut lista: Vec<T>,
) -> Result<Option<T>> {
    let movimiento = lista.pop();
    let sql = format!("SELECT 1 FROM {} WHERE id = ?1", clase.tabla());
    if movimiento.is_none() && !conn.prepare_cached(&sql)?.exists([id])? {
        return Err(Error::NoExiste("movimiento"));
    }
    Ok(movimiento)
}

fn reemplazo_stock(m: &MovimientoStock, cantidad: i64, costo: i64) -> NuevoStock {
    NuevoStock {
        id: identificadores::reemplazo(&m.id),
        articulo_id: m.articulo_id.clone(),
        tipo: m.tipo,
        cantidad,
        costo,
        fecha: m.fecha,
        pedido_id: m.pedido_id.clone(),
        pedido_item_id: m.pedido_item_id.clone(),
        grupo_id: m.grupo_id.clone(),
        nota: m.nota.clone(),
    }
}

/// Anula el movimiento de dinero y, si queda algo, anota el reemplazo.
fn reemplazar_dinero(m: &MovimientoDinero, importe: i64) -> Vec<Cambio> {
    let mut cambios = vec![anulacion(ClaseMovimiento::Dinero, &m.id)];
    if importe > 0 {
        let nuevo = NuevoDinero {
            id: identificadores::reemplazo(&m.id),
            tipo: m.tipo,
            importe,
            fecha: m.fecha,
            pedido_id: m.pedido_id.clone(),
            grupo_id: m.grupo_id.clone(),
            nota: m.nota.clone(),
        };
        cambios.push(nuevo.cambio());
    }
    cambios
}

impl Taller {
    pub(crate) fn todo_el_dinero(&self) -> Result<Vec<MovimientoDinero>> {
        movimientos::dinero(&self.conn, "1", [])
    }

    pub(crate) fn todo_el_stock(&self) -> Result<Vec<MovimientoStock>> {
        movimientos::stock(&self.conn, "1", [])
    }

    /// El vigente con ese `id`; `None` si no existe o está anulado.
    pub fn movimiento_stock(&self, id: &str) -> Result<Option<MovimientoStock>> {
        Ok(movimientos::stock(&self.conn, "m.id = ?1", [id])?.pop())
    }

    /// El vigente con ese `id`; `None` si no existe o está anulado.
    pub fn movimiento_dinero(&self, id: &str) -> Result<Option<MovimientoDinero>> {
        Ok(movimientos::dinero(&self.conn, "m.id = ?1", [id])?.pop())
    }

    /// Las acciones vigentes, de la más reciente a la más antigua. Para la página
    /// siguiente, `saltar` las que ya se mostraron.
    pub fn historial(&self, limite: usize, saltar: usize) -> Result<Vec<Suceso>> {
        let entero = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
        let grupos: Vec<(String, String, i64)> = self
            .conn
            .prepare_cached(
                "SELECT grupo_id, max(fecha) AS dia, max(creado_en) AS hora FROM (
                     SELECT grupo_id, fecha, creado_en FROM stock_vigente
                     UNION ALL SELECT grupo_id, fecha, creado_en FROM dinero_vigente)
                 GROUP BY grupo_id ORDER BY dia DESC, hora DESC, grupo_id DESC
                 LIMIT ?1 OFFSET ?2",
            )?
            .query_map(params![entero(limite), entero(saltar)], |f| {
                Ok((f.get(0)?, f.get(1)?, f.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let ids = serde_json::to_string(&grupos.iter().map(|g| &g.0).collect::<Vec<_>>())?;
        let de_esos = "m.grupo_id IN (SELECT value FROM json_each(?1))";
        let mut stock: HashMap<String, Vec<MovimientoStock>> = HashMap::new();
        for m in movimientos::stock(&self.conn, de_esos, [&ids])? {
            stock.entry(m.grupo_id.clone()).or_default().push(m);
        }
        let mut dinero: HashMap<String, Vec<MovimientoDinero>> = HashMap::new();
        for m in movimientos::dinero(&self.conn, de_esos, [&ids])? {
            dinero.entry(m.grupo_id.clone()).or_default().push(m);
        }
        Ok(grupos
            .into_iter()
            .map(|(grupo_id, fecha, creado_en)| Suceso {
                stock: stock.remove(&grupo_id).unwrap_or_default(),
                dinero: dinero.remove(&grupo_id).unwrap_or_default(),
                fecha: leer_dia(&fecha),
                creado_en,
                grupo_id,
            })
            .collect())
    }

    /// Anula todo lo del grupo. Si ya estaba anulado no hace nada.
    pub fn deshacer(&mut self, grupo_id: &str) -> Result<()> {
        if grupo_id.is_empty() {
            return Ok(());
        }
        self.registrar_con(|tx| {
            let stock = movimientos::stock(tx, "m.grupo_id = ?1", [grupo_id])?;
            let dinero = movimientos::dinero(tx, "m.grupo_id = ?1", [grupo_id])?;
            let mut cambios: Vec<Cambio> = stock
                .iter()
                .map(|m| anulacion(ClaseMovimiento::Stock, &m.id))
                .chain(
                    dinero
                        .iter()
                        .map(|m| anulacion(ClaseMovimiento::Dinero, &m.id)),
                )
                .collect();
            let con_consumo = stock
                .iter()
                .filter(|m| m.tipo == TipoStock::Consumo)
                .filter_map(|m| m.pedido_id.as_deref())
                .collect();
            cambios.extend(subir_ciclos(tx, con_consumo)?);
            Ok((cambios, ()))
        })
    }

    /// Anula un movimiento de dinero y lo anota con otro importe. En una compra, el costo
    /// del material la sigue.
    pub fn corregir_importe(&mut self, mov_id: &str, importe: i64) -> Result<()> {
        positivo(importe, "importe")?;
        self.registrar_con(|tx| {
            let lista = movimientos::dinero(tx, "m.id = ?1", [mov_id])?;
            let Some(m) = vigente(tx, ClaseMovimiento::Dinero, mov_id, lista)? else {
                return Ok((Vec::new(), ()));
            };
            // Confirmar la cifra que quedó resuelve un conflicto.
            if m.importe == importe && !en_conflicto(tx, ClaseMovimiento::Dinero, &m.id)? {
                return Ok((Vec::new(), ()));
            }
            let mut cambios = reemplazar_dinero(&m, importe);
            if m.tipo == TipoDinero::Compra {
                for s in movimientos::stock(tx, "m.grupo_id = ?1", [&m.grupo_id])? {
                    if s.tipo == TipoStock::Compra {
                        cambios.push(anulacion(ClaseMovimiento::Stock, &s.id));
                        cambios.push(reemplazo_stock(&s, s.cantidad, importe).cambio());
                    }
                }
            }
            Ok((cambios, ()))
        })
    }

    /// Anula un movimiento de stock y lo anota con otra cantidad, sin signo (conserva el
    /// del original). `costo` solo cuenta en compras y cargas iniciales; en los demás se
    /// calcula. Los de una producción no se corrigen.
    pub fn corregir_cantidad(
        &mut self,
        mov_id: &str,
        cantidad: i64,
        costo_nuevo: i64,
    ) -> Result<()> {
        positivo(cantidad, "cantidad")?;
        no_negativo(costo_nuevo, "costo")?;
        self.registrar_con(|tx| {
            let lista = movimientos::stock(tx, "m.id = ?1", [mov_id])?;
            let Some(m) = vigente(tx, ClaseMovimiento::Stock, mov_id, lista)? else {
                return Ok((Vec::new(), ()));
            };
            exigir(m.tipo != TipoStock::Produccion, "producción")?;
            let con_signo = cantidad * m.cantidad.signum();
            let anotado = matches!(m.tipo, TipoStock::Inicial | TipoStock::Compra);
            let igual = con_signo == m.cantidad && (!anotado || costo_nuevo == m.costo);
            if igual && !en_conflicto(tx, ClaseMovimiento::Stock, &m.id)? {
                return Ok((Vec::new(), ()));
            }
            let nuevo_costo = match (&m.pedido_id, m.tipo) {
                _ if anotado => costo_nuevo,
                // La misma cifra conserva su costo.
                _ if con_signo == m.cantidad => m.costo,
                (Some(pedido), TipoStock::Recuperado) => {
                    costo_de_recuperar(tx, pedido, &m.articulo_id, cantidad, Some(&m))?
                }
                _ => costo_en_su_lugar(tx, &m, cantidad)?,
            };
            let mut cambios = vec![
                anulacion(ClaseMovimiento::Stock, &m.id),
                reemplazo_stock(&m, con_signo, nuevo_costo).cambio(),
            ];
            if m.tipo == TipoStock::Compra {
                let dinero = movimientos::dinero(tx, "m.grupo_id = ?1", [&m.grupo_id])?;
                match dinero.iter().find(|d| d.tipo == TipoDinero::Compra) {
                    Some(d) if d.importe != costo_nuevo => {
                        cambios.extend(reemplazar_dinero(d, costo_nuevo));
                    }
                    None if costo_nuevo > 0 => {
                        let pago = NuevoDinero {
                            id: identificadores::acompanante(&identificadores::reemplazo(&m.id), 1),
                            tipo: TipoDinero::Compra,
                            importe: costo_nuevo,
                            fecha: m.fecha,
                            pedido_id: None,
                            grupo_id: m.grupo_id.clone(),
                            nota: m.nota.clone(),
                        };
                        cambios.push(pago.cambio());
                    }
                    _ => {}
                }
            }
            if m.tipo == TipoStock::Consumo {
                let pedido = m.pedido_id.as_deref().into_iter().collect();
                cambios.extend(subir_ciclos(tx, pedido)?);
            }
            Ok((cambios, ()))
        })
    }
}
