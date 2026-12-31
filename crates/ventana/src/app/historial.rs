//! Todo lo registrado, por día, y las correcciones que se pueden hacer desde cualquier lista.

use std::rc::Rc;

use chrono::NaiveDate;
use nucleo::repos::{
    ClaseMovimiento, MovimientoDinero, MovimientoStock, Suceso, TipoArticulo, TipoStock,
};
use slint::{ComponentHandle, SharedString};

use super::textos::{self, con_signo, con_unidad, importe_movimiento, titulo_dinero, titulo_stock};
use super::{App, Dialogo, Pantalla, Tras, global, modelo};
use crate::form::{Campo, cantidad_campo};
use crate::interfaz::{FilaSuceso, Historial, Principal};

/// Cuántos sucesos se agregan cada vez que se llega al final.
pub(super) const PAGINA: usize = 60;

impl App {
    pub(super) fn conectar_historial(self: &Rc<Self>, v: &Principal) {
        let g = v.global::<Historial>();
        let yo = Rc::downgrade(self);
        g.on_mas(move || {
            let Some(app) = yo.upgrade() else { return };
            let hay = app.sucesos.get();
            // Si la última lectura vino incompleta, ya no hay más.
            if app
                .leer(|t| t.historial(1, hay))
                .is_some_and(|l| !l.is_empty())
            {
                app.sucesos.set(hay + PAGINA);
                app.refrescar_historial();
            }
        });
        g.on_deshacer(self.al(|app, id: SharedString| app.confirmar_deshacer(&id)));
        g.on_corregir(self.al(|app, id: SharedString| app.corregir_movimiento(&id)));
    }

    pub(super) fn refrescar_historial(self: &Rc<Self>) {
        let hoy = self.hoy();
        let hasta = self.sucesos.get();
        let Some(lista) = self.leer(|t| t.historial(hasta, 0)) else {
            return;
        };
        let filas = por_dia(lista.iter().map(|s| (s.fecha, fila_suceso(s))), hoy);
        self.ver(|v| global::<Historial>(v).set_sucesos(modelo(filas)));
    }

    /// `id` es el que lleva la fila: `<clase>|<movimiento>|<grupo>`.
    pub(super) fn confirmar_deshacer(self: &Rc<Self>, id: &str) {
        let Some((_, _, grupo)) = partes(id) else {
            return;
        };
        let grupo = grupo.to_string();
        let texto = if self.pantalla() == Pantalla::Pedidos {
            "Se anula este movimiento y la app vuelve a calcular el pedido, el inventario y la ganancia."
        } else {
            "Se anula y la app vuelve a calcular el inventario, la caja y la ganancia. Una compra se deshace completa."
        };
        self.preguntar(
            "¿Deshacer este movimiento?",
            texto,
            "Deshacer",
            true,
            move |app| {
                app.escribir("Movimiento deshecho", None, |t| t.deshacer(&grupo));
            },
        );
    }

    pub(super) fn corregir_movimiento(self: &Rc<Self>, id: &str) {
        let Some((clase, mov, _)) = partes(id) else {
            return;
        };
        let mov = mov.to_string();
        match clase {
            ClaseMovimiento::Dinero => {
                let Some(Some(m)) = self.leer(|t| t.movimiento_dinero(&mov)) else {
                    return;
                };
                let form = self.formulario(vec![vec![
                    Campo::dinero("importe", "Importe correcto")
                        .positivo()
                        .valor(m.importe.to_string()),
                ]]);
                self.abrir(
                    Dialogo::new("Corregir el importe", form, "Corregir", move |app, f| {
                        let Some(importe) = f.dinero("importe") else {
                            return Tras::Quedar;
                        };
                        if app.escribir("Importe corregido", None, |t| {
                            t.corregir_importe(&mov, importe)
                        }) {
                            Tras::Cerrar
                        } else {
                            Tras::Quedar
                        }
                    })
                    .texto(titulo_dinero(&m)),
                );
            }
            ClaseMovimiento::Stock => {
                let Some(Some(m)) = self.leer(|t| t.movimiento_stock(&mov)) else {
                    return;
                };
                let con_costo = matches!(m.tipo, TipoStock::Inicial | TipoStock::Compra);
                let mut fila = vec![
                    Campo::cantidad("cantidad", "Cantidad correcta", &m.unidad)
                        .positivo()
                        .valor(cantidad_campo(m.cantidad.saturating_abs())),
                ];
                if con_costo {
                    fila.push(
                        Campo::dinero("costo", "Costo total")
                            .obligatorio()
                            .valor(m.costo.to_string()),
                    );
                }
                let form = self.formulario(vec![fila]);
                let texto = format!("{}, {}.", titulo_stock(&m), m.articulo);
                // La unidad no basta: un material también se puede medir en unidades.
                let prenda = self
                    .leer(|t| t.articulo(&m.articulo_id))
                    .flatten()
                    .is_some_and(|a| a.tipo == TipoArticulo::Prenda);
                self.abrir(
                    Dialogo::new("Corregir la cantidad", form, "Corregir", move |app, f| {
                        let Some(cantidad) = f.cantidad("cantidad") else {
                            return Tras::Quedar;
                        };
                        if prenda && cantidad % 1000 != 0 {
                            f.error("cantidad", "Las prendas se cuentan enteras");
                            return Tras::Quedar;
                        }
                        let costo = f.dinero("costo").unwrap_or(m.costo);
                        if app.escribir("Cantidad corregida", None, |t| {
                            t.corregir_cantidad(&mov, cantidad, costo)
                        }) {
                            Tras::Cerrar
                        } else {
                            Tras::Quedar
                        }
                    })
                    .texto(texto),
                );
            }
        }
    }
}

fn partes(id: &str) -> Option<(ClaseMovimiento, &str, &str)> {
    let mut p = id.split('|');
    let clase = match p.next()? {
        "stock" => ClaseMovimiento::Stock,
        "dinero" => ClaseMovimiento::Dinero,
        _ => return None,
    };
    Some((clase, p.next()?, p.next()?))
}

fn con_nota(mut partes: Vec<String>, nota: &str) -> SharedString {
    if !nota.is_empty() {
        partes.push(nota.into());
    }
    partes.join(", ").into()
}

pub(super) fn fila_stock(m: &MovimientoStock, hoy: NaiveDate) -> FilaSuceso {
    let mut apoyo = vec![textos::dia_corto(m.fecha, hoy)];
    if m.costo > 0 {
        apoyo.push(format!("costo {}", nucleo::formato::pesos(m.costo)));
    }
    FilaSuceso {
        id: format!("stock|{}|{}", m.id, m.grupo_id).into(),
        titulo: titulo_stock(m).into(),
        apoyo: con_nota(apoyo, &m.nota),
        derecha: con_signo(m.cantidad, &m.unidad).into(),
        se_deshace: m.se_puede_deshacer,
        se_corrige: m.se_puede_corregir && corregible(m),
        ..FilaSuceso::default()
    }
}
/// Un ajuste guarda la diferencia con signo, no lo contado: corregirlo como cantidad dejaba
/// una existencia falsa. Se deshace y se vuelve a contar.
fn corregible(m: &MovimientoStock) -> bool {
    m.tipo != TipoStock::Ajuste
}
pub(super) fn fila_dinero(m: &MovimientoDinero, hoy: NaiveDate) -> FilaSuceso {
    FilaSuceso {
        id: format!("dinero|{}|{}", m.id, m.grupo_id).into(),
        titulo: titulo_dinero(m).into(),
        apoyo: con_nota(vec![textos::dia_corto(m.fecha, hoy)], &m.nota),
        derecha: importe_movimiento(m).into(),
        se_deshace: m.se_puede_deshacer,
        se_corrige: m.se_puede_corregir,
        ..FilaSuceso::default()
    }
}

/// Una acción completa en una fila: una compra mueve stock y dinero, pero es una sola cosa.
fn fila_suceso(s: &Suceso) -> FilaSuceso {
    let detalle = |m: &MovimientoStock| {
        format!(
            "{} {}",
            m.articulo,
            con_unidad(m.cantidad.saturating_abs(), &m.unidad)
        )
    };
    let (titulo, derecha, nota) = match (s.dinero.first(), s.stock.first()) {
        (Some(d), _) => (titulo_dinero(d), importe_movimiento(d), d.nota.as_str()),
        (None, Some(m)) if s.stock.len() == 1 => (
            titulo_stock(m),
            con_signo(m.cantidad, &m.unidad),
            m.nota.as_str(),
        ),
        // Producción: el título es el de la prenda que se hizo.
        (None, Some(m)) => (
            s.stock
                .iter()
                .find(|x| x.cantidad > 0)
                .map_or_else(|| titulo_stock(m), titulo_stock),
            String::new(),
            m.nota.as_str(),
        ),
        (None, None) => (String::new(), String::new(), ""),
    };
    let apoyo: Vec<String> = match s.stock.as_slice() {
        [m] if s.dinero.is_empty() => vec![m.articulo.clone()],
        varios => varios.iter().map(detalle).collect(),
    };
    // Corregir es de un movimiento; con varios, solo si hay uno que manda (la compra).
    let (id, corrige) = match (s.dinero.as_slice(), s.stock.as_slice()) {
        ([_], [m]) if m.tipo == TipoStock::Compra => (
            format!("stock|{}|{}", m.id, s.grupo_id),
            m.se_puede_corregir,
        ),
        ([d], _) => (
            format!("dinero|{}|{}", d.id, s.grupo_id),
            d.se_puede_corregir,
        ),
        ([], [m]) => (
            format!("stock|{}|{}", m.id, s.grupo_id),
            m.se_puede_corregir && corregible(m),
        ),
        _ => (format!("stock||{}", s.grupo_id), false),
    };
    FilaSuceso {
        id: id.into(),
        titulo: titulo.into(),
        apoyo: con_nota(apoyo, nota),
        derecha: derecha.into(),
        se_deshace: s.stock.iter().all(|m| m.se_puede_deshacer)
            && s.dinero.iter().all(|m| m.se_puede_deshacer),
        se_corrige: corrige,
        ..FilaSuceso::default()
    }
}

/// Intercala un encabezado cada vez que cambia el día. Las filas vienen ordenadas.
pub(super) fn por_dia(
    filas: impl Iterator<Item = (NaiveDate, FilaSuceso)>,
    hoy: NaiveDate,
) -> Vec<FilaSuceso> {
    let mut salida = Vec::new();
    let mut dia = None;
    for (fecha, fila) in filas {
        if dia != Some(fecha) {
            dia = Some(fecha);
            salida.push(FilaSuceso {
                tipo: 1,
                titulo: textos::dia_largo(fecha, hoy).into(),
                ..FilaSuceso::default()
            });
        }
        salida.push(fila);
    }
    salida
}
