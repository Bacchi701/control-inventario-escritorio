//! Pedidos: listas, detalle, edición, pagos, estados y consumo.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use super::carga::{self, PedidoCargado, cargar, con_reservas, reservas};
use super::movimientos::{
    self, ClaseMovimiento, MovimientoDinero, MovimientoStock, NuevoDinero, NuevoStock, TipoDinero,
    TipoStock, anulacion, costo, costo_en_su_lugar, existencia, ya_anotado,
};
use super::{
    CantidadArticulo, exigir, exigir_ficha, ficha, minutos_validos, no_negativo, para_buscar,
    positivo, texto_fecha,
};
use crate::calculo::{
    Confirmacion, Estado, Marcas, MotivoRevisar, confirmaciones, costo_recuperado,
    destinos_posibles, hay_conflicto,
};
use crate::error::{Error, Result};
use crate::formato::TOPE_UNIDADES;
use crate::operaciones::{Cambio, Operacion, identificadores};
use crate::taller::{self, Taller};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FiltroPedidos {
    /// Presupuesto, confirmado, en confección y listo.
    Abiertos,
    /// Entregado y cancelado.
    Cerrados,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PedidoResumen {
    pub id: String,
    pub clienta_id: String,
    pub clienta: String,
    /// La del primer ítem, y cuántos más hay.
    pub descripcion: String,
    pub estado: Estado,
    pub total: i64,
    pub anticipo: i64,
    pub pagado: i64,
    pub marcas: Marcas,
    pub entrega: Option<NaiveDate>,
    pub fecha_cierre: Option<NaiveDate>,
    pub revisar: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PedidoEditable {
    pub id: String,
    pub clienta_id: String,
    pub anticipo: i64,
    pub entrega: Option<NaiveDate>,
    pub notas: String,
    /// En el orden en que se muestran.
    pub items: Vec<ItemEditable>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ItemEditable {
    pub id: String,
    pub descripcion: String,
    pub modelo_id: Option<String>,
    /// Si es una prenda ya hecha.
    pub prenda_id: Option<String>,
    /// En unidades enteras.
    pub cantidad: i64,
    pub precio_unitario: i64,
    /// Por unidad.
    pub minutos: i64,
    pub materiales: Vec<MaterialEditable>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MaterialEditable {
    pub id: String,
    pub articulo_id: String,
    /// Total para el ítem, en milésimas.
    pub cantidad: i64,
    pub aporta_clienta: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DetalleItem {
    pub id: String,
    pub descripcion: String,
    pub modelo_id: Option<String>,
    pub prenda_id: Option<String>,
    /// Para este pedido, en milésimas; solo en prendas ya hechas.
    pub prenda_disponible: Option<i64>,
    pub cantidad: i64,
    pub precio_unitario: i64,
    pub minutos: i64,
    pub materiales: Vec<MaterialEditable>,
}

/// Lo previsto y lo usado de un artículo en un ítem.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialPedido {
    pub item_id: String,
    pub articulo_id: String,
    pub nombre: String,
    pub unidad: String,
    pub previsto: i64,
    pub consumido: i64,
    /// Existencia menos lo que apartan los otros pedidos.
    pub disponible: i64,
    /// Lo que no alcanza; solo en presupuesto y confirmado.
    pub faltante: i64,
    pub aporta_clienta: bool,
}

/// Una versión de un movimiento: la cantidad (stock) o el importe (dinero).
#[derive(Debug, Clone, PartialEq)]
pub struct VersionMovimiento {
    pub cifra: i64,
    pub costo: Option<i64>,
    pub articulo_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MovimientoEnConflicto {
    pub clase: ClaseMovimiento,
    pub id: String,
    /// La primera es la que quedó.
    pub versiones: Vec<VersionMovimiento>,
}

/// Por qué el pedido está en "Revisar".
#[derive(Debug, Clone, PartialEq)]
pub enum Motivo {
    /// Hay algo descontado y el estado dice que no debería.
    ConsumoSobra { consumos: Vec<CantidadArticulo> },
    /// Ya se trabajó y falta anotar el material usado.
    FaltaConsumo { previstos: Vec<CantidadArticulo> },
    Conflicto {
        movimientos: Vec<MovimientoEnConflicto>,
    },
    /// Se quitó un ítem o un material que ya estaba cortado.
    ConsumoDeQuitado { consumos: Vec<CantidadArticulo> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Destino {
    pub estado: Estado,
    /// Lo que hay que preguntarle antes; nunca impide el cambio.
    pub confirmaciones: Vec<Confirmacion>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PedidoDetalle {
    pub resumen: PedidoResumen,
    pub notas: String,
    pub ciclo: i64,
    pub conserva_consumo: bool,
    pub items: Vec<DetalleItem>,
    pub materiales: Vec<MaterialPedido>,
    pub pagos: Vec<MovimientoDinero>,
    pub movimientos_stock: Vec<MovimientoStock>,
    /// Consumos menos lo recuperado.
    pub costo_materiales: i64,
    pub tiene_consumo: bool,
    pub motivos: Vec<Motivo>,
    pub destinos: Vec<Destino>,
}

impl PedidoDetalle {
    /// Lo que se puede editar, para llenar el formulario.
    pub fn editable(&self) -> PedidoEditable {
        PedidoEditable {
            id: self.resumen.id.clone(),
            clienta_id: self.resumen.clienta_id.clone(),
            anticipo: self.resumen.anticipo,
            entrega: self.resumen.entrega,
            notas: self.notas.clone(),
            items: self
                .items
                .iter()
                .map(|i| ItemEditable {
                    id: i.id.clone(),
                    descripcion: i.descripcion.clone(),
                    modelo_id: i.modelo_id.clone(),
                    prenda_id: i.prenda_id.clone(),
                    cantidad: i.cantidad,
                    precio_unitario: i.precio_unitario,
                    minutos: i.minutos,
                    materiales: i.materiales.clone(),
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConsumoPrevisto {
    pub item_id: String,
    pub articulo_id: String,
    pub nombre: String,
    pub unidad: String,
    pub cantidad: i64,
}

/// Lo que ella dice haber usado, en milésimas.
#[derive(Debug, Clone, PartialEq)]
pub struct ConsumoReal {
    pub item_id: String,
    pub articulo_id: String,
    pub cantidad: i64,
}

fn conflictivos(conn: &Connection) -> Result<HashSet<(String, String)>> {
    Ok(taller::conflictos(conn)?
        .into_iter()
        .map(|c| (c.tabla, c.id))
        .collect())
}

fn resumen(p: &PedidoCargado, conflictos: &HashSet<(String, String)>) -> PedidoResumen {
    let mas = p.items_vigentes().count().saturating_sub(1);
    let mut descripcion = p
        .items_vigentes()
        .next()
        .map(|i| i.descripcion.clone())
        .unwrap_or_default();
    if mas > 0 {
        descripcion = format!("{descripcion} y {mas} más");
    }
    PedidoResumen {
        id: p.id.clone(),
        clienta_id: p.clienta_id.clone(),
        clienta: p.clienta.clone(),
        descripcion,
        estado: p.estado,
        total: p.total(),
        anticipo: p.anticipo,
        pagado: p.pagado(),
        marcas: p.marcas(),
        entrega: p.entrega,
        fecha_cierre: p.fecha_cierre,
        revisar: !p.motivos(conflictos).is_empty(),
    }
}

fn abierto(estado: Estado) -> bool {
    !matches!(estado, Estado::Entregado | Estado::Cancelado)
}

/// Primero los abiertos, por entrega y sin fecha al final; después los cerrados, del más
/// reciente al más antiguo.
fn ordenar(pedidos: &mut [PedidoCargado]) {
    pedidos.sort_by_cached_key(|p| {
        let orden = if abierto(p.estado) {
            (false, p.entrega.is_none(), p.entrega, p.creado_en, None)
        } else {
            let cierre = Some(Reverse((p.fecha_cierre, p.creado_en)));
            (true, false, None, 0, cierre)
        };
        (orden, p.id.clone())
    });
}

fn exigir_pedido(conn: &Connection, id: &str) -> Result<PedidoCargado> {
    carga::uno(conn, id)?.ok_or(Error::NoExiste("pedido"))
}

/// Las cantidades de los consumos vigentes, sumadas por artículo.
fn sumar<'a>(lineas: impl Iterator<Item = (&'a String, i64)>) -> Vec<CantidadArticulo> {
    let mut sumas: BTreeMap<&String, i64> = BTreeMap::new();
    for (articulo, cantidad) in lineas {
        let suma = sumas.entry(articulo).or_default();
        *suma = suma.saturating_add(cantidad);
    }
    sumas
        .into_iter()
        .map(|(articulo, cantidad)| CantidadArticulo {
            articulo_id: articulo.clone(),
            cantidad,
        })
        .collect()
}

fn en_conflicto(
    conn: &Connection,
    p: &PedidoCargado,
    conflictos: &HashSet<(String, String)>,
) -> Result<Vec<MovimientoEnConflicto>> {
    let movimientos = p
        .stock
        .iter()
        .map(|m| (ClaseMovimiento::Stock, &m.id))
        .chain(p.dinero.iter().map(|m| (ClaseMovimiento::Dinero, &m.id)));
    let mut lista = Vec::new();
    for (clase, id) in movimientos {
        if !conflictos.contains(&(clase.tabla().to_owned(), id.clone())) {
            continue;
        }
        let ops = conn
            .prepare_cached(
                "SELECT contenido FROM operacion
                 WHERE tabla = ?1 AND id_fila = ?2 AND aplicada = 1 ORDER BY reloj, op_id",
            )?
            .query_map([clase.tabla(), id], |f| f.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let ops: Vec<Operacion> = ops.iter().filter_map(|o| taller::operacion_de(o)).collect();
        let Some(quedo) = ops.first() else {
            continue;
        };
        let version = |op: &Operacion| {
            let entero = |campo: &str| op.campos.get(campo).and_then(serde_json::Value::as_i64);
            VersionMovimiento {
                cifra: entero(match clase {
                    ClaseMovimiento::Stock => "cantidad",
                    ClaseMovimiento::Dinero => "importe",
                })
                .unwrap_or(0),
                costo: entero("costo"),
                articulo_id: op
                    .campos
                    .get("articulo_id")
                    .and_then(|a| a.as_str())
                    .map(String::from),
            }
        };
        let mut versiones = vec![version(quedo)];
        for op in &ops[1..] {
            let otra = version(op);
            if hay_conflicto(clase.tabla(), &quedo.campos, &op.campos) && !versiones.contains(&otra)
            {
                versiones.push(otra);
            }
        }
        lista.push(MovimientoEnConflicto {
            clase,
            id: id.clone(),
            versiones,
        });
    }
    Ok(lista)
}

fn motivos(
    conn: &Connection,
    p: &PedidoCargado,
    conflictos: &HashSet<(String, String)>,
) -> Result<Vec<Motivo>> {
    let consumos = || sumar(p.consumos().map(|c| (&c.articulo_id, -c.cantidad)));
    let mut lista = Vec::new();
    for motivo in p.motivos(conflictos) {
        lista.push(match motivo {
            MotivoRevisar::ConsumoSobra => Motivo::ConsumoSobra {
                consumos: consumos(),
            },
            MotivoRevisar::FaltaConsumo => Motivo::FaltaConsumo {
                previstos: sumar(
                    p.materiales
                        .iter()
                        .filter(|m| !m.quitado && !m.aporta_clienta)
                        .map(|m| (&m.articulo_id, m.cantidad)),
                ),
            },
            MotivoRevisar::Conflicto => Motivo::Conflicto {
                movimientos: en_conflicto(conn, p, conflictos)?,
            },
            MotivoRevisar::ConsumoDeQuitado => {
                let quitado = |c: &&MovimientoStock| {
                    let item = c.pedido_item_id.as_deref().unwrap_or("");
                    let mut filas = p
                        .materiales
                        .iter()
                        .filter(|m| m.item_id == item && m.articulo_id == c.articulo_id)
                        .peekable();
                    p.items.iter().any(|i| i.id == item && i.quitado)
                        || (filas.peek().is_some() && filas.all(|m| m.quitado))
                };
                Motivo::ConsumoDeQuitado {
                    consumos: sumar(
                        p.consumos()
                            .filter(quitado)
                            .map(|c| (&c.articulo_id, -c.cantidad)),
                    ),
                }
            }
        });
    }
    Ok(lista)
}

fn nombre_y_unidad(conn: &Connection, articulo: &str) -> Result<(String, String)> {
    Ok(conn
        .prepare_cached("SELECT nombre, unidad FROM articulo WHERE id = ?1")?
        .query_row([articulo], |f| Ok((f.get(0)?, f.get(1)?)))
        .optional()?
        .unwrap_or_default())
}

/// Una fila por ítem, artículo y quién lo aporta: lo previsto y lo consumido.
fn materiales(p: &PedidoCargado) -> Vec<MaterialPedido> {
    let mut filas: Vec<MaterialPedido> = Vec::new();
    let mut donde: HashMap<(String, String, bool), usize> = HashMap::new();
    let mut fila = |filas: &mut Vec<MaterialPedido>, item: &str, articulo: &str, aporta: bool| {
        let clave = (item.to_owned(), articulo.to_owned(), aporta);
        *donde.entry(clave).or_insert_with(|| {
            filas.push(MaterialPedido {
                item_id: item.into(),
                articulo_id: articulo.into(),
                nombre: String::new(),
                unidad: String::new(),
                previsto: 0,
                consumido: 0,
                disponible: 0,
                faltante: 0,
                aporta_clienta: aporta,
            });
            filas.len() - 1
        })
    };
    let vigentes: HashSet<&str> = p.items_vigentes().map(|i| i.id.as_str()).collect();
    let previstos = p.materiales.iter().filter(|m| !m.quitado);
    for m in previstos.filter(|m| vigentes.contains(m.item_id.as_str())) {
        let n = fila(&mut filas, &m.item_id, &m.articulo_id, m.aporta_clienta);
        filas[n].previsto = filas[n].previsto.saturating_add(m.cantidad);
    }
    for c in p.consumos().filter(|c| !p.es_de_prenda(c)) {
        let item = c.pedido_item_id.as_deref().unwrap_or("");
        let n = fila(&mut filas, item, &c.articulo_id, false);
        filas[n].consumido = filas[n].consumido.saturating_sub(c.cantidad);
    }
    filas
}

fn armar_detalle(conn: &Connection, p: PedidoCargado) -> Result<PedidoDetalle> {
    let conflictos = conflictivos(conn)?;
    let apartado = reservas(&con_reservas(conn)?);
    let propio = p.reserva();
    let disponible_para = |articulo: &str| -> Result<i64> {
        let de_otros = apartado.get(articulo).copied().unwrap_or(0)
            - propio.get(articulo).copied().unwrap_or(0);
        Ok(existencia(conn, articulo)?.saturating_sub(de_otros))
    };

    let mut filas = materiales(&p);
    // Lo disponible se reparte entre las filas, así los faltantes suman lo que falta.
    let mut queda: HashMap<String, i64> = HashMap::new();
    let por_cortar = matches!(p.estado, Estado::Presupuesto | Estado::Confirmado);
    // Lo usado de más en un ítem cubre lo pendiente de otro, como en la reserva.
    let mut de_mas: HashMap<&str, i64> = HashMap::new();
    for fila in filas.iter().filter(|f| !f.aporta_clienta) {
        let exceso = fila.consumido.saturating_sub(fila.previsto).max(0);
        let suma = de_mas.entry(&fila.articulo_id).or_default();
        *suma = suma.saturating_add(exceso);
    }
    let de_mas: HashMap<String, i64> = de_mas
        .into_iter()
        .map(|(articulo, n)| (articulo.to_owned(), n))
        .collect();
    for fila in &mut filas {
        (fila.nombre, fila.unidad) = nombre_y_unidad(conn, &fila.articulo_id)?;
        fila.disponible = disponible_para(&fila.articulo_id)?;
        if por_cortar && !fila.aporta_clienta {
            let resto = queda.entry(fila.articulo_id.clone()).or_insert_with(|| {
                let exceso = de_mas.get(&fila.articulo_id).copied().unwrap_or(0);
                fila.disponible.max(0).saturating_add(exceso)
            });
            let pendiente = fila.previsto.saturating_sub(fila.consumido).max(0);
            fila.faltante = (pendiente - *resto).max(0);
            *resto = (*resto - pendiente).max(0);
        }
    }

    let mut items = Vec::new();
    for i in p.items_vigentes() {
        items.push(DetalleItem {
            id: i.id.clone(),
            descripcion: i.descripcion.clone(),
            modelo_id: i.modelo_id.clone(),
            prenda_id: i.prenda_id.clone(),
            prenda_disponible: i.prenda_id.as_deref().map(&disponible_para).transpose()?,
            cantidad: i.cantidad,
            precio_unitario: i.precio_unitario,
            minutos: i.minutos,
            materiales: p
                .materiales
                .iter()
                .filter(|m| m.item_id == i.id && !m.quitado)
                .map(|m| MaterialEditable {
                    id: m.id.clone(),
                    articulo_id: m.articulo_id.clone(),
                    cantidad: m.cantidad,
                    aporta_clienta: m.aporta_clienta,
                })
                .collect(),
        });
    }

    let solo = p.solo_prendas_hechas();
    let marcas = p.marcas();
    let tiene_consumo = p.tiene_consumo();
    let destinos = destinos_posibles(p.estado, solo)
        .into_iter()
        .map(|destino| Destino {
            estado: destino,
            confirmaciones: confirmaciones(p.estado, destino, &marcas, solo, tiene_consumo),
        })
        .collect();
    Ok(PedidoDetalle {
        resumen: resumen(&p, &conflictos),
        motivos: motivos(conn, &p, &conflictos)?,
        costo_materiales: p.costo(),
        notas: p.notas,
        ciclo: p.ciclo,
        conserva_consumo: p.conserva_consumo,
        items,
        materiales: filas,
        pagos: p.dinero,
        movimientos_stock: p.stock,
        tiene_consumo,
        destinos,
    })
}

/// Las prendas hechas de un pedido entregado ya están descontadas, y la de un ítem que
/// consumió una no se cambia: aceptarlo dejaría mal el stock y el costo sin aviso.
fn exigir_prendas_intactas(p: &PedidoCargado, editado: &PedidoEditable) -> Result<()> {
    if p.estado == Estado::Entregado {
        let antes: BTreeSet<(&str, &str, i64)> = p
            .items_vigentes()
            .filter_map(|i| Some((i.id.as_str(), i.prenda_id.as_deref()?, i.cantidad)))
            .collect();
        let despues: BTreeSet<(&str, &str, i64)> = editado
            .items
            .iter()
            .filter_map(|i| Some((i.id.as_str(), i.prenda_id.as_deref()?, i.cantidad)))
            .collect();
        exigir(
            antes == despues,
            "prendas de un pedido entregado: hay que volverlo a listo",
        )?;
    }
    for item in &editado.items {
        let antes = p.items.iter().find(|i| i.id == item.id);
        if let Some(prenda) = antes.and_then(|i| i.prenda_id.as_ref()) {
            exigir(
                item.prenda_id.as_ref() == Some(prenda) || p.consumido(&item.id, prenda) == 0,
                "la prenda de este ítem ya se descontó",
            )?;
        }
    }
    Ok(())
}

/// Los cambios de un cambio de estado ya validado.
fn cambios_de_estado(
    conn: &Connection,
    p: &PedidoCargado,
    destino: Estado,
    consumo: &[ConsumoReal],
    conservar_consumo: bool,
    fecha: NaiveDate,
) -> Result<Vec<Cambio>> {
    use Estado::*;
    let actual = p.estado;
    let grupo = identificadores::nuevo();
    let mut cambios = Vec::new();

    // Lo que este paso descuenta, por ítem y artículo.
    let mut usado: BTreeMap<(&str, &str), i64> = BTreeMap::new();
    // Material: al empezar a confeccionar o al saltarse ese paso.
    let avanza = matches!(actual, Confirmado | EnConfeccion | Listo)
        && matches!(destino, EnConfeccion | Listo | Entregado)
        && destino > actual;
    if avanza && (actual == Confirmado || !p.tiene_consumo()) {
        for c in consumo {
            no_negativo(c.cantidad, "cantidad")?;
            let item = p.items_vigentes().find(|i| i.id == c.item_id);
            let item = item.ok_or(Error::NoExiste("pedido_item"))?;
            if item.prenda_id.as_ref() != Some(&c.articulo_id) {
                exigir_ficha(conn, "articulo", &c.articulo_id)?;
                let suma = usado.entry((&c.item_id, &c.articulo_id)).or_default();
                *suma = suma.saturating_add(c.cantidad);
            }
        }
    }
    // Prendas ya hechas: al entregar, lo que falte descontar de cada ítem.
    if destino == Entregado {
        for item in p.items_vigentes() {
            let Some(prenda) = &item.prenda_id else {
                continue;
            };
            let falta = item
                .cantidad
                .saturating_mul(1000)
                .saturating_sub(p.consumido(&item.id, prenda));
            if falta > 0 {
                usado.insert((&item.id, prenda), falta);
            }
        }
    }
    usado.retain(|_, cantidad| *cantidad > 0);

    // Al volver atrás. De listo a confirmado no se anula nada: queda en "Revisar".
    let mut anular: Vec<&MovimientoStock> = p
        .consumos()
        .filter(|c| match (actual, destino) {
            (Entregado, Listo) => p.es_de_prenda(c),
            (EnConfeccion, Confirmado) => !p.es_de_prenda(c),
            (Cancelado, Confirmado) => !conservar_consumo,
            _ => false,
        })
        .collect();
    // Lo recuperado de algo que se anula tampoco ocurrió: con material, todo lo
    // recuperado; con una prenda hecha, lo recuperado de esa prenda.
    let hay_material = anular.iter().any(|c| !p.es_de_prenda(c));
    let articulos: HashSet<&str> = anular.iter().map(|c| c.articulo_id.as_str()).collect();
    anular.extend(p.stock.iter().filter(|m| {
        m.tipo == TipoStock::Recuperado
            && (hay_material || articulos.contains(m.articulo_id.as_str()))
    }));
    cambios.extend(
        anular
            .iter()
            .map(|c| anulacion(ClaseMovimiento::Stock, &c.id)),
    );

    // El ciclo sube al anular, y hasta que los identificadores de lo nuevo estén libres:
    // al unir equipos puede volver a uno ya usado.
    let mut ciclo = p.ciclo.saturating_add(i64::from(!anular.is_empty()));
    let tomado = |ciclo: i64| -> Result<bool> {
        for (item, articulo) in usado.keys() {
            if ya_anotado(
                conn,
                &identificadores::consumo(&p.id, item, articulo, ciclo),
            )? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    while tomado(ciclo)? {
        ciclo = ciclo.checked_add(1).ok_or(Error::DatoInvalido("ciclo"))?;
    }
    for (&(item, articulo), &cantidad) in &usado {
        let movimiento = NuevoStock {
            id: identificadores::consumo(&p.id, item, articulo, ciclo),
            articulo_id: articulo.into(),
            tipo: TipoStock::Consumo,
            cantidad: -cantidad,
            costo: costo(conn, articulo, cantidad)?,
            fecha,
            pedido_id: Some(p.id.clone()),
            pedido_item_id: Some(item.into()),
            grupo_id: grupo.clone(),
            nota: String::new(),
        };
        cambios.push(movimiento.cambio());
    }

    let cierra = matches!(destino, Entregado | Cancelado);
    let conserva = conservar_consumo
        && p.consumos().next().is_some()
        && (destino == Cancelado || (actual, destino) == (Cancelado, Confirmado));
    let mut campos = vec![
        ("estado", json!(destino.clave())),
        ("fecha_cierre", json!(cierra.then(|| texto_fecha(fecha)))),
        ("conserva_consumo", json!(i64::from(conserva))),
    ];
    if ciclo != p.ciclo {
        campos.push(("ciclo", json!(ciclo)));
    }
    cambios.push(Cambio {
        tabla: "pedido",
        id: p.id.clone(),
        campos,
    });
    Ok(cambios)
}

impl Taller {
    /// `buscar` mira el nombre de la clienta y las descripciones, sin distinguir
    /// mayúsculas ni tildes.
    pub fn pedidos(&self, filtro: FiltroPedidos, buscar: &str) -> Result<Vec<PedidoResumen>> {
        let donde = match filtro {
            FiltroPedidos::Abiertos => {
                "p.estado IN ('presupuesto', 'confirmado', 'en_confeccion', 'listo')"
            }
            FiltroPedidos::Cerrados => "p.estado IN ('entregado', 'cancelado')",
        };
        let mut pedidos = cargar(&self.conn, donde, [])?;
        let buscado = para_buscar(buscar.trim());
        if !buscado.is_empty() {
            pedidos.retain(|p| {
                para_buscar(&p.clienta).contains(&buscado)
                    || p.items_vigentes()
                        .any(|i| para_buscar(&i.descripcion).contains(&buscado))
            });
        }
        ordenar(&mut pedidos);
        let conflictos = conflictivos(&self.conn)?;
        Ok(pedidos.iter().map(|p| resumen(p, &conflictos)).collect())
    }

    /// Abiertos y después cerrados, en el orden de `pedidos`.
    pub fn pedidos_de_clienta(&self, clienta_id: &str) -> Result<Vec<PedidoResumen>> {
        let mut pedidos = cargar(&self.conn, "p.clienta_id = ?1", [clienta_id])?;
        ordenar(&mut pedidos);
        let conflictos = conflictivos(&self.conn)?;
        Ok(pedidos.iter().map(|p| resumen(p, &conflictos)).collect())
    }

    pub fn detalle_pedido(&self, id: &str) -> Result<Option<PedidoDetalle>> {
        carga::uno(&self.conn, id)?
            .map(|p| armar_detalle(&self.conn, p))
            .transpose()
    }

    /// Un pedido nuevo queda en presupuesto. Los ítems y materiales que ya no vienen
    /// quedan `quitado`; lo consumido no se toca.
    pub fn guardar_pedido(&mut self, p: &PedidoEditable) -> Result<String> {
        no_negativo(p.anticipo, "anticipo")?;
        for i in &p.items {
            exigir((1..=TOPE_UNIDADES).contains(&i.cantidad), "cantidad")?;
            no_negativo(i.precio_unitario, "precio")?;
            no_negativo(i.cantidad.saturating_mul(i.precio_unitario), "precio")?;
            minutos_validos(i.minutos)?;
            for m in &i.materiales {
                no_negativo(m.cantidad, "cantidad")?;
            }
        }
        self.registrar_con(|tx| {
            exigir_ficha(tx, "clienta", &p.clienta_id)?;
            let nuevo = !tx
                .prepare("SELECT 1 FROM pedido WHERE id = ?1 AND creado_en IS NOT NULL")?
                .exists([&p.id])?;
            if !nuevo {
                exigir_prendas_intactas(&exigir_pedido(tx, &p.id)?, p)?;
            }
            let mut campos = vec![
                ("clienta_id", json!(p.clienta_id)),
                ("anticipo", json!(p.anticipo)),
                ("entrega_prometida", json!(p.entrega.map(texto_fecha))),
                ("notas", json!(p.notas)),
            ];
            if nuevo {
                campos.push(("estado", json!(Estado::Presupuesto.clave())));
                campos.push(("ciclo", json!(0)));
                campos.push(("conserva_consumo", json!(0)));
                campos.push(("fecha_cierre", json!(null)));
            }
            let mut cambios: Vec<Cambio> =
                ficha(tx, "pedido", &p.id, campos)?.into_iter().collect();
            for (orden, i) in p.items.iter().enumerate() {
                let campos = vec![
                    ("pedido_id", json!(p.id)),
                    ("descripcion", json!(i.descripcion)),
                    ("modelo_id", json!(i.modelo_id)),
                    ("prenda_id", json!(i.prenda_id)),
                    ("cantidad", json!(i.cantidad)),
                    ("precio_unitario", json!(i.precio_unitario)),
                    ("minutos", json!(i.minutos)),
                    ("orden", json!(orden)),
                    ("quitado", json!(0)),
                ];
                cambios.extend(ficha(tx, "pedido_item", &i.id, campos)?);
                for m in &i.materiales {
                    let campos = vec![
                        ("pedido_id", json!(p.id)),
                        ("pedido_item_id", json!(i.id)),
                        ("articulo_id", json!(m.articulo_id)),
                        ("cantidad", json!(m.cantidad)),
                        ("aporta_clienta", json!(i64::from(m.aporta_clienta))),
                        ("quitado", json!(0)),
                    ];
                    cambios.extend(ficha(tx, "pedido_material", &m.id, campos)?);
                }
            }
            let items: HashSet<&str> = p.items.iter().map(|i| i.id.as_str()).collect();
            let materiales: HashSet<&str> = p
                .items
                .iter()
                .flat_map(|i| i.materiales.iter().map(|m| m.id.as_str()))
                .collect();
            for (tabla, quedan) in [("pedido_item", items), ("pedido_material", materiales)] {
                let guardados: Vec<String> = tx
                    .prepare(&format!(
                        "SELECT id FROM {tabla}
                         WHERE pedido_id = ?1 AND quitado = 0 AND creado_en IS NOT NULL"
                    ))?
                    .query_map(params![p.id], |f| f.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                for id in guardados.iter().filter(|id| !quedan.contains(id.as_str())) {
                    cambios.extend(ficha(tx, tabla, id, vec![("quitado", json!(1))])?);
                }
            }
            Ok((cambios, p.id.clone()))
        })
    }

    /// `previo`: un anticipo recibido antes de usar la app; no entra en la caja.
    pub fn pagar(
        &mut self,
        clave: &str,
        pedido_id: &str,
        importe: i64,
        fecha: NaiveDate,
        previo: bool,
    ) -> Result<()> {
        let tipo = if previo {
            TipoDinero::PagoPrevio
        } else {
            TipoDinero::PagoPedido
        };
        self.dinero_de_pedido(clave, pedido_id, tipo, importe, fecha)
    }

    pub fn devolver(
        &mut self,
        clave: &str,
        pedido_id: &str,
        importe: i64,
        fecha: NaiveDate,
    ) -> Result<()> {
        self.dinero_de_pedido(clave, pedido_id, TipoDinero::Devolucion, importe, fecha)
    }

    fn dinero_de_pedido(
        &mut self,
        clave: &str,
        pedido_id: &str,
        tipo: TipoDinero,
        importe: i64,
        fecha: NaiveDate,
    ) -> Result<()> {
        positivo(importe, "importe")?;
        self.registrar_con(|tx| {
            if ya_anotado(tx, clave)? {
                return Ok((Vec::new(), ()));
            }
            exigir_ficha(tx, "pedido", pedido_id)?;
            let dinero = NuevoDinero {
                id: clave.into(),
                tipo,
                importe,
                fecha,
                pedido_id: Some(pedido_id.into()),
                grupo_id: clave.into(),
                nota: String::new(),
            };
            Ok((vec![dinero.cambio()], ()))
        })
    }

    /// Pasa a `destino` y hace lo que ese paso implica. `consumo` es lo usado, para cuando
    /// se empieza a confeccionar o se salta ese paso. `conservar_consumo`: al cancelar,
    /// ella vio lo consumido; al reactivar, sigue siendo válido. Pedir el estado actual no
    /// hace nada.
    pub fn cambiar_estado(
        &mut self,
        pedido_id: &str,
        destino: Estado,
        consumo: &[ConsumoReal],
        conservar_consumo: bool,
        fecha: NaiveDate,
    ) -> Result<()> {
        self.registrar_con(|tx| {
            let p = exigir_pedido(tx, pedido_id)?;
            if p.estado == destino {
                return Ok((Vec::new(), ()));
            }
            if !destinos_posibles(p.estado, p.solo_prendas_hechas()).contains(&destino) {
                return Err(Error::DestinoNoPosible {
                    actual: p.estado,
                    destino,
                });
            }
            let cambios = cambios_de_estado(tx, &p, destino, consumo, conservar_consumo, fecha)?;
            Ok((cambios, ()))
        })
    }

    /// Lo previsto de cada ítem menos lo ya consumido.
    pub fn consumo_previsto(&self, pedido_id: &str) -> Result<Vec<ConsumoPrevisto>> {
        let p = exigir_pedido(&self.conn, pedido_id)?;
        let mut lista = Vec::new();
        for fila in materiales(&p) {
            let cantidad = fila.previsto.saturating_sub(fila.consumido);
            if fila.aporta_clienta || cantidad <= 0 {
                continue;
            }
            let (nombre, unidad) = nombre_y_unidad(&self.conn, &fila.articulo_id)?;
            lista.push(ConsumoPrevisto {
                item_id: fila.item_id,
                articulo_id: fila.articulo_id,
                nombre,
                unidad,
                cantidad,
            });
        }
        Ok(lista)
    }

    /// Material extra, además del consumo inicial.
    pub fn agregar_consumo(
        &mut self,
        clave: &str,
        pedido_id: &str,
        item_id: &str,
        articulo_id: &str,
        cantidad: i64,
        fecha: NaiveDate,
    ) -> Result<()> {
        positivo(cantidad, "cantidad")?;
        self.registrar_con(|tx| {
            if ya_anotado(tx, clave)? {
                return Ok((Vec::new(), ()));
            }
            let p = exigir_pedido(tx, pedido_id)?;
            if !p.items.iter().any(|i| i.id == item_id) {
                return Err(Error::NoExiste("pedido_item"));
            }
            exigir_ficha(tx, "articulo", articulo_id)?;
            let stock = NuevoStock {
                id: clave.into(),
                articulo_id: articulo_id.into(),
                tipo: TipoStock::Consumo,
                cantidad: -cantidad,
                costo: costo(tx, articulo_id, cantidad)?,
                fecha,
                pedido_id: Some(p.id),
                pedido_item_id: Some(item_id.into()),
                grupo_id: clave.into(),
                nota: String::new(),
            };
            Ok((vec![stock.cambio()], ()))
        })
    }

    /// Material de un pedido que vuelve al stock y descuenta su costo.
    pub fn recuperar(
        &mut self,
        clave: &str,
        pedido_id: &str,
        articulo_id: &str,
        cantidad: i64,
        fecha: NaiveDate,
    ) -> Result<()> {
        positivo(cantidad, "cantidad")?;
        self.registrar_con(|tx| {
            if ya_anotado(tx, clave)? {
                return Ok((Vec::new(), ()));
            }
            exigir_ficha(tx, "pedido", pedido_id)?;
            exigir_ficha(tx, "articulo", articulo_id)?;
            let stock = NuevoStock {
                id: clave.into(),
                articulo_id: articulo_id.into(),
                tipo: TipoStock::Recuperado,
                cantidad,
                costo: costo_de_recuperar(tx, pedido_id, articulo_id, cantidad, None)?,
                fecha,
                pedido_id: Some(pedido_id.into()),
                pedido_item_id: None,
                grupo_id: clave.into(),
                nota: String::new(),
            };
            Ok((vec![stock.cambio()], ()))
        })
    }
}

/// En proporción a los consumos vigentes del artículo en el pedido; sin consumo, el costo
/// actual. `sin` es el `recuperado` que se está corrigiendo: no cuenta en nada.
pub(crate) fn costo_de_recuperar(
    conn: &Connection,
    pedido_id: &str,
    articulo_id: &str,
    cantidad: i64,
    sin: Option<&MovimientoStock>,
) -> Result<i64> {
    let (mut consumida, mut consumido, mut recuperado) = (0_i64, 0_i64, 0_i64);
    for m in movimientos::stock(conn, "m.pedido_id = ?1", [pedido_id])? {
        if m.articulo_id != articulo_id || sin.is_some_and(|s| s.id == m.id) {
            continue;
        }
        match m.tipo {
            TipoStock::Consumo => {
                consumida = consumida.saturating_sub(m.cantidad);
                consumido = consumido.saturating_add(m.costo);
            }
            TipoStock::Recuperado => recuperado = recuperado.saturating_add(m.costo),
            _ => {}
        }
    }
    if consumida <= 0 {
        return match sin {
            Some(original) => costo_en_su_lugar(conn, original, cantidad),
            None => costo(conn, articulo_id, cantidad),
        };
    }
    Ok(costo_recuperado(consumido, consumida, cantidad, recuperado))
}
