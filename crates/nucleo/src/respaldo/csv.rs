//! Tablas para abrir en una planilla. No van cifradas.

use std::path::Path;

use super::escribir;
use crate::calculo::Estado;
use crate::error::{Error, Result};
use crate::repos::{FiltroPedidos, TipoArticulo, TipoDinero, TipoStock};
use crate::taller::Taller;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TablaCsv {
    Clientas,
    Pedidos,
    Inventario,
    MovimientosDinero,
    MovimientosStock,
}

/// Milésimas con coma decimal y sin separador de miles, para que la planilla las sume.
fn cantidad(milesimas: i64) -> String {
    let signo = if milesimas < 0 { "-" } else { "" };
    let absoluto = milesimas.unsigned_abs();
    let decimales = format!("{:03}", absoluto % 1000);
    let decimales = decimales.trim_end_matches('0');
    let coma = if decimales.is_empty() { "" } else { "," };
    format!("{signo}{}{coma}{decimales}", absoluto / 1000)
}

fn es_numero(texto: &str) -> bool {
    let sin_signo = texto.strip_prefix('-').unwrap_or(texto);
    let digitos = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    match sin_signo.split_once(',') {
        Some((entero, decimales)) => digitos(entero) && digitos(decimales),
        None => digitos(sin_signo),
    }
}

/// Una planilla ejecutaría como fórmula lo que empieza así.
fn celda(texto: String) -> String {
    if texto.starts_with(['=', '+', '-', '@', '\t', '\r']) && !es_numero(&texto) {
        format!("'{texto}")
    } else {
        texto
    }
}

fn si_no(valor: bool) -> String {
    if valor { "sí" } else { "no" }.into()
}

fn estado(e: Estado) -> &'static str {
    match e {
        Estado::Presupuesto => "Presupuesto",
        Estado::Confirmado => "Confirmado",
        Estado::EnConfeccion => "En confección",
        Estado::Listo => "Listo",
        Estado::Entregado => "Entregado",
        Estado::Cancelado => "Cancelado",
    }
}

fn de_stock(t: TipoStock) -> &'static str {
    match t {
        TipoStock::Inicial => "Carga inicial",
        TipoStock::Compra => "Compra",
        TipoStock::Consumo => "Usado en pedido",
        TipoStock::Produccion => "Producción",
        TipoStock::Venta => "Venta",
        TipoStock::Ajuste => "Ajuste",
        TipoStock::Recuperado => "Recuperado",
        TipoStock::Merma => "Merma",
    }
}

fn de_dinero(t: TipoDinero) -> &'static str {
    match t {
        TipoDinero::PagoPedido => "Pago de pedido",
        TipoDinero::PagoPrevio => "Pago anterior",
        TipoDinero::Venta => "Venta",
        TipoDinero::Compra => "Compra",
        TipoDinero::Gasto => "Gasto",
        TipoDinero::Devolucion => "Devolución",
    }
}

impl Taller {
    /// Las filas de la tabla, con la de encabezados primero.
    fn filas_csv(&self, tabla: TablaCsv) -> Result<Vec<Vec<String>>> {
        let fecha = |f: chrono::NaiveDate| f.format("%Y-%m-%d").to_string();
        let titulos: &[&str];
        let mut filas: Vec<Vec<String>> = Vec::new();
        match tabla {
            TablaCsv::Clientas => {
                titulos = &[
                    "Nombre",
                    "Teléfono",
                    "Medidas",
                    "Notas",
                    "Archivada",
                    "Pedidos abiertos",
                    "Saldo",
                ];
                let mut fichas = self.fichas_de_clientas()?;
                for c in self.clientas("")? {
                    let Some(ficha) = fichas.remove(&c.id) else {
                        continue;
                    };
                    let medidas: Vec<String> = ficha
                        .medidas
                        .iter()
                        .map(|m| format!("{}: {}", m.nombre, m.valor))
                        .collect();
                    filas.push(vec![
                        c.nombre,
                        c.telefono,
                        medidas.join(", "),
                        ficha.notas,
                        si_no(c.archivada),
                        c.pedidos_abiertos.to_string(),
                        c.saldo.to_string(),
                    ]);
                }
            }
            TablaCsv::Pedidos => {
                titulos = &[
                    "Clienta",
                    "Descripción",
                    "Estado",
                    "Entrega",
                    "Cerrado",
                    "Total",
                    "Anticipo",
                    "Pagado",
                    "Saldo",
                ];
                let mut pedidos = self.pedidos(FiltroPedidos::Abiertos, "")?;
                pedidos.extend(self.pedidos(FiltroPedidos::Cerrados, "")?);
                for p in pedidos {
                    filas.push(vec![
                        p.clienta,
                        p.descripcion,
                        estado(p.estado).into(),
                        p.entrega.map(fecha).unwrap_or_default(),
                        p.fecha_cierre.map(fecha).unwrap_or_default(),
                        p.total.to_string(),
                        p.anticipo.to_string(),
                        p.pagado.to_string(),
                        p.marcas.saldo.to_string(),
                    ]);
                }
            }
            TablaCsv::Inventario => {
                titulos = &[
                    "Nombre",
                    "Tipo",
                    "Unidad",
                    "Existencia",
                    "Reservado",
                    "Disponible",
                    "Mínimo",
                    "Precio de venta",
                    "Archivado",
                ];
                for a in self.articulos(None, true, "")? {
                    let tipo = match a.tipo {
                        TipoArticulo::Material => "Material",
                        TipoArticulo::Prenda => "Prenda",
                    };
                    filas.push(vec![
                        a.nombre,
                        tipo.into(),
                        a.unidad,
                        cantidad(a.existencia),
                        cantidad(a.reservado),
                        cantidad(a.disponible),
                        cantidad(a.minimo),
                        a.precio_venta.to_string(),
                        si_no(a.archivado),
                    ]);
                }
            }
            TablaCsv::MovimientosDinero => {
                titulos = &["Fecha", "Tipo", "Importe", "Clienta", "Nota"];
                for m in self.todo_el_dinero()? {
                    filas.push(vec![
                        fecha(m.fecha),
                        de_dinero(m.tipo).into(),
                        m.importe.to_string(),
                        m.clienta.unwrap_or_default(),
                        m.nota,
                    ]);
                }
            }
            TablaCsv::MovimientosStock => {
                titulos = &[
                    "Fecha",
                    "Artículo",
                    "Tipo",
                    "Cantidad",
                    "Unidad",
                    "Costo",
                    "Clienta",
                    "Nota",
                ];
                for m in self.todo_el_stock()? {
                    filas.push(vec![
                        fecha(m.fecha),
                        m.articulo,
                        de_stock(m.tipo).into(),
                        cantidad(m.cantidad),
                        m.unidad,
                        m.costo.to_string(),
                        m.clienta.unwrap_or_default(),
                        m.nota,
                    ]);
                }
            }
        }
        filas.insert(0, titulos.iter().map(|t| (*t).to_owned()).collect());
        Ok(filas)
    }

    /// UTF-8 con BOM y `;`, como lo abre una planilla en Chile.
    pub fn csv(&self, destino: &Path, tabla: TablaCsv) -> Result<()> {
        let mut salida = ::csv::WriterBuilder::new()
            .delimiter(b';')
            .terminator(::csv::Terminator::CRLF)
            .from_writer(Vec::new());
        for fila in self.filas_csv(tabla)? {
            salida
                .write_record(fila.into_iter().map(celda))
                .map_err(|e| Error::Archivo(std::io::Error::other(e)))?;
        }
        let datos = salida
            .into_inner()
            .map_err(|e| Error::Archivo(std::io::Error::other(e.to_string())))?;
        escribir(destino, &[b"\xEF\xBB\xBF", &datos])
    }
}
