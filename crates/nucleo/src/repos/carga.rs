//! Lee varios pedidos de una vez (cinco consultas, sin importar cuántos sean) y aplica
//! sobre ellos las reglas de un pedido.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;
use rusqlite::{Connection, Params};

use super::leer_dia;
use super::movimientos::{self, MovimientoDinero, MovimientoStock, TipoDinero, TipoStock};
use crate::calculo::{
    ConsumoRevisar, Estado, ItemRevisar, LineaPrecio, Marcas, MaterialRevisar, MotivoRevisar,
    marcas, motivos_revisar, precio_total,
};
use crate::error::Result;

pub(crate) struct ItemFila {
    pub id: String,
    pub descripcion: String,
    pub modelo_id: Option<String>,
    pub prenda_id: Option<String>,
    pub cantidad: i64,
    pub precio_unitario: i64,
    pub minutos: i64,
    pub quitado: bool,
}

pub(crate) struct MaterialFila {
    pub id: String,
    pub item_id: String,
    pub articulo_id: String,
    pub cantidad: i64,
    pub aporta_clienta: bool,
    pub quitado: bool,
}

pub(crate) struct PedidoCargado {
    pub id: String,
    pub clienta_id: String,
    pub clienta: String,
    pub estado: Estado,
    pub anticipo: i64,
    pub entrega: Option<NaiveDate>,
    pub fecha_cierre: Option<NaiveDate>,
    pub notas: String,
    pub ciclo: i64,
    pub conserva_consumo: bool,
    pub creado_en: i64,
    /// En orden, también los quitados.
    pub items: Vec<ItemFila>,
    pub materiales: Vec<MaterialFila>,
    /// Vigentes.
    pub stock: Vec<MovimientoStock>,
    pub dinero: Vec<MovimientoDinero>,
}

impl PedidoCargado {
    pub(crate) fn items_vigentes(&self) -> impl Iterator<Item = &ItemFila> {
        self.items.iter().filter(|i| !i.quitado)
    }

    pub(crate) fn total(&self) -> i64 {
        let lineas: Vec<LineaPrecio> = self
            .items_vigentes()
            .map(|i| LineaPrecio {
                cantidad: i.cantidad,
                precio_unitario: i.precio_unitario,
                es_prenda_hecha: i.prenda_id.is_some(),
            })
            .collect();
        precio_total(&lineas)
    }

    pub(crate) fn pagado(&self) -> i64 {
        self.dinero.iter().fold(0, |suma, m| match m.tipo {
            TipoDinero::PagoPedido | TipoDinero::PagoPrevio => suma.saturating_add(m.importe),
            TipoDinero::Devolucion => suma.saturating_sub(m.importe),
            _ => suma,
        })
    }

    pub(crate) fn marcas(&self) -> Marcas {
        marcas(self.estado, self.total(), self.anticipo, self.pagado())
    }

    pub(crate) fn minutos(&self) -> i64 {
        self.items_vigentes().fold(0, |suma, i| {
            suma.saturating_add(i.minutos.saturating_mul(i.cantidad))
        })
    }

    /// Consumos menos lo recuperado.
    pub(crate) fn costo(&self) -> i64 {
        self.stock.iter().fold(0, |suma, m| match m.tipo {
            TipoStock::Consumo => suma.saturating_add(m.costo),
            TipoStock::Recuperado => suma.saturating_sub(m.costo),
            _ => suma,
        })
    }

    pub(crate) fn solo_prendas_hechas(&self) -> bool {
        self.items_vigentes().next().is_some()
            && self.items_vigentes().all(|i| i.prenda_id.is_some())
    }

    pub(crate) fn consumos(&self) -> impl Iterator<Item = &MovimientoStock> {
        self.stock.iter().filter(|m| m.tipo == TipoStock::Consumo)
    }

    /// El consumo de una prenda ya hecha descuenta el artículo de su propio ítem.
    pub(crate) fn es_de_prenda(&self, consumo: &MovimientoStock) -> bool {
        self.items.iter().any(|i| {
            Some(&i.id) == consumo.pedido_item_id.as_ref()
                && i.prenda_id.as_ref() == Some(&consumo.articulo_id)
        })
    }

    /// Tiene algún consumo vigente de material.
    pub(crate) fn tiene_consumo(&self) -> bool {
        self.consumos().any(|c| !self.es_de_prenda(c))
    }

    pub(crate) fn consumido(&self, item_id: &str, articulo_id: &str) -> i64 {
        self.consumos()
            .filter(|c| c.pedido_item_id.as_deref() == Some(item_id))
            .filter(|c| c.articulo_id == articulo_id)
            .fold(0, |suma, c| suma.saturating_sub(c.cantidad))
    }

    /// Lo que este pedido tiene apartado de cada artículo.
    pub(crate) fn reserva(&self) -> BTreeMap<String, i64> {
        use Estado::*;
        let mut reserva: BTreeMap<String, i64> = BTreeMap::new();
        if self.estado == Confirmado {
            for m in &self.materiales {
                if !m.quitado && !m.aporta_clienta {
                    let previsto = reserva.entry(m.articulo_id.clone()).or_default();
                    *previsto = previsto.saturating_add(m.cantidad);
                }
            }
            for c in self.consumos() {
                if let Some(previsto) = reserva.get_mut(&c.articulo_id) {
                    *previsto = previsto.saturating_add(c.cantidad);
                }
            }
            for previsto in reserva.values_mut() {
                *previsto = (*previsto).max(0);
            }
        }
        if matches!(self.estado, Confirmado | EnConfeccion | Listo) {
            for item in self.items_vigentes() {
                if let Some(prenda) = &item.prenda_id {
                    let total = reserva.entry(prenda.clone()).or_default();
                    *total = total.saturating_add(item.cantidad.saturating_mul(1000));
                }
            }
        }
        reserva
    }

    /// `conflictos` son los pares (tabla, id) con versiones que se contradicen.
    pub(crate) fn motivos(&self, conflictos: &HashSet<(String, String)>) -> Vec<MotivoRevisar> {
        let items: Vec<ItemRevisar> = self
            .items
            .iter()
            .map(|i| ItemRevisar {
                id: i.id.clone(),
                prenda_id: i.prenda_id.clone(),
                quitado: i.quitado,
            })
            .collect();
        let materiales: Vec<MaterialRevisar> = self
            .materiales
            .iter()
            .map(|m| MaterialRevisar {
                item_id: m.item_id.clone(),
                articulo_id: m.articulo_id.clone(),
                aporta_clienta: m.aporta_clienta,
                quitado: m.quitado,
            })
            .collect();
        let consumos: Vec<ConsumoRevisar> = self
            .consumos()
            .map(|c| ConsumoRevisar {
                item_id: c.pedido_item_id.clone().unwrap_or_default(),
                articulo_id: c.articulo_id.clone(),
            })
            .collect();
        let conflicto = !conflictos.is_empty()
            && (self
                .stock
                .iter()
                .any(|m| conflictos.contains(&("mov_stock".into(), m.id.clone())))
                || self
                    .dinero
                    .iter()
                    .any(|m| conflictos.contains(&("mov_dinero".into(), m.id.clone()))));
        motivos_revisar(
            self.estado,
            self.conserva_consumo,
            &items,
            &materiales,
            &consumos,
            conflicto,
        )
    }
}

/// Los pedidos que pueden tener algo apartado.
pub(crate) fn con_reservas(conn: &Connection) -> Result<Vec<PedidoCargado>> {
    cargar(
        conn,
        "p.estado IN ('confirmado', 'en_confeccion', 'listo')",
        [],
    )
}

pub(crate) fn reservas(pedidos: &[PedidoCargado]) -> HashMap<String, i64> {
    let mut total: HashMap<String, i64> = HashMap::new();
    for pedido in pedidos {
        for (articulo, cantidad) in pedido.reserva() {
            let suma = total.entry(articulo).or_default();
            *suma = suma.saturating_add(cantidad);
        }
    }
    total
}

/// Los pedidos completos que cumplen `donde` (alias `p`). Uno en un estado desconocido
/// se omite.
pub(crate) fn cargar(
    conn: &Connection,
    donde: &str,
    params: impl Params + Clone,
) -> Result<Vec<PedidoCargado>> {
    let mut pedidos = Vec::new();
    let mut indice: HashMap<String, usize> = HashMap::new();
    let mut consulta = conn.prepare_cached(&format!(
        "SELECT p.id, p.clienta_id, coalesce(c.nombre, ''), p.estado, p.anticipo,
                p.entrega_prometida, p.fecha_cierre, p.notas, p.ciclo, p.conserva_consumo,
                p.creado_en
         FROM pedido p LEFT JOIN clienta c ON c.id = p.clienta_id AND c.creado_en IS NOT NULL
         WHERE p.creado_en IS NOT NULL AND ({donde})"
    ))?;
    let mut filas = consulta.query(params.clone())?;
    while let Some(f) = filas.next()? {
        let Some(estado) = Estado::desde_clave(&f.get::<_, String>(3)?) else {
            continue;
        };
        let id: String = f.get(0)?;
        indice.insert(id.clone(), pedidos.len());
        let dia = |texto: Option<String>| texto.map(|t| leer_dia(&t));
        pedidos.push(PedidoCargado {
            id,
            clienta_id: f.get(1)?,
            clienta: f.get(2)?,
            estado,
            anticipo: f.get(4)?,
            entrega: dia(f.get(5)?),
            fecha_cierre: dia(f.get(6)?),
            notas: f.get(7)?,
            ciclo: f.get(8)?,
            conserva_consumo: f.get(9)?,
            creado_en: f.get(10)?,
            items: Vec::new(),
            materiales: Vec::new(),
            stock: Vec::new(),
            dinero: Vec::new(),
        });
    }

    let mut consulta = conn.prepare_cached(&format!(
        "SELECT i.pedido_id, i.id, i.descripcion, i.modelo_id, i.prenda_id, i.cantidad,
                i.precio_unitario, i.minutos, i.quitado
         FROM pedido p CROSS JOIN pedido_item i ON i.pedido_id = p.id
         WHERE p.creado_en IS NOT NULL AND i.creado_en IS NOT NULL AND ({donde})
         ORDER BY i.orden, i.id"
    ))?;
    let mut filas = consulta.query(params.clone())?;
    while let Some(f) = filas.next()? {
        if let Some(&n) = indice.get(&f.get::<_, String>(0)?) {
            let item = ItemFila {
                id: f.get(1)?,
                descripcion: f.get(2)?,
                modelo_id: f.get(3)?,
                prenda_id: f.get(4)?,
                cantidad: f.get(5)?,
                precio_unitario: f.get(6)?,
                minutos: f.get(7)?,
                quitado: f.get(8)?,
            };
            pedidos[n].items.push(item);
        }
    }

    let mut consulta = conn.prepare_cached(&format!(
        "SELECT m.pedido_id, m.id, m.pedido_item_id, m.articulo_id, m.cantidad,
                m.aporta_clienta, m.quitado
         FROM pedido p CROSS JOIN pedido_material m ON m.pedido_id = p.id
         WHERE p.creado_en IS NOT NULL AND m.creado_en IS NOT NULL AND ({donde})
         ORDER BY m.creado_en, m.id"
    ))?;
    let mut filas = consulta.query(params.clone())?;
    while let Some(f) = filas.next()? {
        if let Some(&n) = indice.get(&f.get::<_, String>(0)?) {
            pedidos[n].materiales.push(MaterialFila {
                id: f.get(1)?,
                item_id: f.get(2)?,
                articulo_id: f.get(3)?,
                cantidad: f.get(4)?,
                aporta_clienta: f.get(5)?,
                quitado: f.get(6)?,
            });
        }
    }

    let de_esos = format!(
        "m.pedido_id IN (SELECT p.id FROM pedido p WHERE p.creado_en IS NOT NULL AND ({donde}))"
    );
    for m in movimientos::stock(conn, &de_esos, params.clone())? {
        if let Some(&n) = m.pedido_id.as_ref().and_then(|p| indice.get(p)) {
            pedidos[n].stock.push(m);
        }
    }
    for m in movimientos::dinero(conn, &de_esos, params)? {
        if let Some(&n) = m.pedido_id.as_ref().and_then(|p| indice.get(p)) {
            pedidos[n].dinero.push(m);
        }
    }
    Ok(pedidos)
}

/// Como `cargar`, para un solo pedido.
pub(crate) fn uno(conn: &Connection, id: &str) -> Result<Option<PedidoCargado>> {
    Ok(cargar(conn, "p.id = ?1", [id])?.pop())
}
