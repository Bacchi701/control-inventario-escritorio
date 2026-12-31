//! Ganancia y caja de un período, sus movimientos y los gastos.

use chrono::NaiveDate;
use rusqlite::params;

use super::carga::cargar;
use super::movimientos::{
    self, MovimientoDinero, NuevoDinero, TipoDinero, TipoStock, suma, ya_anotado,
};
use super::{positivo, texto_fecha};
use crate::calculo::{DatosGanancia, Estado, ganancia};
use crate::error::Result;
use crate::taller::Taller;

/// Lo que entró y salió de la caja en el período, por tipo. Los pagos previos no cuentan.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DesgloseCaja {
    pub pagos: i64,
    pub ventas: i64,
    pub compras: i64,
    pub gastos: i64,
    pub devoluciones: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResumenDinero {
    pub datos: DatosGanancia,
    pub ganancia: i64,
    pub caja: i64,
    pub desglose: DesgloseCaja,
    /// Minutos de los pedidos entregados en el período.
    pub minutos_entregados: i64,
    /// Precio menos costo de esos pedidos: con los minutos da la ganancia por hora.
    pub ganancia_entregados: i64,
}

impl Taller {
    /// `desde` y `hasta` inclusive.
    pub fn resumen_dinero(&self, desde: NaiveDate, hasta: NaiveDate) -> Result<ResumenDinero> {
        let rango = [texto_fecha(desde), texto_fecha(hasta)];
        let mut datos = DatosGanancia::default();
        let (mut minutos, mut de_entregados) = (0_i64, 0_i64);
        let cerrados = cargar(
            &self.conn,
            "p.estado IN ('entregado', 'cancelado') AND p.fecha_cierre BETWEEN ?1 AND ?2",
            [&rango[0], &rango[1]],
        )?;
        for p in cerrados {
            let costo = p.costo();
            datos.costo_pedidos = datos.costo_pedidos.saturating_add(costo);
            if p.estado == Estado::Entregado {
                let total = p.total();
                datos.pedidos_entregados = datos.pedidos_entregados.saturating_add(total);
                de_entregados = de_entregados.saturating_add(total.saturating_sub(costo));
                minutos = minutos.saturating_add(p.minutos());
            } else {
                datos.retenido_cancelados = datos.retenido_cancelados.saturating_add(p.pagado());
            }
        }

        let mut caja = DesgloseCaja::default();
        let mut consulta = self.conn.prepare_cached(
            "SELECT tipo, sum(importe / 1000000), sum(importe % 1000000) FROM dinero_vigente
             WHERE fecha BETWEEN ?1 AND ?2 GROUP BY tipo",
        )?;
        let mut filas = consulta.query(params![rango[0], rango[1]])?;
        while let Some(f) = filas.next()? {
            let suma = suma(f, 1)?;
            match TipoDinero::desde_clave(&f.get::<_, String>(0)?) {
                Some(TipoDinero::PagoPedido) => caja.pagos = suma,
                Some(TipoDinero::Venta) => caja.ventas = suma,
                Some(TipoDinero::Compra) => caja.compras = suma,
                Some(TipoDinero::Gasto) => caja.gastos = suma,
                Some(TipoDinero::Devolucion) => caja.devoluciones = suma,
                Some(TipoDinero::PagoPrevio) | None => {}
            }
        }
        datos.ventas = caja.ventas;
        datos.gastos = caja.gastos;

        let mut consulta = self.conn.prepare_cached(
            "SELECT tipo, sum(costo / 1000000), sum(costo % 1000000),
                    sum(iif(cantidad < 0, -costo, costo) / 1000000),
                    sum(iif(cantidad < 0, -costo, costo) % 1000000)
             FROM stock_vigente
             WHERE fecha BETWEEN ?1 AND ?2 AND tipo IN ('venta', 'merma', 'ajuste')
             GROUP BY tipo",
        )?;
        let mut filas = consulta.query(params![rango[0], rango[1]])?;
        while let Some(f) = filas.next()? {
            match TipoStock::desde_clave(&f.get::<_, String>(0)?) {
                Some(TipoStock::Venta) => datos.costo_ventas = suma(f, 1)?,
                Some(TipoStock::Merma) => datos.mermas = suma(f, 1)?,
                Some(TipoStock::Ajuste) => datos.ajustes = suma(f, 3)?,
                _ => {}
            }
        }

        Ok(ResumenDinero {
            ganancia: ganancia(&datos),
            caja: caja
                .pagos
                .saturating_add(caja.ventas)
                .saturating_sub(caja.compras)
                .saturating_sub(caja.gastos)
                .saturating_sub(caja.devoluciones),
            datos,
            desglose: caja,
            minutos_entregados: minutos,
            ganancia_entregados: de_entregados,
        })
    }

    /// Del más nuevo al más viejo.
    pub fn movimientos_dinero(
        &self,
        desde: NaiveDate,
        hasta: NaiveDate,
    ) -> Result<Vec<MovimientoDinero>> {
        movimientos::dinero(
            &self.conn,
            "m.fecha BETWEEN ?1 AND ?2",
            [texto_fecha(desde), texto_fecha(hasta)],
        )
    }

    pub fn gastar(
        &mut self,
        clave: &str,
        importe: i64,
        fecha: NaiveDate,
        nota: &str,
    ) -> Result<()> {
        positivo(importe, "importe")?;
        self.registrar_con(|tx| {
            if ya_anotado(tx, clave)? {
                return Ok((Vec::new(), ()));
            }
            let dinero = NuevoDinero {
                id: clave.into(),
                tipo: TipoDinero::Gasto,
                importe,
                fecha,
                pedido_id: None,
                grupo_id: clave.into(),
                nota: nota.into(),
            };
            Ok((vec![dinero.cambio()], ()))
        })
    }
}
