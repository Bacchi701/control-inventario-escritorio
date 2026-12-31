//! Lista y ficha de pedidos, y todo lo que se hace desde ellas.

use std::rc::Rc;

use nucleo::calculo::{Confirmacion, Estado, MarcaAnticipo};
use nucleo::formato::pesos;
use nucleo::repos::{
    ConsumoReal, Destino, FiltroPedidos, MaterialPedido, Motivo, PedidoDetalle, PedidoResumen,
};
use slint::ComponentHandle;

use super::textos::{self, con_unidad, dinero, duracion};
use super::{App, Dialogo, Pantalla, Tras, clave, global, id_de, modelo, modelo_filas, posicion};
use crate::form::{Campo, cantidad_campo, fecha_campo};
use crate::interfaz::{DetallePedido, FilaLista, FilaSuceso, LineaDetalle, Pedidos, Principal};

impl App {
    pub(super) fn conectar_pedidos(self: &Rc<Self>, v: &Principal) {
        let p = v.global::<Pedidos>();
        p.on_elegir(self.al(|app, i| {
            let id = app
                .ventana
                .upgrade()
                .and_then(|v| id_de(&global::<Pedidos>(&v).get_lista(), i));
            *app.pedido.borrow_mut() = id;
            app.mostrar_pedido();
        }));
        let yo = Rc::downgrade(self);
        p.on_filtrar(move || {
            if let Some(app) = yo.upgrade() {
                app.refrescar_pedidos();
            }
        });
        p.on_accion(self.al(|app, a: slint::SharedString| app.accion_pedido(&a)));
        p.on_deshacer(self.al(|app, id: slint::SharedString| app.confirmar_deshacer(&id)));
        p.on_corregir(self.al(|app, id: slint::SharedString| app.corregir_movimiento(&id)));
    }

    pub(crate) fn refrescar_pedidos(self: &Rc<Self>) {
        // Lo que llega no le cambia la cuenta a un pedido a medio escribir.
        if !self.de_fondo.get() {
            self.refrescar_editor();
        }
        let Some(v) = self.ventana.upgrade() else {
            return;
        };
        let g = global::<Pedidos>(&v);
        let filtro = if g.get_filtro() == 0 {
            FiltroPedidos::Abiertos
        } else {
            FiltroPedidos::Cerrados
        };
        let buscar = g.get_buscar();
        let Some(lista) = self.leer(|t| t.pedidos(filtro, buscar.trim())) else {
            return;
        };
        let hoy = self.hoy();
        let filas: Vec<FilaLista> = lista.iter().map(|p| fila_pedido(p, hoy)).collect();
        let elegido = self.pedido.borrow().clone();
        g.set_elegido(posicion(&filas, elegido.as_deref()));
        g.set_lista(modelo_filas(filas));
        self.mostrar_pedido();
    }

    /// Va a Pedidos con esa ficha abierta, en la lista que corresponda.
    pub(crate) fn abrir_pedido(self: &Rc<Self>, id: &str) {
        if !self.dejar_editor() {
            return;
        }
        let Some(Some(d)) = self.leer(|t| t.detalle_pedido(id)) else {
            return;
        };
        *self.pedido.borrow_mut() = Some(id.into());
        self.ver(|v| {
            let g = global::<Pedidos>(v);
            g.set_buscar("".into());
            g.set_filtro(i32::from(matches!(
                d.resumen.estado,
                Estado::Entregado | Estado::Cancelado
            )));
        });
        self.ir(Pantalla::Pedidos);
    }

    fn detalle_actual(self: &Rc<Self>) -> Option<PedidoDetalle> {
        let id = self.pedido.borrow().clone()?;
        self.leer(|t| t.detalle_pedido(&id)).flatten()
    }

    fn mostrar_pedido(self: &Rc<Self>) {
        let d = self.detalle_actual();
        let hoy = self.hoy();
        self.ver(|v| {
            let g = global::<Pedidos>(v);
            g.set_hay_detalle(d.is_some());
            let Some(d) = d else { return };
            g.set_detalle(ficha(&d, hoy));
            g.set_items(modelo(d.items.iter().map(linea_item).collect()));
            g.set_materiales(modelo(
                d.materiales
                    .iter()
                    .map(|m| linea_material(m, d.resumen.estado))
                    .collect(),
            ));
            g.set_revisar(modelo(
                d.motivos.iter().map(|m| motivo(m, &d).into()).collect(),
            ));
            g.set_movimientos(modelo(movimientos(&d, hoy)));
        });
    }

    fn accion_pedido(self: &Rc<Self>, accion: &str) {
        if accion == "nuevo" {
            self.nuevo_pedido(None, None);
            return;
        }
        let Some(d) = self.detalle_actual() else {
            return;
        };
        let (principal, segunda) = acciones(&d);
        match accion {
            "principal" => self.hacer(&d, principal),
            "segunda" => self.hacer(&d, segunda),
            "pagar" => self.pagar(&d, d.resumen.marcas.saldo.max(0)),
            "devolver" => self.devolver(&d),
            "editar" => self.editar_pedido(&d),
            "volver" => {
                if let Some(e) = atras(&d) {
                    self.hacer(&d, Accion::Pasar(e));
                }
            }
            "cancelar" => self.hacer(&d, Accion::Pasar(Estado::Cancelado)),
            "consumir" => self.usar_mas(&d),
            "recuperar" => self.recuperar(&d),
            _ => {}
        }
    }

    fn hacer(self: &Rc<Self>, d: &PedidoDetalle, a: Accion) {
        let m = &d.resumen.marcas;
        match a {
            Accion::Nada => {}
            Accion::Anticipo => self.pagar(
                d,
                d.resumen.anticipo.saturating_sub(d.resumen.pagado).max(0),
            ),
            Accion::PagoTodo => self.pagar(d, m.saldo.max(0)),
            Accion::Pasar(e) => self.pasar(d, e),
        }
    }

    // ---------- Cambiar de estado ----------

    /// Pregunta lo que haga falta, todo en un solo diálogo, y pasa al estado nuevo.
    fn pasar(self: &Rc<Self>, d: &PedidoDetalle, destino: Estado) {
        let Some(Destino { confirmaciones, .. }) =
            d.destinos.iter().find(|x| x.estado == destino).cloned()
        else {
            self.avisar("El pedido ya cambió de estado. Mira cómo está ahora", None);
            return;
        };
        let id = d.resumen.id.clone();
        let clienta = &d.resumen.clienta;
        let mut texto = Vec::new();
        if confirmaciones.contains(&Confirmacion::SinAnticipo) {
            let falta = d.resumen.anticipo.saturating_sub(d.resumen.pagado);
            texto.push(format!(
                "{clienta} todavía no paga el anticipo: faltan {}.",
                pesos(falta)
            ));
        }
        if confirmaciones.contains(&Confirmacion::SinPagoCompleto) {
            texto.push(format!(
                "{clienta} todavía debe {}.",
                pesos(d.resumen.marcas.saldo)
            ));
        }
        if confirmaciones.contains(&Confirmacion::ConsumoSigueValido) {
            self.reactivar(d);
            return;
        }
        // Al empezar se pregunta siempre por lo usado si hay material previsto, aunque ya
        // haya anotado material extra.
        let previsto = if confirmaciones.contains(&Confirmacion::RegistrarConsumo)
            || destino == Estado::EnConfeccion && d.resumen.estado == Estado::Confirmado
        {
            self.leer(|t| t.consumo_previsto(&id)).unwrap_or_default()
        } else {
            Vec::new()
        };
        // Una prenda agregada con el trabajo empezado: su material nunca se anotó.
        let olvidado: Vec<(String, MaterialPedido)> =
            if matches!(destino, Estado::Listo | Estado::Entregado) && previsto.is_empty() {
                sin_anotar(d).map(|m| (clave(), m.clone())).collect()
            } else {
                Vec::new()
            };
        if destino == Estado::Cancelado {
            texto.push(texto_cancelar(d));
        }
        if destino < d.resumen.estado && d.resumen.estado == Estado::EnConfeccion {
            texto.push("Se anula lo que anotaste como usado y vuelve al inventario.".into());
        }
        if texto.is_empty() && previsto.is_empty() && olvidado.is_empty() {
            self.cambiar(&id, destino, &[], false);
            return;
        }
        let mut filas: Vec<Vec<Campo>> = Vec::new();
        if !previsto.is_empty() {
            texto.push("Anota lo que usaste de verdad; ya está puesto lo previsto. Deja en 0 lo que no usaste.".into());
            for (n, c) in previsto.iter().enumerate() {
                filas.push(vec![
                    Campo::cantidad(&format!("uso-{n}"), &c.nombre, &c.unidad)
                        .obligatorio()
                        .valor(cantidad_campo(c.cantidad)),
                ]);
            }
        }
        if !olvidado.is_empty() {
            texto.push(
                "Falta anotar este material. Escribe lo que usaste, o 0 si no lo usaste.".into(),
            );
            for (n, (_, m)) in olvidado.iter().enumerate() {
                filas.push(vec![
                    Campo::cantidad(&format!("falta-{n}"), &m.nombre, &m.unidad)
                        .obligatorio()
                        .valor(cantidad_campo(m.previsto)),
                ]);
            }
        }
        let (titulo, boton) = titulo_paso(destino, d.resumen.estado);
        let form = self.formulario(filas);
        let mut dialogo = Dialogo::new(titulo, form, boton, move |app, form| {
            let consumo: Vec<ConsumoReal> = previsto
                .iter()
                .enumerate()
                .filter_map(|(n, c)| {
                    let cantidad = form.cantidad(&format!("uso-{n}")).filter(|q| *q > 0)?;
                    Some(ConsumoReal {
                        item_id: c.item_id.clone(),
                        articulo_id: c.articulo_id.clone(),
                        cantidad,
                    })
                })
                .collect();
            let hoy = app.hoy();
            let extra: Vec<(&str, &MaterialPedido, i64)> = olvidado
                .iter()
                .enumerate()
                .filter_map(|(n, (clave, m))| {
                    let c = form.cantidad(&format!("falta-{n}")).filter(|q| *q > 0)?;
                    Some((clave.as_str(), m, c))
                })
                .collect();
            let bien = app.escribir(aviso_paso(destino), None, |t| {
                // Las claves son fijas en este diálogo: reintentar no descuenta dos veces.
                for (clave, m, c) in &extra {
                    t.agregar_consumo(clave, &id, &m.item_id, &m.articulo_id, *c, hoy)?;
                }
                // Al cancelar, ella vio lo consumido en el texto del diálogo.
                t.cambiar_estado(&id, destino, &consumo, destino == Estado::Cancelado, hoy)
            });
            if bien {
                app.seguir_pedido(destino);
                Tras::Cerrar
            } else {
                Tras::Quedar
            }
        })
        .texto(texto.join(" "));
        dialogo.peligro = destino == Estado::Cancelado;
        if dialogo.peligro {
            dialogo = dialogo.volver("Seguir con el pedido");
        }
        self.abrir(dialogo);
    }

    fn reactivar(self: &Rc<Self>, d: &PedidoDetalle) {
        let id = d.resumen.id.clone();
        let form = self.formulario(vec![vec![Campo::segmentos(
            "sigue",
            "¿Lo que ya habías cortado sirve para este pedido?",
            &["Sí, sirve", "No, empiezo de nuevo"],
            0,
        )]]);
        self.abrir(
            Dialogo::new("Reactivar el pedido", form, "Reactivar", move |app, f| {
                if app.cambiar(&id, Estado::Confirmado, &[], f.segmento("sigue") == 0) {
                    Tras::Cerrar
                } else {
                    Tras::Quedar
                }
            })
            .texto("Si empiezas de nuevo, el material que habías anotado vuelve al inventario."),
        );
    }

    fn cambiar(
        self: &Rc<Self>,
        id: &str,
        destino: Estado,
        consumo: &[ConsumoReal],
        conservar: bool,
    ) -> bool {
        let hoy = self.hoy();
        let bien = self.escribir(aviso_paso(destino), None, |t| {
            t.cambiar_estado(id, destino, consumo, conservar, hoy)
        });
        if bien {
            self.seguir_pedido(destino);
        }
        bien
    }
    /// Al cerrar o reabrir, el pedido pasa a la otra lista: se muestra esa, con él elegido.
    fn seguir_pedido(self: &Rc<Self>, estado: Estado) {
        let filtro = i32::from(matches!(estado, Estado::Entregado | Estado::Cancelado));
        self.ver(|v| {
            let g = global::<Pedidos>(v);
            if g.get_filtro() != filtro {
                g.set_buscar("".into());
                g.set_filtro(filtro);
            }
        });
        self.refrescar_pedidos();
    }

    // ---------- Dinero del pedido ----------

    pub(crate) fn pagar(self: &Rc<Self>, d: &PedidoDetalle, importe: i64) {
        let r = d.resumen.clone();
        let clave = clave();
        let form = self.formulario(vec![
            vec![
                Campo::dinero("importe", "Cuánto te pagó")
                    .positivo()
                    .valor(if importe > 0 {
                        importe.to_string()
                    } else {
                        String::new()
                    }),
                Campo::fecha("fecha", "Cuándo")
                    .obligatorio()
                    .valor(fecha_campo(self.hoy())),
            ],
            vec![Campo::casilla(
                "previo",
                "Lo recibí antes de usar la app",
                false,
            )],
            vec![Campo::nota("nota", "")],
        ]);
        let saldo = r.marcas.saldo;
        let clienta = r.clienta.clone();
        let texto = if saldo > 0 {
            format!("{} debe {}.", r.clienta, pesos(saldo))
        } else {
            format!("{} no debe nada.", r.clienta)
        };
        self.abrir(
            Dialogo::new("Registrar pago", form, "Registrar", move |app, f| {
                let (Some(importe), Some(fecha)) = (f.dinero("importe"), f.fecha("fecha")) else {
                    return Tras::Quedar;
                };
                let previo = f.marcada("previo");
                let bien = app.escribir("Pago registrado", Some(&clave), |t| {
                    t.pagar(&clave, &r.id, importe, fecha, previo)
                });
                if bien { Tras::Cerrar } else { Tras::Quedar }
            })
            .texto(texto)
            // Pagar de más se avisa mientras escribe; no se impide.
            .al_cambiar(move |_, f, id| {
                if id == "importe" {
                    let sobra = f
                        .dinero("importe")
                        .unwrap_or(0)
                        .saturating_sub(saldo.max(0));
                    f.rotular(
                        "nota",
                        &if sobra > 0 {
                            format!(
                                "Son {} más de lo que debe. Quedarán a favor de {clienta}.",
                                pesos(sobra)
                            )
                        } else {
                            String::new()
                        },
                    );
                }
            }),
        );
    }

    fn devolver(self: &Rc<Self>, d: &PedidoDetalle) {
        let r = d.resumen.clone();
        let clave = clave();
        let form = self.formulario(vec![vec![
            Campo::dinero("importe", "Cuánto le devuelves")
                .positivo()
                .valor(r.pagado.max(0).to_string()),
            Campo::fecha("fecha", "Cuándo")
                .obligatorio()
                .valor(fecha_campo(self.hoy())),
        ]]);
        let texto = format!(
            "{} te ha pagado {} por este pedido.",
            r.clienta,
            pesos(r.pagado)
        );
        self.abrir(
            Dialogo::new(
                "Devolver dinero",
                form,
                "Registrar devolución",
                move |app, f| {
                    let (Some(importe), Some(fecha)) = (f.dinero("importe"), f.fecha("fecha"))
                    else {
                        return Tras::Quedar;
                    };
                    if importe > r.pagado {
                        f.error("importe", "Es más de lo que te pagó");
                        return Tras::Quedar;
                    }
                    let bien = app.escribir("Devolución registrada", Some(&clave), |t| {
                        t.devolver(&clave, &r.id, importe, fecha)
                    });
                    if bien { Tras::Cerrar } else { Tras::Quedar }
                },
            )
            .texto(texto),
        );
    }

    // ---------- Material del pedido ----------

    fn usar_mas(self: &Rc<Self>, d: &PedidoDetalle) {
        let id = d.resumen.id.clone();
        let clave = clave();
        let items: Vec<(String, String)> = d
            .items
            .iter()
            .filter(|i| i.prenda_id.is_none())
            .map(|i| (i.id.clone(), i.descripcion.clone()))
            .collect();
        let nombres: Vec<&str> = items.iter().map(|i| i.1.as_str()).collect();
        let mut filas = Vec::new();
        if items.len() > 1 {
            filas.push(vec![Campo::segmentos(
                "item",
                "Para qué prenda",
                &nombres,
                0,
            )]);
        }
        filas.push(vec![
            Campo::buscador(
                "material",
                "Material",
                self.fuente_articulos(nucleo::repos::TipoArticulo::Material),
            )
            .obligatorio()
            .ancho(3.0),
            Campo::cantidad("cantidad", "Cuánto más usaste", "")
                .positivo()
                .ancho(2.0),
        ]);
        let form = self.formulario(filas);
        self.abrir(
            Dialogo::new("Usé más material", form, "Registrar", move |app, f| {
                let Some((item, _)) = items.get(if f.existe("item") {
                    f.segmento("item")
                } else {
                    0
                }) else {
                    return Tras::Quedar;
                };
                let (Some(articulo), Some(cantidad)) =
                    (f.id_elegido("material"), f.cantidad("cantidad"))
                else {
                    return Tras::Quedar;
                };
                let hoy = app.hoy();
                let bien = app.escribir("Material anotado", Some(&clave), |t| {
                    t.agregar_consumo(&clave, &id, item, &articulo, cantidad, hoy)
                });
                if bien { Tras::Cerrar } else { Tras::Quedar }
            })
            .al_cambiar(App::poner_unidad),
        );
    }

    /// Al elegir un material, el campo `cantidad` toma su unidad.
    pub(crate) fn poner_unidad(self: &Rc<Self>, f: &crate::form::Form, id: &str) {
        if id == "material"
            && let Some(a) = f
                .id_elegido(id)
                .and_then(|a| self.leer(|t| t.articulo(&a)).flatten())
        {
            f.unidad("cantidad", &a.unidad);
        }
    }

    fn recuperar(self: &Rc<Self>, d: &PedidoDetalle) {
        let id = d.resumen.id.clone();
        let usados = consumido_por_articulo(d);
        let claves: Vec<String> = usados.iter().map(|_| clave()).collect();
        let filas = usados
            .iter()
            .enumerate()
            .map(|(n, m)| vec![Campo::cantidad(&format!("rec-{n}"), &m.1, &m.2).pista("Nada")])
            .collect();
        let form = self.formulario(filas);
        self.abrir(
            Dialogo::new(
                "Recuperé material",
                form,
                "Devolver al inventario",
                move |app, f| {
                    let mut partes = Vec::new();
                    for (n, (articulo, _, unidad, usado)) in usados.iter().enumerate() {
                        let campo = format!("rec-{n}");
                        let Some(c) = f.cantidad(&campo).filter(|c| *c > 0) else {
                            continue;
                        };
                        if c > *usado {
                            f.error(
                                &campo,
                                &format!("Solo se usaron {}", con_unidad(*usado, unidad)),
                            );
                            return Tras::Quedar;
                        }
                        partes.push((claves[n].clone(), articulo.clone(), c));
                    }
                    if partes.is_empty() {
                        return Tras::Cerrar;
                    }
                    let hoy = app.hoy();
                    let bien = app.escribir("El material volvió al inventario", None, |t| {
                        partes.iter().try_for_each(|(clave, articulo, c)| {
                            t.recuperar(clave, &id, articulo, *c, hoy)
                        })
                    });
                    if bien { Tras::Cerrar } else { Tras::Quedar }
                },
            )
            .texto("Anota lo que todavía sirve. Deja vacío lo que se perdió."),
        );
    }
}

/// Lo usado menos lo ya recuperado: (artículo, nombre, unidad, cantidad).
fn consumido_por_articulo(d: &PedidoDetalle) -> Vec<(String, String, String, i64)> {
    let mut lista: Vec<(String, String, String, i64)> = Vec::new();
    for m in &d.movimientos_stock {
        // El consumo es negativo y lo recuperado, positivo.
        match lista.iter_mut().find(|x| x.0 == m.articulo_id) {
            Some(x) => x.3 = x.3.saturating_sub(m.cantidad),
            None => lista.push((
                m.articulo_id.clone(),
                m.articulo.clone(),
                m.unidad.clone(),
                m.cantidad.saturating_neg(),
            )),
        }
    }
    lista.retain(|x| x.3 > 0);
    lista
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Accion {
    Nada,
    Anticipo,
    PagoTodo,
    Pasar(Estado),
}

/// La acción principal y la segunda, según el estado y lo que falte por pagar.
fn acciones(d: &PedidoDetalle) -> (Accion, Accion) {
    let r = &d.resumen;
    let debe = r.marcas.saldo > 0;
    let solo_hechas = !d.items.is_empty() && d.items.iter().all(|i| i.prenda_id.is_some());
    let seguir = Accion::Pasar(if solo_hechas {
        Estado::Listo
    } else {
        Estado::EnConfeccion
    });
    match r.estado {
        Estado::Presupuesto => (Accion::Pasar(Estado::Confirmado), Accion::Nada),
        Estado::Confirmado if r.marcas.anticipo == MarcaAnticipo::Pendiente => {
            (Accion::Anticipo, seguir)
        }
        Estado::Confirmado => (seguir, Accion::Nada),
        Estado::EnConfeccion => (Accion::Pasar(Estado::Listo), Accion::Nada),
        Estado::Listo if debe => (Accion::PagoTodo, Accion::Pasar(Estado::Entregado)),
        Estado::Listo => (Accion::Pasar(Estado::Entregado), Accion::Nada),
        Estado::Entregado if debe => (Accion::PagoTodo, Accion::Nada),
        Estado::Entregado => (Accion::Nada, Accion::Nada),
        Estado::Cancelado => (Accion::Pasar(Estado::Confirmado), Accion::Nada),
    }
}
fn nombre_accion(a: Accion, desde: Estado) -> &'static str {
    match a {
        Accion::Nada => "",
        Accion::Anticipo => "Recibí el anticipo",
        Accion::PagoTodo => "Pagó todo",
        Accion::Pasar(Estado::Confirmado) if desde == Estado::Cancelado => "Reactivar pedido",
        Accion::Pasar(Estado::Confirmado) => "Confirmar pedido",
        Accion::Pasar(Estado::EnConfeccion) => "Empezar a confeccionar",
        Accion::Pasar(Estado::Listo) => "Está lista",
        Accion::Pasar(Estado::Entregado) => "Entregar",
        Accion::Pasar(_) => "",
    }
}
fn atras(d: &PedidoDetalle) -> Option<Estado> {
    let e = d.resumen.estado;
    if e == Estado::Cancelado {
        return None;
    }
    d.destinos.iter().map(|x| x.estado).filter(|x| *x < e).max()
}
fn titulo_paso(destino: Estado, desde: Estado) -> (&'static str, &'static str) {
    match destino {
        Estado::Cancelado => ("¿Cancelar el pedido?", "Cancelar pedido"),
        _ if destino < desde => ("Volver un paso atrás", "Volver atrás"),
        Estado::EnConfeccion => ("Empezar a confeccionar", "Empezar"),
        Estado::Listo => ("La prenda está lista", "Está lista"),
        Estado::Entregado => ("Entregar el pedido", "Entregar"),
        _ => ("Confirmar el pedido", "Confirmar"),
    }
}
fn aviso_paso(destino: Estado) -> &'static str {
    match destino {
        Estado::Presupuesto => "El pedido volvió a ser un presupuesto",
        Estado::Confirmado => "Pedido confirmado",
        Estado::EnConfeccion => "Pedido en confección",
        Estado::Listo => "Pedido listo para entregar",
        Estado::Entregado => "Pedido entregado",
        Estado::Cancelado => "Pedido cancelado",
    }
}
fn texto_cancelar(d: &PedidoDetalle) -> String {
    let mut t = String::from("Se libera el material que estaba reservado.");
    if d.tiene_consumo {
        t.push_str(&format!(
            " Lo que ya cortaste, {}, cuenta como costo; después puedes anotar lo que recuperes.",
            pesos(d.costo_materiales)
        ));
    }
    if d.resumen.pagado > 0 {
        t.push_str(&format!(
            " Los {} que te pagó quedan contigo, salvo que registres una devolución.",
            pesos(d.resumen.pagado)
        ));
    }
    t
}

pub(crate) fn fila_pedido(p: &PedidoResumen, hoy: chrono::NaiveDate) -> FilaLista {
    let saldo = p.marcas.saldo;
    FilaLista {
        id: p.id.as_str().into(),
        titulo: p.clienta.as_str().into(),
        // A la derecha, lo que falta cobrar; si no falta nada, el precio.
        derecha: if saldo > 0 {
            pesos(saldo)
        } else {
            pesos(p.total)
        }
        .into(),
        apoyo: textos::apoyo_pedido(p, hoy).into(),
        aviso: textos::aviso_pedido(p).into(),
        paso: textos::paso(p.estado),
        descripcion_paso: textos::descripcion_paso(p.estado).into(),
    }
}

fn ficha(d: &PedidoDetalle, hoy: chrono::NaiveDate) -> DetallePedido {
    let r = &d.resumen;
    let m = &r.marcas;
    let (principal, segunda) = acciones(d);
    let cerrado = matches!(r.estado, Estado::Entregado | Estado::Cancelado);
    let resumen = match (r.estado, r.fecha_cierre, r.entrega) {
        (Estado::Entregado, Some(f), _) => {
            format!("Entregado el {}", textos::dia_largo(f, hoy).to_lowercase())
        }
        (Estado::Cancelado, Some(f), _) => {
            format!("Cancelado el {}", textos::dia_largo(f, hoy).to_lowercase())
        }
        (_, _, Some(f)) => {
            let cerca = nucleo::formato::fecha_cercana(f, hoy);
            let dia = textos::dia_largo(f, hoy).to_lowercase();
            if f < hoy && r.estado != Estado::Listo {
                format!("Entrega: {dia}, {cerca}")
            } else {
                format!("Entrega: {dia}")
            }
        }
        _ => "Sin fecha de entrega".into(),
    };
    let falta = r.anticipo.saturating_sub(r.pagado);
    DetallePedido {
        id: r.id.as_str().into(),
        clienta: r.clienta.as_str().into(),
        resumen: resumen.into(),
        estado: textos::estado(r.estado).into(),
        paso: textos::paso(r.estado),
        cancelado: r.estado == Estado::Cancelado,
        descripcion_paso: textos::descripcion_paso(r.estado).into(),
        saldo: pesos(m.saldo.saturating_abs()).into(),
        saldo_etiqueta: if m.saldo > 0 {
            "por cobrar"
        } else if m.saldo < 0 {
            "a su favor"
        } else {
            "nada por cobrar"
        }
        .into(),
        total: pesos(r.total).into(),
        pagado: pesos(r.pagado).into(),
        anticipo: pesos(r.anticipo).into(),
        marca_anticipo: match m.anticipo {
            MarcaAnticipo::Pendiente => 0,
            MarcaAnticipo::Recibido => 1,
            MarcaAnticipo::NoCorresponde => 2,
        },
        marca_pago: i32::from(m.pago_completo),
        marca_lista: i32::from(m.prenda_lista),
        texto_anticipo: match m.anticipo {
            MarcaAnticipo::Pendiente => format!("Falta el anticipo, {}", pesos(falta)),
            MarcaAnticipo::Recibido => "Anticipo recibido".into(),
            MarcaAnticipo::NoCorresponde => "Sin anticipo".into(),
        }
        .into(),
        notas: d.notas.as_str().into(),
        accion_principal: nombre_accion(principal, r.estado).into(),
        segunda_accion: nombre_accion(segunda, r.estado).into(),
        puede_pagar: r.estado != Estado::Cancelado,
        puede_volver: atras(d).is_some(),
        puede_cancelar: !cerrado,
        puede_devolver: r.pagado > 0,
        puede_consumir: matches!(
            r.estado,
            Estado::EnConfeccion | Estado::Listo | Estado::Entregado
        ) && d.items.iter().any(|i| i.prenda_id.is_none()),
        puede_recuperar: matches!(
            r.estado,
            Estado::EnConfeccion | Estado::Listo | Estado::Cancelado
        ) && !consumido_por_articulo(d).is_empty(),
    }
}

fn linea_item(i: &nucleo::repos::DetalleItem) -> LineaDetalle {
    let mut apoyo = format!("{} × {}", i.cantidad, pesos(i.precio_unitario));
    if i.prenda_id.is_some() {
        apoyo.push_str(", ya hecha");
    } else if i.minutos > 0 {
        apoyo.push_str(&format!(
            ", {} de trabajo",
            duracion(i.minutos.saturating_mul(i.cantidad))
        ));
    }
    let falta = i
        .prenda_disponible
        .is_some_and(|q| q < i.cantidad.saturating_mul(1000));
    LineaDetalle {
        titulo: i.descripcion.as_str().into(),
        apoyo: apoyo.into(),
        derecha: pesos(i.cantidad.saturating_mul(i.precio_unitario)).into(),
        aviso: if falta {
            "No hay suficientes en el inventario"
        } else {
            ""
        }
        .into(),
    }
}
/// Material previsto del que no se anotó nada, cuando el trabajo ya empezó.
fn sin_anotar(d: &PedidoDetalle) -> impl Iterator<Item = &MaterialPedido> {
    let empezado = matches!(
        d.resumen.estado,
        Estado::EnConfeccion | Estado::Listo | Estado::Entregado
    );
    d.materiales
        .iter()
        .filter(move |m| empezado && m.previsto > 0 && m.consumido == 0 && !m.aporta_clienta)
}

fn linea_material(m: &MaterialPedido, estado: Estado) -> LineaDetalle {
    let apoyo = if m.aporta_clienta {
        "Lo trae ella".into()
    } else if m.consumido > 0 {
        format!(
            "Previsto {}, usado {}",
            con_unidad(m.previsto, &m.unidad),
            con_unidad(m.consumido, &m.unidad)
        )
    } else {
        textos::disponible(m.disponible, &m.unidad)
    };
    let falta = m.faltante > 0
        && !m.aporta_clienta
        && matches!(estado, Estado::Presupuesto | Estado::Confirmado);
    LineaDetalle {
        titulo: m.nombre.as_str().into(),
        apoyo: apoyo.into(),
        derecha: con_unidad(
            if m.consumido > 0 {
                m.consumido
            } else {
                m.previsto
            },
            &m.unidad,
        )
        .into(),
        aviso: if falta {
            format!("Faltan {}", con_unidad(m.faltante, &m.unidad))
        } else if !m.aporta_clienta
            && m.previsto > 0
            && m.consumido == 0
            && matches!(
                estado,
                Estado::EnConfeccion | Estado::Listo | Estado::Entregado
            )
        {
            "Sin anotar lo usado".into()
        } else {
            String::new()
        }
        .into(),
    }
}

fn movimientos(d: &PedidoDetalle, hoy: chrono::NaiveDate) -> Vec<FilaSuceso> {
    let mut filas: Vec<(chrono::NaiveDate, i64, FilaSuceso)> = d
        .pagos
        .iter()
        .map(|p| {
            // En su propia ficha, el nombre de la clienta sobra.
            let sin = nucleo::repos::MovimientoDinero {
                clienta: None,
                ..p.clone()
            };
            (
                p.fecha,
                p.creado_en,
                super::historial::fila_dinero(&sin, hoy),
            )
        })
        .chain(d.movimientos_stock.iter().map(|s| {
            let mut f = super::historial::fila_stock(s, hoy);
            f.titulo = textos::stock_de_pedido(s).into();
            (s.fecha, s.creado_en, f)
        }))
        .collect();
    filas.sort_by_key(|f| std::cmp::Reverse((f.0, f.1)));
    filas.into_iter().map(|f| f.2).collect()
}

/// Por qué hay que revisar el pedido y qué puede hacer ella.
fn motivo(m: &Motivo, d: &PedidoDetalle) -> String {
    match m {
        Motivo::ConsumoSobra { .. } => format!(
            "El pedido está {} pero tiene material anotado como usado. Si fue un error, deshazlo más abajo; si no, avanza el pedido.",
            textos::estado(d.resumen.estado).to_lowercase()
        ),
        Motivo::FaltaConsumo { .. } => {
            "No anotaste qué material usaste, así que la ganancia sale más alta de lo real. Usa «Usé más material» para anotarlo.".into()
        }
        Motivo::Conflicto { movimientos } => {
            let cifras: Vec<String> = movimientos
                .iter()
                .map(|x| {
                    let v: Vec<String> = x
                        .versiones
                        .iter()
                        .map(|v| match x.clase {
                            nucleo::repos::ClaseMovimiento::Dinero => dinero(v.cifra),
                            nucleo::repos::ClaseMovimiento::Stock => con_unidad(v.cifra.saturating_abs(), ""),
                        })
                        .collect();
                    textos::enumerar(&v)
                })
                .collect();
            format!(
                "El celular y el computador anotaron cifras distintas para lo mismo: {}. Quedó la primera; corrígela más abajo si no es la correcta.",
                cifras.join("; ")
            )
        }
        Motivo::ConsumoDeQuitado { .. } => {
            "Quitaste una prenda o un material que ya habías usado. Si no se usó, deshaz ese movimiento más abajo.".into()
        }
    }
}
