//! Artículos, compras, conteos, mermas, producción, ventas, modelos y lo que falta comprar.

use std::collections::{BTreeSet, HashMap};

use chrono::NaiveDate;
use rusqlite::{Connection, params};
use serde_json::json;

use super::carga::{PedidoCargado, con_reservas, reservas};
use super::movimientos::{
    self, MovimientoStock, NuevoDinero, NuevoStock, TipoArticulo, TipoDinero, TipoStock, costo,
    existencia, suma, ya_anotado,
};
use super::{
    CantidadArticulo, exigir, exigir_ficha, ficha, minutos_validos, no_negativo, para_buscar,
    para_ordenar, positivo,
};
use crate::calculo::costo_materiales;
use crate::error::Result;
use crate::formato::TOPE;
use crate::operaciones::aplicador::UNIDADES;
use crate::operaciones::identificadores::acompanante;
use crate::taller::Taller;

/// Cantidades en milésimas. `disponible` es la existencia menos lo reservado.
#[derive(Debug, Clone, PartialEq)]
pub struct ArticuloResumen {
    pub id: String,
    pub nombre: String,
    pub tipo: TipoArticulo,
    pub unidad: String,
    pub existencia: i64,
    pub reservado: i64,
    pub disponible: i64,
    pub minimo: i64,
    /// `disponible` es negativo o está bajo el mínimo.
    pub falta: bool,
    pub precio_venta: i64,
    pub archivado: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArticuloEditable {
    pub id: String,
    pub nombre: String,
    pub tipo: TipoArticulo,
    /// `m`, `cm`, `unidad`, `kg`, `g`, `rollo` o `cono`.
    pub unidad: String,
    pub minimo: i64,
    pub precio_venta: i64,
    pub archivado: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Faltante {
    pub articulo_id: String,
    pub nombre: String,
    pub unidad: String,
    pub disponible: i64,
    pub minimo: i64,
    /// Cuánto comprar para quedar en el mínimo, sin negativos.
    pub falta: i64,
    /// Las clientas con pedidos que lo tienen reservado.
    pub clientas: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Modelo {
    pub id: String,
    pub nombre: String,
    pub minutos: i64,
    pub precio: i64,
    pub archivado: bool,
    pub materiales: Vec<MaterialModelo>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MaterialModelo {
    pub id: String,
    pub articulo_id: String,
    pub nombre: String,
    pub unidad: String,
    /// Por prenda.
    pub cantidad: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModeloEditable {
    pub id: String,
    pub nombre: String,
    pub minutos: i64,
    pub precio: i64,
    pub archivado: bool,
    pub materiales: Vec<MaterialModeloEditable>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MaterialModeloEditable {
    pub id: String,
    pub articulo_id: String,
    pub cantidad: i64,
}

/// Todos los artículos completos, o solo el pedido, con existencia y reservado.
/// `pedidos` son los de `con_reservas`.
fn resumenes(
    conn: &Connection,
    pedidos: &[PedidoCargado],
    id: Option<&str>,
) -> Result<Vec<ArticuloResumen>> {
    let reservado = reservas(pedidos);
    let existencias: HashMap<String, i64> = match id {
        Some(id) => HashMap::from([(id.to_owned(), existencia(conn, id)?)]),
        None => conn
            .prepare_cached(
                "SELECT articulo_id, sum(cantidad / 1000000), sum(cantidad % 1000000)
                 FROM stock_vigente GROUP BY articulo_id",
            )?
            .query_map([], |f| Ok((f.get(0)?, suma(f, 1)?)))?
            .collect::<rusqlite::Result<_>>()?,
    };
    let filtro = if id.is_some() { "AND id = ?1" } else { "" };
    let mut consulta = conn.prepare(&format!(
        "SELECT id, nombre, tipo, unidad, minimo, precio_venta, archivado
         FROM articulo WHERE creado_en IS NOT NULL {filtro}"
    ))?;
    let mut filas = consulta.query(rusqlite::params_from_iter(id))?;
    let mut lista = Vec::new();
    while let Some(f) = filas.next()? {
        let id: String = f.get(0)?;
        let Some(tipo) = TipoArticulo::desde_clave(&f.get::<_, String>(2)?) else {
            continue;
        };
        let existencia = existencias.get(&id).copied().unwrap_or(0);
        let reservado = reservado.get(&id).copied().unwrap_or(0);
        let disponible = existencia.saturating_sub(reservado);
        let minimo: i64 = f.get(4)?;
        lista.push(ArticuloResumen {
            id,
            nombre: f.get(1)?,
            tipo,
            unidad: f.get(3)?,
            existencia,
            reservado,
            disponible,
            minimo,
            falta: disponible < minimo || disponible < 0,
            precio_venta: f.get(5)?,
            archivado: f.get(6)?,
        });
    }
    lista.sort_by_cached_key(|a| (para_ordenar(&a.nombre), a.id.clone()));
    Ok(lista)
}

fn leer_modelos(conn: &Connection, id: Option<&str>) -> Result<Vec<Modelo>> {
    let (de_modelo, de_material) = match id {
        Some(_) => ("AND id = ?1", "AND m.modelo_id = ?1"),
        None => ("", ""),
    };
    let mut materiales: HashMap<String, Vec<MaterialModelo>> = HashMap::new();
    let mut consulta = conn.prepare(&format!(
        "SELECT m.modelo_id, m.id, m.articulo_id, coalesce(a.nombre, ''), coalesce(a.unidad, ''),
                m.cantidad
         FROM modelo_material m LEFT JOIN articulo a ON a.id = m.articulo_id
         WHERE m.quitado = 0 AND m.creado_en IS NOT NULL {de_material}
         ORDER BY m.creado_en, m.id"
    ))?;
    let mut filas = consulta.query(rusqlite::params_from_iter(id))?;
    while let Some(f) = filas.next()? {
        materiales
            .entry(f.get(0)?)
            .or_default()
            .push(MaterialModelo {
                id: f.get(1)?,
                articulo_id: f.get(2)?,
                nombre: f.get(3)?,
                unidad: f.get(4)?,
                cantidad: f.get(5)?,
            });
    }
    let mut consulta = conn.prepare(&format!(
        "SELECT id, nombre, minutos, precio, archivado FROM modelo
         WHERE creado_en IS NOT NULL {de_modelo}"
    ))?;
    let mut modelos = consulta
        .query_map(rusqlite::params_from_iter(id), |f| {
            let id: String = f.get(0)?;
            Ok(Modelo {
                materiales: materiales.remove(&id).unwrap_or_default(),
                id,
                nombre: f.get(1)?,
                minutos: f.get(2)?,
                precio: f.get(3)?,
                archivado: f.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    modelos.sort_by_cached_key(|m| (para_ordenar(&m.nombre), m.id.clone()));
    Ok(modelos)
}

impl Taller {
    /// Ordenados por nombre. `archivados` los agrega a la lista.
    pub fn articulos(
        &self,
        tipo: Option<TipoArticulo>,
        archivados: bool,
        buscar: &str,
    ) -> Result<Vec<ArticuloResumen>> {
        let buscado = para_buscar(buscar.trim());
        let pedidos = con_reservas(&self.conn)?;
        let mut lista = resumenes(&self.conn, &pedidos, None)?;
        lista.retain(|a| {
            tipo.is_none_or(|t| a.tipo == t)
                && (archivados || !a.archivado)
                && para_buscar(&a.nombre).contains(&buscado)
        });
        Ok(lista)
    }

    pub fn articulo(&self, id: &str) -> Result<Option<ArticuloResumen>> {
        let pedidos = con_reservas(&self.conn)?;
        Ok(resumenes(&self.conn, &pedidos, Some(id))?.pop())
    }

    /// Los movimientos vigentes del artículo, del más nuevo al más viejo.
    pub fn movimientos_articulo(&self, articulo_id: &str) -> Result<Vec<MovimientoStock>> {
        movimientos::stock(&self.conn, "m.articulo_id = ?1", [articulo_id])
    }

    pub fn guardar_articulo(&mut self, a: &ArticuloEditable) -> Result<()> {
        exigir(UNIDADES.contains(&a.unidad.as_str()), "unidad")?;
        no_negativo(a.precio_venta, "precio")?;
        exigir((-TOPE..=TOPE).contains(&a.minimo), "mínimo")?;
        self.registrar_con(|tx| {
            let campos = vec![
                ("nombre", json!(a.nombre)),
                ("tipo", json!(a.tipo.clave())),
                ("unidad", json!(a.unidad)),
                ("minimo", json!(a.minimo)),
                ("precio_venta", json!(a.precio_venta)),
                ("archivado", json!(i64::from(a.archivado))),
            ];
            let cambio = ficha(tx, "articulo", &a.id, campos)?;
            Ok((cambio.into_iter().collect(), ()))
        })
    }

    /// Lo que ya tenía el primer día: no es gasto ni ganancia.
    pub fn cargar_inicial(
        &mut self,
        clave: &str,
        articulo_id: &str,
        cantidad: i64,
        costo: i64,
        fecha: NaiveDate,
    ) -> Result<()> {
        self.entrada(
            clave,
            articulo_id,
            TipoStock::Inicial,
            cantidad,
            costo,
            fecha,
            "",
        )
    }

    /// `costo` es el total pagado.
    pub fn comprar(
        &mut self,
        clave: &str,
        articulo_id: &str,
        cantidad: i64,
        costo: i64,
        fecha: NaiveDate,
        nota: &str,
    ) -> Result<()> {
        self.entrada(
            clave,
            articulo_id,
            TipoStock::Compra,
            cantidad,
            costo,
            fecha,
            nota,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn entrada(
        &mut self,
        clave: &str,
        articulo_id: &str,
        tipo: TipoStock,
        cantidad: i64,
        costo: i64,
        fecha: NaiveDate,
        nota: &str,
    ) -> Result<()> {
        positivo(cantidad, "cantidad")?;
        no_negativo(costo, "costo")?;
        self.registrar_con(|tx| {
            if ya_anotado(tx, clave)? {
                return Ok((Vec::new(), ()));
            }
            exigir_ficha(tx, "articulo", articulo_id)?;
            let stock = NuevoStock {
                id: clave.into(),
                articulo_id: articulo_id.into(),
                tipo,
                cantidad,
                costo,
                fecha,
                pedido_id: None,
                pedido_item_id: None,
                grupo_id: clave.into(),
                nota: nota.into(),
            };
            let mut cambios = vec![stock.cambio()];
            // Un regalo no mueve dinero: el importe de un movimiento es mayor que cero.
            if tipo == TipoStock::Compra && costo > 0 {
                let dinero = NuevoDinero {
                    id: acompanante(clave, 1),
                    tipo: TipoDinero::Compra,
                    importe: costo,
                    fecha,
                    pedido_id: None,
                    grupo_id: clave.into(),
                    nota: nota.into(),
                };
                cambios.push(dinero.cambio());
            }
            Ok((cambios, ()))
        })
    }

    /// Anota como ajuste la diferencia entre lo contado y lo que la app creía.
    pub fn contar(
        &mut self,
        clave: &str,
        articulo_id: &str,
        existencia_real: i64,
        fecha: NaiveDate,
        nota: &str,
    ) -> Result<()> {
        no_negativo(existencia_real, "cantidad")?;
        self.salida(
            clave,
            articulo_id,
            TipoStock::Ajuste,
            fecha,
            nota,
            |antes| existencia_real.saturating_sub(antes),
        )
    }

    pub fn merma(
        &mut self,
        clave: &str,
        articulo_id: &str,
        cantidad: i64,
        fecha: NaiveDate,
        nota: &str,
    ) -> Result<()> {
        positivo(cantidad, "cantidad")?;
        self.salida(clave, articulo_id, TipoStock::Merma, fecha, nota, |_| {
            -cantidad
        })
    }

    /// Un movimiento costeado hoy; `delta` recibe la existencia y devuelve la cantidad.
    fn salida(
        &mut self,
        clave: &str,
        articulo_id: &str,
        tipo: TipoStock,
        fecha: NaiveDate,
        nota: &str,
        delta: impl FnOnce(i64) -> i64,
    ) -> Result<()> {
        self.registrar_con(|tx| {
            if ya_anotado(tx, clave)? {
                return Ok((Vec::new(), ()));
            }
            exigir_ficha(tx, "articulo", articulo_id)?;
            let cantidad = delta(existencia(tx, articulo_id)?);
            if cantidad == 0 {
                return Ok((Vec::new(), ()));
            }
            let stock = NuevoStock {
                id: clave.into(),
                articulo_id: articulo_id.into(),
                tipo,
                cantidad,
                costo: costo(tx, articulo_id, cantidad)?,
                fecha,
                pedido_id: None,
                pedido_item_id: None,
                grupo_id: clave.into(),
                nota: nota.into(),
            };
            Ok((vec![stock.cambio()], ()))
        })
    }

    /// Prendas hechas para tener listas: descuenta los materiales (totales, no por prenda)
    /// y suma la prenda al costo de ellos.
    pub fn producir(
        &mut self,
        clave: &str,
        prenda_id: &str,
        cantidad: i64,
        materiales: &[CantidadArticulo],
        fecha: NaiveDate,
    ) -> Result<()> {
        positivo(cantidad, "cantidad")?;
        for m in materiales {
            no_negativo(m.cantidad, "cantidad")?;
        }
        self.registrar_con(|tx| {
            if ya_anotado(tx, clave)? {
                return Ok((Vec::new(), ()));
            }
            exigir_ficha(tx, "articulo", prenda_id)?;
            let movimiento = |id: String, articulo: &str, cantidad, costo| NuevoStock {
                id,
                articulo_id: articulo.into(),
                tipo: TipoStock::Produccion,
                cantidad,
                costo,
                fecha,
                pedido_id: None,
                pedido_item_id: None,
                grupo_id: clave.into(),
                nota: String::new(),
            };
            let mut cambios = Vec::new();
            let mut total = 0_i64;
            for (i, m) in materiales.iter().filter(|m| m.cantidad > 0).enumerate() {
                exigir_ficha(tx, "articulo", &m.articulo_id)?;
                let parte = costo(tx, &m.articulo_id, m.cantidad)?;
                total = total.saturating_add(parte);
                let id = acompanante(clave, i + 1);
                cambios.push(movimiento(id, &m.articulo_id, -m.cantidad, parte).cambio());
            }
            cambios.push(movimiento(clave.into(), prenda_id, cantidad, total).cambio());
            Ok((cambios, ()))
        })
    }

    /// Venta directa de una prenda hecha.
    pub fn vender(
        &mut self,
        clave: &str,
        prenda_id: &str,
        cantidad: i64,
        importe: i64,
        fecha: NaiveDate,
        nota: &str,
    ) -> Result<()> {
        positivo(cantidad, "cantidad")?;
        no_negativo(importe, "importe")?;
        self.registrar_con(|tx| {
            if ya_anotado(tx, clave)? {
                return Ok((Vec::new(), ()));
            }
            exigir_ficha(tx, "articulo", prenda_id)?;
            let stock = NuevoStock {
                id: clave.into(),
                articulo_id: prenda_id.into(),
                tipo: TipoStock::Venta,
                cantidad: -cantidad,
                costo: costo(tx, prenda_id, cantidad)?,
                fecha,
                pedido_id: None,
                pedido_item_id: None,
                grupo_id: clave.into(),
                nota: nota.into(),
            };
            let mut cambios = vec![stock.cambio()];
            if importe > 0 {
                let dinero = NuevoDinero {
                    id: acompanante(clave, 1),
                    tipo: TipoDinero::Venta,
                    importe,
                    fecha,
                    pedido_id: None,
                    grupo_id: clave.into(),
                    nota: nota.into(),
                };
                cambios.push(dinero.cambio());
            }
            Ok((cambios, ()))
        })
    }

    /// Costo actual de esa cantidad de un artículo.
    pub fn costo_de(&self, articulo_id: &str, cantidad: i64) -> Result<i64> {
        costo(&self.conn, articulo_id, cantidad)
    }

    /// Costo actual de varios materiales: se suman por artículo antes de costear.
    pub fn costo_materiales(&self, lineas: &[CantidadArticulo]) -> Result<i64> {
        let mut articulos = HashMap::new();
        for linea in lineas {
            let stock = movimientos::stock_de(&self.conn, &linea.articulo_id)?;
            articulos.insert(linea.articulo_id.clone(), stock);
        }
        Ok(costo_materiales(lineas, &articulos))
    }

    /// Artículos cuyo disponible es negativo o está bajo el mínimo. Uno archivado solo si
    /// un pedido necesita lo que falta.
    pub fn falta_comprar(&self) -> Result<Vec<Faltante>> {
        let pedidos = con_reservas(&self.conn)?;
        let mut clientas: HashMap<String, BTreeSet<&str>> = HashMap::new();
        for pedido in &pedidos {
            for (articulo, cantidad) in pedido.reserva() {
                if cantidad > 0 {
                    clientas
                        .entry(articulo)
                        .or_default()
                        .insert(&pedido.clienta);
                }
            }
        }
        let mut lista = resumenes(&self.conn, &pedidos, None)?;
        lista.retain(|a| a.falta && (!a.archivado || (a.reservado > 0 && a.disponible < 0)));
        Ok(lista
            .into_iter()
            .map(|a| Faltante {
                clientas: clientas
                    .get(&a.id)
                    .map(|c| c.iter().map(|n| (*n).to_owned()).collect())
                    .unwrap_or_default(),
                articulo_id: a.id,
                nombre: a.nombre,
                unidad: a.unidad,
                disponible: a.disponible,
                minimo: a.minimo,
                // En un archivado el mínimo no cuenta.
                falta: if a.archivado { 0 } else { a.minimo }
                    .saturating_sub(a.disponible)
                    .max(0),
            })
            .collect())
    }

    /// Ordenados por nombre. `archivados` los agrega a la lista.
    pub fn modelos(&self, archivados: bool) -> Result<Vec<Modelo>> {
        let mut lista = leer_modelos(&self.conn, None)?;
        lista.retain(|m| archivados || !m.archivado);
        Ok(lista)
    }

    pub fn modelo(&self, id: &str) -> Result<Option<Modelo>> {
        Ok(leer_modelos(&self.conn, Some(id))?.pop())
    }

    /// Un material que ya no viene en la lista queda `quitado`.
    pub fn guardar_modelo(&mut self, m: &ModeloEditable) -> Result<()> {
        minutos_validos(m.minutos)?;
        no_negativo(m.precio, "precio")?;
        for x in &m.materiales {
            no_negativo(x.cantidad, "cantidad")?;
        }
        self.registrar_con(|tx| {
            let campos = vec![
                ("nombre", json!(m.nombre)),
                ("minutos", json!(m.minutos)),
                ("precio", json!(m.precio)),
                ("archivado", json!(i64::from(m.archivado))),
            ];
            let mut cambios: Vec<_> = ficha(tx, "modelo", &m.id, campos)?.into_iter().collect();
            for x in &m.materiales {
                let campos = vec![
                    ("modelo_id", json!(m.id)),
                    ("articulo_id", json!(x.articulo_id)),
                    ("cantidad", json!(x.cantidad)),
                    ("quitado", json!(0)),
                ];
                cambios.extend(ficha(tx, "modelo_material", &x.id, campos)?);
            }
            let guardados: Vec<String> = tx
                .prepare(
                    "SELECT id FROM modelo_material
                     WHERE modelo_id = ?1 AND quitado = 0 AND creado_en IS NOT NULL",
                )?
                .query_map(params![m.id], |f| f.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in guardados {
                if !m.materiales.iter().any(|x| x.id == id) {
                    let campos = vec![("quitado", json!(1))];
                    cambios.extend(ficha(tx, "modelo_material", &id, campos)?);
                }
            }
            Ok((cambios, ()))
        })
    }
}
