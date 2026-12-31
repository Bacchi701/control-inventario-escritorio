//! Lo que hay que hacer hoy: entregas, anticipos, cobros y compras.

use std::rc::Rc;

use nucleo::calculo::{Estado, MarcaAnticipo};
use nucleo::repos::{ClientaResumen, FiltroPedidos, PedidoResumen, TipoArticulo};
use slint::{ComponentHandle, SharedString};

use super::pedidos::fila_pedido;
use super::textos::{self, con_unidad};
use super::{App, Dialogo, Pantalla, Tras, global, modelo, modelo_filas};
use crate::form::{Campo, Fuente, Hallazgo};
use crate::interfaz::{FilaLista, Hoy, Principal, SeccionHoy};

/// Filas por sección. El resto se ve en su pantalla.
const TOPE: usize = 8;

/// Los pedidos abiertos repartidos en secciones. Cada pedido sale una sola vez, en la
/// primera que le corresponda.
#[derive(Debug, Default, PartialEq)]
struct Reparto<'a> {
    revisar: Vec<&'a PedidoResumen>,
    entregar: Vec<&'a PedidoResumen>,
    cobrar: Vec<&'a PedidoResumen>,
    anticipos: Vec<&'a PedidoResumen>,
}

fn repartir(pedidos: &[PedidoResumen], hoy: chrono::NaiveDate, dias_aviso: i64) -> Reparto<'_> {
    let mut r = Reparto::default();
    for p in pedidos {
        let pronto = p
            .entrega
            .is_some_and(|f| (f - hoy).num_days() <= dias_aviso);
        if p.revisar {
            r.revisar.push(p);
        } else if p.estado == Estado::Presupuesto {
            // Todavía no es un compromiso.
        } else if pronto {
            r.entregar.push(p);
        } else if p.estado == Estado::Listo {
            r.cobrar.push(p);
        } else if p.marcas.anticipo == MarcaAnticipo::Pendiente {
            r.anticipos.push(p);
        }
    }
    r
}

impl App {
    pub(super) fn conectar_hoy(self: &Rc<Self>, v: &Principal) {
        let h = v.global::<Hoy>();
        let yo = Rc::downgrade(self);
        h.on_abrir(move |clase, id| {
            let Some(app) = yo.upgrade() else { return };
            match clase.as_str() {
                "articulo" => app.abrir_articulo(&id),
                "pedidos" => app.ir(Pantalla::Pedidos),
                _ => app.abrir_pedido(&id),
            }
        });
        h.on_accion(self.al(|app, a: SharedString| match a.as_str() {
            "pedido" => app.nuevo_pedido(None, None),
            "pago" => app.elegir_pedido_y_pagar(),
            "compra" => app.comprar(None),
            "gasto" => app.registrar_gasto(),
            "material" => {
                app.ver(|v| global::<crate::interfaz::Inventario>(v).set_tipo(0));
                app.ir(Pantalla::Inventario);
                app.nuevo_articulo();
            }
            _ => {}
        }));
    }

    pub(super) fn refrescar_hoy(self: &Rc<Self>) {
        let hoy = self.hoy();
        let Some((pedidos, por_cobrar, faltantes, ajustes, nada)) = self.leer(|t| {
            let pedidos = t.pedidos(FiltroPedidos::Abiertos, "")?;
            // Entregado no es cobrado.
            let mut por_cobrar = t.pedidos(FiltroPedidos::Cerrados, "")?;
            por_cobrar.retain(|p| p.estado == Estado::Entregado && p.marcas.saldo > 0);
            let nada = pedidos.is_empty()
                && t.articulos(None, true, "")?.is_empty()
                && t.historial(1, 0)?.is_empty()
                && t.clientas("")?.is_empty();
            Ok((pedidos, por_cobrar, t.falta_comprar()?, t.ajustes()?, nada))
        }) else {
            return;
        };
        let r = repartir(&pedidos, hoy, ajustes.dias_aviso);
        let mut secciones = Vec::new();
        for (titulo, lista) in [
            ("Revisar", r.revisar),
            ("Por entregar", r.entregar),
            ("Listos, falta que los retiren", r.cobrar),
            ("Anticipos que faltan", r.anticipos),
            ("Entregados, falta cobrar", por_cobrar.iter().collect()),
        ] {
            let filas: Vec<FilaLista> = lista
                .iter()
                .take(TOPE)
                .map(|p| fila_pedido(p, hoy))
                .collect();
            agregar(&mut secciones, titulo, "pedido", filas, lista.len());
        }
        let total = faltantes.len();
        let filas: Vec<FilaLista> = faltantes
            .iter()
            .take(TOPE)
            .map(|f| {
                let bajo_cero = f.disponible < 0;
                FilaLista {
                    id: f.articulo_id.as_str().into(),
                    titulo: f.nombre.as_str().into(),
                    // Con dos puntos y sin verbo no hay plural que concordar.
                    derecha: format!("Falta: {}", con_unidad(f.falta, &f.unidad)).into(),
                    apoyo: if bajo_cero && !f.clientas.is_empty() {
                        format!("Para {}", textos::enumerar(&f.clientas))
                    } else {
                        format!(
                            "{}, avisar bajo {}",
                            textos::disponible(f.disponible, &f.unidad),
                            con_unidad(f.minimo, &f.unidad)
                        )
                    }
                    .into(),
                    ..FilaLista::default()
                }
            })
            .collect();
        agregar(&mut secciones, "Falta comprar", "articulo", filas, total);
        self.ver(|v| {
            let h = global::<Hoy>(v);
            h.set_fecha(textos::dia_largo(hoy, hoy).into());
            h.set_primera_vez(nada);
            h.set_secciones(modelo(secciones));
        });
    }

    /// Desde Hoy: primero el pedido, después el pago con su importe ya puesto.
    fn elegir_pedido_y_pagar(self: &Rc<Self>) {
        let yo = Rc::downgrade(self);
        let hoy = self.hoy();
        let fuente: Fuente = Rc::new(move |texto| {
            let Some(app) = yo.upgrade() else {
                return Vec::new();
            };
            app.leer(|t| {
                let mut lista = t.pedidos(FiltroPedidos::Abiertos, texto)?;
                // Lo entregado con saldo también se cobra.
                lista.extend(
                    t.pedidos(FiltroPedidos::Cerrados, texto)?
                        .into_iter()
                        .filter(|p| p.estado == Estado::Entregado),
                );
                Ok(lista)
            })
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.marcas.saldo > 0)
            .take(6)
            .map(|p| Hallazgo {
                detalle: format!(
                    "{}, debe {}",
                    textos::apoyo_pedido(&p, hoy),
                    textos::dinero(p.marcas.saldo)
                ),
                id: p.id,
                texto: p.clienta,
            })
            .collect()
        });
        let form = self.formulario(vec![vec![
            Campo::buscador("pedido", "Clienta o prenda", fuente).obligatorio(),
        ]]);
        self.abrir(
            Dialogo::new("¿Quién te pagó?", form, "Seguir", |app, f| {
                if let Some(id) = f.id_elegido("pedido")
                    && let Some(Some(d)) = app.leer(|t| t.detalle_pedido(&id))
                {
                    app.pagar(&d, d.resumen.marcas.saldo.max(0));
                }
                Tras::Quedar
            })
            // Al elegir ya no hay nada más que decidir aquí.
            .al_cambiar(|app, f, _| {
                if f.id_elegido("pedido").is_some() {
                    app.aceptar();
                }
            }),
        );
    }

    /// Compra de un material. Sin artículo, se elige en el mismo diálogo.
    pub(super) fn comprar(self: &Rc<Self>, articulo: Option<&str>) {
        self.dialogo_compra(articulo, TipoArticulo::Material);
    }
}

fn agregar(
    secciones: &mut Vec<SeccionHoy>,
    titulo: &str,
    clase: &str,
    mut filas: Vec<FilaLista>,
    total: usize,
) {
    if filas.is_empty() {
        return;
    }
    let titulo = if total > filas.len() {
        format!("{titulo}, {} de {total}", filas.len())
    } else {
        titulo.to_string()
    };
    for f in &mut filas {
        f.paso = -1;
    }
    secciones.push(SeccionHoy {
        titulo: titulo.into(),
        clase: clase.into(),
        filas: modelo_filas(filas),
    });
}

/// Pedidos abiertos y deuda de una clienta: `2 pedidos abiertos`.
pub(super) fn apoyo_clienta(c: &ClientaResumen) -> String {
    if c.pedidos_abiertos == 0 {
        "Sin pedidos abiertos".into()
    } else {
        textos::plural(c.pedidos_abiertos, "pedido abierto", "pedidos abiertos")
    }
}
