//! Ganancia y caja del mes.

use std::rc::Rc;

use chrono::{Days, Months, NaiveDate};
use nucleo::repos::ResumenDinero;
use slint::{ComponentHandle, SharedString};

use super::historial::{fila_dinero, por_dia};
use super::textos::{self, dinero};
use super::{App, Dialogo, Tras, clave, global, modelo};
use crate::form::{Campo, fecha_campo};
use crate::interfaz::{Cifra, Dinero, Principal};

impl App {
    pub(super) fn conectar_dinero(self: &Rc<Self>, v: &Principal) {
        let g = v.global::<Dinero>();
        g.on_mover_mes(self.al(|app, n: i32| {
            let mes = app.mes.get();
            let otro = if n < 0 {
                mes.checked_sub_months(Months::new(1))
            } else {
                mes.checked_add_months(Months::new(1))
            };
            app.mes.set(otro.unwrap_or(mes));
            app.refrescar_dinero();
        }));
        g.on_accion(self.al(|app, a: SharedString| {
            if a == "gasto" {
                app.registrar_gasto();
            }
        }));
        g.on_deshacer(self.al(|app, id: SharedString| app.confirmar_deshacer(&id)));
        g.on_corregir(self.al(|app, id: SharedString| app.corregir_movimiento(&id)));
    }

    pub(super) fn refrescar_dinero(self: &Rc<Self>) {
        let desde = self.mes.get();
        let hasta = ultimo_dia(desde);
        let hoy = self.hoy();
        let Some((r, movimientos)) = self.leer(|t| {
            Ok((
                t.resumen_dinero(desde, hasta)?,
                t.movimientos_dinero(desde, hasta)?,
            ))
        }) else {
            return;
        };
        let filas = por_dia(
            movimientos.iter().map(|m| {
                let mut f = fila_dinero(m, hoy);
                // El día ya está en el encabezado.
                f.apoyo = m.nota.as_str().into();
                (m.fecha, f)
            }),
            hoy,
        );
        self.ver(|v| {
            let g = global::<Dinero>(v);
            g.set_mes(textos::mes(desde).into());
            g.set_ganancia(dinero(r.ganancia).into());
            g.set_caja(dinero(r.caja).into());
            g.set_por_hora(por_hora(&r).into());
            g.set_desglose_ganancia(modelo(desglose_ganancia(&r)));
            g.set_desglose_caja(modelo(desglose_caja(&r)));
            g.set_movimientos(modelo(filas));
        });
    }

    pub(super) fn registrar_gasto(self: &Rc<Self>) {
        let clave = clave();
        let form = self.formulario(vec![
            vec![
                Campo::dinero("importe", "Cuánto gastaste").positivo(),
                Campo::fecha("fecha", "Cuándo")
                    .obligatorio()
                    .valor(fecha_campo(self.hoy())),
            ],
            vec![
                Campo::texto("nota", "En qué")
                    .obligatorio()
                    .pista("Luz, arriendo, agujas, transporte"),
            ],
        ]);
        self.abrir(
            Dialogo::new("Registrar gasto", form, "Registrar", move |app, f| {
                let (Some(importe), Some(fecha)) = (f.dinero("importe"), f.fecha("fecha")) else {
                    return Tras::Quedar;
                };
                let nota = f.texto("nota");
                if app.escribir("Gasto registrado", Some(&clave), |t| {
                    t.gastar(&clave, importe, fecha, &nota)
                }) {
                    Tras::Cerrar
                } else {
                    Tras::Quedar
                }
            })
            .texto("Para gastos generales. Las telas y otros materiales van en Compra."),
        );
    }
}

fn ultimo_dia(primero: NaiveDate) -> NaiveDate {
    primero
        .checked_add_months(Months::new(1))
        .and_then(|f| f.checked_sub_days(Days::new(1)))
        .unwrap_or(primero)
}

/// Líneas distintas de cero, con el signo con que entran a la cuenta.
fn lineas(partes: &[(&str, i64)]) -> Vec<Cifra> {
    partes
        .iter()
        .filter(|p| p.1 != 0)
        .map(|(e, n)| Cifra {
            etiqueta: (*e).into(),
            valor: dinero(*n).into(),
            alerta: false,
        })
        .collect()
}
fn desglose_ganancia(r: &ResumenDinero) -> Vec<Cifra> {
    let d = &r.datos;
    lineas(&[
        ("Pedidos entregados", d.pedidos_entregados),
        ("Ventas de prendas hechas", d.ventas),
        ("Pagos de pedidos cancelados", d.retenido_cancelados),
        ("Materiales de los pedidos", -d.costo_pedidos),
        ("Costo de las prendas vendidas", -d.costo_ventas),
        ("Gastos generales", -d.gastos),
        ("Material perdido o dañado", -d.mermas),
        ("Diferencias al contar", d.ajustes),
    ])
}
fn desglose_caja(r: &ResumenDinero) -> Vec<Cifra> {
    let d = &r.desglose;
    lineas(&[
        ("Pagos de pedidos", d.pagos),
        ("Ventas de prendas hechas", d.ventas),
        ("Compras de material", -d.compras),
        ("Gastos generales", -d.gastos),
        ("Devoluciones", -d.devoluciones),
    ])
}
fn por_hora(r: &ResumenDinero) -> String {
    nucleo::calculo::ganancia_por_hora(r.ganancia_entregados, r.minutos_entregados)
        .map(|n| {
            format!(
                "En los pedidos entregados ganaste {} por hora de trabajo.",
                dinero(n)
            )
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_mes_termina_en_su_ultimo_dia() {
        let d = |a, m, d| NaiveDate::from_ymd_opt(a, m, d).unwrap();
        assert_eq!(ultimo_dia(d(2026, 12, 1)), d(2026, 12, 31));
        assert_eq!(ultimo_dia(d(2028, 2, 1)), d(2028, 2, 29));
    }
}
