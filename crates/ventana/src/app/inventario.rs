//! Materiales, prendas ya hechas y modelos.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use nucleo::calculo::CantidadArticulo;
use nucleo::formato::pesos;
use nucleo::repos::{
    ArticuloEditable, ArticuloResumen, MaterialModeloEditable, Modelo, ModeloEditable, TipoArticulo,
};
use slint::{ComponentHandle, SharedString};

use super::mezcla::campo;
use super::textos::{self, con_unidad, duracion, nombre_unidad};
use super::{App, Dialogo, Pantalla, Tras, clave, global, id_de, modelo, modelo_filas, posicion};
use crate::form::{Campo, Form, cantidad_campo, fecha_campo};
use crate::interfaz::{Cifra, Ficha, FilaLista, FilaSuceso, Inventario, Principal};

const UNIDADES: [(&str, &str); 7] = [
    ("m", "Metros"),
    ("cm", "Centímetros"),
    ("unidad", "Unidades"),
    ("rollo", "Rollos"),
    ("cono", "Conos"),
    ("kg", "Kilos"),
    ("g", "Gramos"),
];

/// Pestaña de la pantalla.
#[derive(Clone, Copy, PartialEq)]
enum Vista {
    Materiales,
    Prendas,
    Modelos,
}

fn cifra(etiqueta: &str, valor: String, alerta: bool) -> Cifra {
    Cifra {
        etiqueta: etiqueta.into(),
        valor: valor.into(),
        alerta,
    }
}

impl App {
    pub(super) fn conectar_inventario(self: &Rc<Self>, v: &Principal) {
        let g = v.global::<Inventario>();
        g.on_elegir(self.al(|app, i| {
            let id = app
                .ventana
                .upgrade()
                .and_then(|v| id_de(&global::<Inventario>(&v).get_lista(), i));
            *app.articulo.borrow_mut() = id;
            app.mostrar_articulo();
        }));
        let yo = Rc::downgrade(self);
        g.on_filtrar(move || {
            if let Some(app) = yo.upgrade() {
                app.refrescar_inventario();
            }
        });
        g.on_accion(self.al(|app, a: SharedString| app.accion_inventario(&a)));
        g.on_deshacer(self.al(|app, id: SharedString| app.confirmar_deshacer(&id)));
        g.on_corregir(self.al(|app, id: SharedString| app.corregir_movimiento(&id)));
    }

    fn vista_inventario(&self) -> Vista {
        match self
            .ventana
            .upgrade()
            .map_or(0, |v| global::<Inventario>(&v).get_tipo())
        {
            1 => Vista::Prendas,
            2 => Vista::Modelos,
            _ => Vista::Materiales,
        }
    }

    pub(super) fn refrescar_inventario(self: &Rc<Self>) {
        let Some(v) = self.ventana.upgrade() else {
            return;
        };
        let g = global::<Inventario>(&v);
        let buscar = g.get_buscar();
        let buscar = buscar.trim();
        let filas: Vec<FilaLista> = match self.vista_inventario() {
            Vista::Modelos => {
                // Lo archivado solo aparece si se lo busca por su nombre.
                let Some(lista) = self.leer(|t| t.modelos(!buscar.is_empty())) else {
                    return;
                };
                let busca = textos::sin_tildes(buscar);
                lista
                    .iter()
                    .filter(|m| textos::sin_tildes(&m.nombre).contains(&busca))
                    .map(fila_modelo)
                    .collect()
            }
            vista => {
                let tipo = if vista == Vista::Prendas {
                    TipoArticulo::Prenda
                } else {
                    TipoArticulo::Material
                };
                let Some(lista) =
                    self.leer(|t| t.articulos(Some(tipo), !buscar.is_empty(), buscar))
                else {
                    return;
                };
                lista.iter().map(fila_articulo).collect()
            }
        };
        let elegido = self.articulo.borrow().clone();
        g.set_elegido(posicion(&filas, elegido.as_deref()));
        g.set_lista(modelo_filas(filas));
        self.mostrar_articulo();
    }

    pub(super) fn abrir_articulo(self: &Rc<Self>, id: &str) {
        let Some(Some(a)) = self.leer(|t| t.articulo(id)) else {
            return;
        };
        *self.articulo.borrow_mut() = Some(id.into());
        self.ver(|v| {
            let g = global::<Inventario>(v);
            g.set_buscar("".into());
            g.set_tipo(i32::from(a.tipo == TipoArticulo::Prenda));
        });
        self.ir(Pantalla::Inventario);
    }

    fn mostrar_articulo(self: &Rc<Self>) {
        let id = self.articulo.borrow().clone();
        let hoy = self.hoy();
        let vista = self.vista_inventario();
        let datos: Option<(Ficha, Vec<Cifra>, Vec<FilaSuceso>)> = id.and_then(|id| match vista {
            Vista::Modelos => {
                let m = self.leer(|t| t.modelo(&id)).flatten()?;
                self.ficha_modelo(&m)
            }
            _ => {
                let a = self.leer(|t| t.articulo(&id)).flatten()?;
                // Cambió de pestaña: la ficha de la otra no se muestra.
                if (a.tipo == TipoArticulo::Prenda) != (vista == Vista::Prendas) {
                    return None;
                }
                let (costo, movimientos) =
                    self.leer(|t| Ok((t.costo_de(&id, 1000)?, t.movimientos_articulo(&id)?)))?;
                let filas = movimientos
                    .iter()
                    .map(|m| super::historial::fila_stock(m, hoy))
                    .collect();
                Some((ficha_articulo(&a), cifras_articulo(&a, costo), filas))
            }
        });
        self.ver(|v| {
            let g = global::<Inventario>(v);
            g.set_hay_detalle(datos.is_some());
            if let Some((ficha, cifras, movimientos)) = datos {
                g.set_ficha(ficha);
                g.set_cifras(modelo(cifras));
                g.set_movimientos(modelo(movimientos));
            }
        });
    }

    fn ficha_modelo(self: &Rc<Self>, m: &Modelo) -> Option<(Ficha, Vec<Cifra>, Vec<FilaSuceso>)> {
        let lineas: Vec<CantidadArticulo> = m
            .materiales
            .iter()
            .map(|x| CantidadArticulo {
                articulo_id: x.articulo_id.clone(),
                cantidad: x.cantidad,
            })
            .collect();
        let (costo, a) = self.leer(|t| Ok((t.costo_materiales(&lineas)?, t.ajustes()?)))?;
        let sugerido = nucleo::calculo::precio_sugerido(costo, m.minutos, a.valor_hora, a.margen);
        let ficha = Ficha {
            titulo: m.nombre.as_str().into(),
            resumen: "Modelo para repetir".into(),
            destacado: if m.precio > 0 {
                pesos(m.precio)
            } else {
                String::new()
            }
            .into(),
            destacado_etiqueta: "precio habitual".into(),
            archivada: m.archivado,
            ..Ficha::default()
        };
        let mut cifras = vec![cifra("Materiales, a precio de hoy", pesos(costo), false)];
        if m.minutos > 0 {
            cifras.push(cifra("Tiempo", duracion(m.minutos), false));
        }
        if sugerido > 0 {
            cifras.push(cifra(
                "Precio sugerido",
                pesos(sugerido),
                m.precio > 0 && m.precio < sugerido,
            ));
        }
        let filas = m
            .materiales
            .iter()
            .map(|x| FilaSuceso {
                id: x.id.as_str().into(),
                titulo: x.nombre.as_str().into(),
                apoyo: format!("Por cada prenda, en {}", nombre_unidad(&x.unidad)).into(),
                derecha: con_unidad(x.cantidad, &x.unidad).into(),
                ..FilaSuceso::default()
            })
            .collect();
        Some((ficha, cifras, filas))
    }

    fn accion_inventario(self: &Rc<Self>, accion: &str) {
        if accion == "nuevo" {
            self.nuevo_articulo();
            return;
        }
        let Some(id) = self.articulo.borrow().clone() else {
            return;
        };
        if self.vista_inventario() == Vista::Modelos {
            match accion {
                "editar" => {
                    if let Some(Some(m)) = self.leer(|t| t.modelo(&id)) {
                        self.editar_modelo(Some(&m));
                    }
                }
                "pedido" => self.nuevo_pedido(None, Some(&id)),
                _ => {}
            }
            return;
        }
        let Some(Some(a)) = self.leer(|t| t.articulo(&id)) else {
            return;
        };
        match accion {
            "editar" => self.editar_articulo(&a),
            "comprar" => self.dialogo_compra(Some(&id), a.tipo),
            "contar" => self.contar(&a),
            "merma" => self.merma(&a),
            "vender" => self.vender(&a),
            "producir" => self.producir(&a),
            _ => {}
        }
    }

    // ---------- Artículos ----------

    pub(super) fn nuevo_articulo(self: &Rc<Self>) {
        match self.vista_inventario() {
            Vista::Modelos => self.editar_modelo(None),
            vista => self.crear_articulo(if vista == Vista::Prendas {
                TipoArticulo::Prenda
            } else {
                TipoArticulo::Material
            }),
        }
    }

    fn crear_articulo(self: &Rc<Self>, tipo: TipoArticulo) {
        let (id, clave_inicial) = (clave(), clave());
        let prenda = tipo == TipoArticulo::Prenda;
        let mut filas = vec![vec![Campo::texto("nombre", "Nombre").obligatorio().pista(
            if prenda {
                "Vestido de lino talla M"
            } else {
                "Lino crudo"
            },
        )]];
        if prenda {
            filas.push(vec![Campo::dinero("precio", "Precio de venta")]);
        } else {
            filas.push(vec![Campo::segmentos(
                "unidad",
                "Se mide en",
                &UNIDADES.map(|u| u.1),
                0,
            )]);
        }
        let unidad = if prenda { "unidad" } else { "m" };
        filas.push(vec![
            Campo::cantidad("hay", "Cuánto tienes ahora", unidad).pista("Nada todavía"),
            Campo::dinero(
                "costo",
                if prenda {
                    "Cuánto te costó hacerlas, en total"
                } else {
                    "Cuánto pagaste por eso, en total"
                },
            ),
        ]);
        filas.push(vec![
            Campo::cantidad("minimo", "Avisar cuando queden menos de", unidad).pista("No avisar"),
        ]);
        filas.push(vec![Campo::nota(
            "",
            "Lo que ya tienes no cuenta como gasto de este mes.",
        )]);
        let form = self.formulario(filas);
        self.abrir(
            Dialogo::new(
                if prenda {
                    "Nueva prenda"
                } else {
                    "Nuevo material"
                },
                form,
                "Guardar",
                move |app, f| {
                    let unidad = if prenda {
                        "unidad"
                    } else {
                        UNIDADES[f.segmento("unidad").min(UNIDADES.len() - 1)].0
                    };
                    let a = ArticuloEditable {
                        id: id.clone(),
                        nombre: f.texto("nombre"),
                        tipo,
                        unidad: unidad.into(),
                        minimo: f.cantidad("minimo").unwrap_or(0),
                        precio_venta: f.dinero("precio").unwrap_or(0),
                        archivado: false,
                    };
                    let hay = f.cantidad("hay").unwrap_or(0);
                    if hay == 0 && f.dinero("costo").is_some_and(|c| c > 0) {
                        f.error("hay", "Falta decir cuánto tienes");
                        return Tras::Quedar;
                    }
                    if prenda && hay % 1000 != 0 {
                        f.error("hay", "Las prendas se cuentan enteras");
                        return Tras::Quedar;
                    }
                    let costo = f.dinero("costo").unwrap_or(0);
                    let hoy = app.hoy();
                    *app.articulo.borrow_mut() = Some(id.clone());
                    let bien = app.escribir(
                        if prenda {
                            "Prenda guardada"
                        } else {
                            "Material guardado"
                        },
                        None,
                        |t| {
                            t.guardar_articulo(&a)?;
                            if hay > 0 {
                                t.cargar_inicial(&clave_inicial, &id, hay, costo, hoy)?;
                            }
                            Ok(())
                        },
                    );
                    if bien { Tras::Cerrar } else { Tras::Quedar }
                },
            )
            .al_cambiar(|_, f, id| {
                if id == "unidad" {
                    let u = UNIDADES[f.segmento("unidad").min(UNIDADES.len() - 1)].0;
                    f.unidad("hay", u);
                    f.unidad("minimo", u);
                }
            }),
        );
    }

    fn editar_articulo(self: &Rc<Self>, a: &ArticuloResumen) {
        let a = a.clone();
        let prenda = a.tipo == TipoArticulo::Prenda;
        let mut filas = vec![vec![
            Campo::texto("nombre", "Nombre")
                .obligatorio()
                .valor(a.nombre.as_str()),
        ]];
        if prenda {
            filas.push(vec![
                Campo::dinero("precio", "Precio de venta")
                    .valor(vacio_si_cero(a.precio_venta, |n| n.to_string())),
            ]);
        }
        filas.push(vec![
            Campo::cantidad("minimo", "Avisar cuando queden menos de", &a.unidad)
                .pista("No avisar")
                .valor(vacio_si_cero(a.minimo, cantidad_campo)),
        ]);
        filas.push(vec![Campo::casilla(
            "archivar",
            "Archivar: ya no lo uso y no quiero verlo en las listas",
            a.archivado,
        )]);
        let form = self.formulario(filas);
        // La unidad no se cambia: dejaría sin sentido las cantidades ya anotadas.
        self.abrir(Dialogo::new(
            if prenda {
                "Editar prenda"
            } else {
                "Editar material"
            },
            form,
            "Guardar",
            move |app, f| {
                let archivar = f.marcada("archivar");
                if archivar && a.reservado > 0 {
                    app.avisar(
                        "Está reservado en un pedido abierto; no se puede archivar todavía",
                        None,
                    );
                    return Tras::Quedar;
                }
                let mut nuevo = ArticuloEditable {
                    id: a.id.clone(),
                    nombre: f.texto("nombre"),
                    tipo: a.tipo,
                    unidad: a.unidad.clone(),
                    minimo: f.cantidad("minimo").unwrap_or(0),
                    precio_venta: if prenda {
                        f.dinero("precio").unwrap_or(0)
                    } else {
                        a.precio_venta
                    },
                    archivado: archivar,
                };
                // Lo que ella no tocó queda como está ahora: pudo llegar del celular.
                if let Some(actual) = app.leer(|t| t.articulo(&a.id)) {
                    // Ya no está: guardarlo lo crearía de nuevo.
                    let Some(actual) = actual else {
                        app.informar(&nucleo::Error::NoExiste("articulo"));
                        return Tras::Quedar;
                    };
                    nuevo.nombre = campo(&a.nombre, nuevo.nombre, actual.nombre);
                    nuevo.minimo = campo(&a.minimo, nuevo.minimo, actual.minimo);
                    nuevo.precio_venta =
                        campo(&a.precio_venta, nuevo.precio_venta, actual.precio_venta);
                    nuevo.archivado = campo(&a.archivado, nuevo.archivado, actual.archivado);
                }
                if archivar {
                    app.articulo.borrow_mut().take();
                }
                let aviso = if archivar {
                    "Archivado"
                } else {
                    "Cambios guardados"
                };
                if app.escribir(aviso, None, |t| t.guardar_articulo(&nuevo)) {
                    Tras::Cerrar
                } else {
                    Tras::Quedar
                }
            },
        ));
    }

    pub(super) fn dialogo_compra(self: &Rc<Self>, articulo: Option<&str>, tipo: TipoArticulo) {
        let clave = clave();
        let elegido = articulo.and_then(|id| self.leer(|t| t.articulo(id)).flatten());
        let unidad = elegido
            .as_ref()
            .map(|a| a.unidad.clone())
            .unwrap_or_default();
        let mut material =
            Campo::buscador("material", "Material", self.fuente_articulos(tipo)).obligatorio();
        if let Some(a) = &elegido {
            material = material.elegido(&a.id, &a.nombre);
        }
        let form = self.formulario(vec![
            vec![material],
            vec![
                Campo::cantidad("cantidad", "Cuánto compraste", &unidad).positivo(),
                Campo::dinero("costo", "Cuánto pagaste en total").obligatorio(),
            ],
            vec![
                Campo::fecha("fecha", "Cuándo")
                    .obligatorio()
                    .valor(fecha_campo(self.hoy())),
                Campo::texto("nota", "Dónde o detalle"),
            ],
        ]);
        self.abrir(
            Dialogo::new("Registrar compra", form, "Registrar", move |app, f| {
                let (Some(a), Some(cantidad), Some(costo), Some(fecha)) = (
                    f.id_elegido("material"),
                    f.cantidad("cantidad"),
                    f.dinero("costo"),
                    f.fecha("fecha"),
                ) else {
                    return Tras::Quedar;
                };
                let nota = f.texto("nota");
                let bien = app.escribir("Compra registrada", Some(&clave), |t| {
                    t.comprar(&clave, &a, cantidad, costo, fecha, &nota)
                });
                if bien { Tras::Cerrar } else { Tras::Quedar }
            })
            .al_cambiar(|app, f, id| {
                app.poner_unidad(f, id);
                por_unidad(app, f);
            }),
        );
    }

    fn contar(self: &Rc<Self>, a: &ArticuloResumen) {
        let (a, clave) = (a.clone(), clave());
        // Sin fecha: lo contado se compara con lo que la app dice que hay ahora.
        let form = self.formulario(vec![
            vec![Campo::cantidad("real", "Cuánto hay de verdad", &a.unidad).obligatorio()],
            vec![Campo::texto("nota", "Por qué cambió, si lo sabes")],
        ]);
        let texto = format!(
            "Según la app hay {}. Cuenta lo que tienes, incluido lo reservado para pedidos.",
            con_unidad(a.existencia, &a.unidad)
        );
        self.abrir(
            Dialogo::new(
                &format!("Contar {}", a.nombre),
                form,
                "Guardar",
                move |app, f| {
                    let Some(real) = f.cantidad("real") else {
                        return Tras::Quedar;
                    };
                    let fecha = app.hoy();
                    if a.tipo == TipoArticulo::Prenda && real % 1000 != 0 {
                        f.error("real", "Las prendas se cuentan enteras");
                        return Tras::Quedar;
                    }
                    if real == a.existencia {
                        app.avisar("Está igual que en la app; no hacía falta ajustar", None);
                        return Tras::Cerrar;
                    }
                    let nota = f.texto("nota");
                    let bien = app.escribir("Inventario ajustado", Some(&clave), |t| {
                        t.contar(&clave, &a.id, real, fecha, &nota)
                    });
                    if bien { Tras::Cerrar } else { Tras::Quedar }
                },
            )
            .texto(texto),
        );
    }

    fn merma(self: &Rc<Self>, a: &ArticuloResumen) {
        let (a, clave) = (a.clone(), clave());
        let form = self.formulario(vec![
            vec![
                Campo::cantidad("cantidad", "Cuánto se perdió", &a.unidad).positivo(),
                Campo::fecha("fecha", "Cuándo")
                    .obligatorio()
                    .valor(fecha_campo(self.hoy())),
            ],
            vec![Campo::texto("nota", "Qué pasó")],
        ]);
        self.abrir(
            Dialogo::new(
                &format!("Se perdió o dañó {}", a.nombre),
                form,
                "Registrar",
                move |app, f| {
                    let (Some(c), Some(fecha)) = (f.cantidad("cantidad"), f.fecha("fecha")) else {
                        return Tras::Quedar;
                    };
                    if a.tipo == TipoArticulo::Prenda && c % 1000 != 0 {
                        f.error("cantidad", "Las prendas se cuentan enteras");
                        return Tras::Quedar;
                    }
                    let nota = f.texto("nota");
                    let bien = app.escribir("Pérdida registrada", Some(&clave), |t| {
                        t.merma(&clave, &a.id, c, fecha, &nota)
                    });
                    if bien { Tras::Cerrar } else { Tras::Quedar }
                },
            )
            .texto("Lo que costó se descuenta de la ganancia."),
        );
    }

    fn vender(self: &Rc<Self>, a: &ArticuloResumen) {
        let (a, clave) = (a.clone(), clave());
        let precio = a.precio_venta;
        let form = self.formulario(vec![
            vec![
                Campo::entero("cantidad", "Cuántas").positivo().valor("1"),
                Campo::dinero("importe", "Cuánto te pagaron en total")
                    .positivo()
                    .valor(vacio_si_cero(precio, |n| n.to_string())),
            ],
            vec![
                Campo::fecha("fecha", "Cuándo")
                    .obligatorio()
                    .valor(fecha_campo(self.hoy())),
                Campo::texto("nota", "A quién o detalle"),
            ],
        ]);
        let mut texto = format!("{}.", textos::disponible(a.disponible, &a.unidad));
        if a.reservado > 0 {
            texto.push_str(&format!(
                " Reservado para pedidos: {}.",
                con_unidad(a.reservado, &a.unidad)
            ));
        }
        let importe_fijo = Cell::new(precio == 0);
        // La cantidad de más que ya se le avisó.
        let avisada = Cell::new(None);
        self.abrir(
            Dialogo::new(
                &format!("Vender {}", a.nombre),
                form,
                "Registrar venta",
                move |app, f| {
                    let (Some(n), Some(importe), Some(fecha)) =
                        (f.entero("cantidad"), f.dinero("importe"), f.fecha("fecha"))
                    else {
                        return Tras::Quedar;
                    };
                    let nota = f.texto("nota");
                    // Se avisa en el mismo formulario, sin perder lo escrito; repetir es confirmar.
                    if n.saturating_mul(1000) > a.disponible && avisada.replace(Some(n)) != Some(n)
                    {
                        let hay = if a.disponible > 0 {
                            format!("Solo hay {}", textos::numero(a.disponible / 1000))
                        } else {
                            "No queda ninguna disponible".into()
                        };
                        f.error(
                            "cantidad",
                            &format!("{hay}. Si la vendiste igual, pulsa Registrar venta otra vez"),
                        );
                        app.ver(|v| v.invoke_proteger());
                        return Tras::Quedar;
                    }
                    let bien = app.escribir("Venta registrada", Some(&clave), |t| {
                        t.vender(&clave, &a.id, n.saturating_mul(1000), importe, fecha, &nota)
                    });
                    if bien { Tras::Cerrar } else { Tras::Quedar }
                },
            )
            .texto(texto)
            .al_cambiar(move |_, f, id| match id {
                "importe" => importe_fijo.set(true),
                "cantidad" if !importe_fijo.get() => {
                    if let Some(n) = f.entero("cantidad") {
                        f.poner("importe", &precio.saturating_mul(n).to_string());
                    }
                }
                _ => {}
            }),
        );
    }

    /// Prendas hechas para tener listas, sin pedido.
    fn producir(self: &Rc<Self>, a: &ArticuloResumen) {
        let (a, clave) = (a.clone(), clave());
        let modelos = self.leer(|t| t.modelos(false)).unwrap_or_default();
        let de_modelo = modelos
            .into_iter()
            .find(|m| textos::sin_tildes(&m.nombre) == textos::sin_tildes(&a.nombre));
        let form = self.formulario(vec![
            vec![
                Campo::entero("cantidad", "Cuántas hiciste")
                    .positivo()
                    .valor("1"),
                Campo::fecha("fecha", "Cuándo")
                    .obligatorio()
                    .valor(fecha_campo(self.hoy())),
            ],
            vec![Campo::seccion("Material que usaste en total")],
            vec![Campo::boton("mas", "Agregar material").con_borde()],
        ]);
        let filas: Rc<RefCell<Vec<String>>> = Rc::default();
        // Las filas del modelo que siguen a «Cuántas hiciste», con su cantidad por prenda.
        let por_prenda: Rc<RefCell<HashMap<String, i64>>> = Rc::default();
        if let Some(m) = &de_modelo {
            for x in &m.materiales {
                self.fila_material(&form, &filas, Some((&x.articulo_id, x.cantidad)));
                if let Some(k) = filas.borrow().last() {
                    por_prenda.borrow_mut().insert(k.clone(), x.cantidad);
                }
            }
        } else {
            self.fila_material(&form, &filas, None);
        }
        let (f1, f2) = (filas.clone(), filas);
        self.abrir(
            Dialogo::new(
                &format!("Hice más: {}", a.nombre),
                form,
                "Registrar",
                move |app, f| {
                    let (Some(n), Some(fecha)) = (f.entero("cantidad"), f.fecha("fecha")) else {
                        return Tras::Quedar;
                    };
                    let materiales = leer_materiales(f, &f1.borrow());
                    let bien = app.escribir("Prendas agregadas al inventario", Some(&clave), |t| {
                        t.producir(&clave, &a.id, n.saturating_mul(1000), &materiales, fecha)
                    });
                    if bien { Tras::Cerrar } else { Tras::Quedar }
                },
            )
            .texto("El material se descuenta del inventario y su costo pasa a las prendas.")
            .al_cambiar(move |app, f, id| {
                if id == "cantidad" {
                    if let Some(n) = f.entero("cantidad").filter(|n| *n > 0) {
                        for (k, una) in por_prenda.borrow().iter() {
                            let total = cantidad_campo(una.saturating_mul(n));
                            f.poner(&format!("matc-{k}"), &total);
                        }
                    }
                } else if let Some(k) = id.strip_prefix("mat-").or(id.strip_prefix("matc-")) {
                    // Lo que ella cambia a mano ya no se mueve.
                    por_prenda.borrow_mut().remove(k);
                }
                app.unidad_de_fila(f, id);
            })
            .al_accionar(move |app, f, id| app.accion_material(f, &f2, id)),
        );
    }

    // ---------- Filas de materiales, para producir y para los modelos ----------

    fn fila_material(
        self: &Rc<Self>,
        f: &Form,
        filas: &RefCell<Vec<String>>,
        datos: Option<(&str, i64)>,
    ) {
        let k = clave();
        let a = datos.and_then(|(id, _)| self.leer(|t| t.articulo(id)).flatten());
        let mut m = Campo::buscador(
            &format!("mat-{k}"),
            "Material",
            self.fuente_articulos(TipoArticulo::Material),
        )
        .obligatorio();
        if let Some(a) = &a {
            m = m.elegido(&a.id, &a.nombre);
        }
        let unidad = a.map(|a| a.unidad).unwrap_or_default();
        let c = Campo::cantidad(&format!("matc-{k}"), "Cantidad", &unidad)
            .positivo()
            .valor(datos.map(|d| cantidad_campo(d.1)).unwrap_or_default());
        let q = Campo::boton(&format!("matx-{k}"), "Quitar").alineado();
        f.insertar(
            f.posicion("mas").unwrap_or(0),
            vec![m.ancho(3.0), c.ancho(2.0), q.ancho(1.2)],
        );
        filas.borrow_mut().push(k);
    }
    fn accion_material(self: &Rc<Self>, f: &Form, filas: &RefCell<Vec<String>>, id: &str) {
        if id == "mas" {
            self.fila_material(f, filas, None);
        } else if let Some(k) = id.strip_prefix("matx-") {
            f.quitar_fila(id);
            filas.borrow_mut().retain(|x| x != k);
        }
    }
    fn unidad_de_fila(self: &Rc<Self>, f: &Form, id: &str) {
        if let Some(k) = id.strip_prefix("mat-")
            && let Some(a) = f
                .id_elegido(id)
                .and_then(|a| self.leer(|t| t.articulo(&a)).flatten())
        {
            f.unidad(&format!("matc-{k}"), &a.unidad);
        }
    }

    // ---------- Modelos ----------

    fn editar_modelo(self: &Rc<Self>, m: Option<&Modelo>) {
        let id = m.map_or_else(clave, |m| m.id.clone());
        let nuevo = m.is_none();
        let mut filas = vec![
            vec![
                Campo::texto("nombre", "Nombre")
                    .obligatorio()
                    .pista("Vestido de lino")
                    .valor(m.map(|m| m.nombre.as_str()).unwrap_or_default()),
            ],
            vec![
                Campo::entero("minutos", "Minutos de trabajo")
                    .valor(vacio_si_cero(m.map_or(0, |m| m.minutos), |n| n.to_string())),
                Campo::dinero("precio", "Precio habitual")
                    .valor(vacio_si_cero(m.map_or(0, |m| m.precio), |n| n.to_string())),
            ],
            vec![Campo::seccion("Material para una prenda")],
            vec![Campo::boton("mas", "Agregar material").con_borde()],
        ];
        if !nuevo {
            filas.push(vec![Campo::casilla(
                "archivar",
                "Archivar: ya no lo hago",
                m.is_some_and(|m| m.archivado),
            )]);
        }
        let form = self.formulario(filas);
        let filas: Rc<RefCell<Vec<String>>> = Rc::default();
        // Los materiales que ya estaban conservan su identificador.
        let mut antes: Vec<(String, String)> = Vec::new();
        for x in m.iter().flat_map(|m| &m.materiales) {
            self.fila_material(&form, &filas, Some((&x.articulo_id, x.cantidad)));
            if let Some(k) = filas.borrow().last() {
                antes.push((k.clone(), x.id.clone()));
            }
        }
        let (f1, f2) = (filas.clone(), filas);
        let original = m.map(editable);
        self.abrir(
            Dialogo::new(
                if nuevo {
                    "Nuevo modelo"
                } else {
                    "Editar modelo"
                },
                form,
                "Guardar",
                move |app, f| {
                    let materiales = f1
                        .borrow()
                        .iter()
                        .filter_map(|k| {
                            Some(MaterialModeloEditable {
                                id: antes
                                    .iter()
                                    .find(|a| a.0 == *k)
                                    .map_or_else(|| k.clone(), |a| a.1.clone()),
                                articulo_id: f.id_elegido(&format!("mat-{k}"))?,
                                cantidad: f.cantidad(&format!("matc-{k}"))?,
                            })
                        })
                        .collect();
                    let archivar = f.marcada("archivar");
                    let mut nuevo = ModeloEditable {
                        id: id.clone(),
                        nombre: f.texto("nombre"),
                        minutos: f.entero("minutos").unwrap_or(0),
                        precio: f.dinero("precio").unwrap_or(0),
                        archivado: archivar,
                        materiales,
                    };
                    // Lo que ella no tocó queda como está ahora: pudo llegar del celular.
                    if let Some(o) = &original
                        && let Some(actual) = app.leer(|t| t.modelo(&id))
                    {
                        // Ya no está: guardarlo lo crearía de nuevo.
                        let Some(actual) = actual else {
                            app.informar(&nucleo::Error::NoExiste("modelo"));
                            return Tras::Quedar;
                        };
                        let actual = editable(&actual);
                        nuevo.nombre = campo(&o.nombre, nuevo.nombre, actual.nombre);
                        nuevo.minutos = campo(&o.minutos, nuevo.minutos, actual.minutos);
                        nuevo.precio = campo(&o.precio, nuevo.precio, actual.precio);
                        nuevo.archivado = campo(&o.archivado, nuevo.archivado, actual.archivado);
                        nuevo.materiales =
                            campo(&o.materiales, nuevo.materiales, actual.materiales);
                    }
                    *app.articulo.borrow_mut() = (!archivar).then(|| id.clone());
                    if app.escribir(
                        if archivar {
                            "Modelo archivado"
                        } else {
                            "Modelo guardado"
                        },
                        None,
                        |t| t.guardar_modelo(&nuevo),
                    ) {
                        Tras::Cerrar
                    } else {
                        Tras::Quedar
                    }
                },
            )
            .al_cambiar(App::unidad_de_fila)
            .al_accionar(move |app, f, id| app.accion_material(f, &f2, id)),
        );
    }
}

fn editable(m: &Modelo) -> ModeloEditable {
    ModeloEditable {
        id: m.id.clone(),
        nombre: m.nombre.clone(),
        minutos: m.minutos,
        precio: m.precio,
        archivado: m.archivado,
        materiales: m
            .materiales
            .iter()
            .map(|x| MaterialModeloEditable {
                id: x.id.clone(),
                articulo_id: x.articulo_id.clone(),
                cantidad: x.cantidad,
            })
            .collect(),
    }
}

fn leer_materiales(f: &Form, filas: &[String]) -> Vec<CantidadArticulo> {
    filas
        .iter()
        .filter_map(|k| {
            Some(CantidadArticulo {
                articulo_id: f.id_elegido(&format!("mat-{k}"))?,
                cantidad: f.cantidad(&format!("matc-{k}"))?,
            })
        })
        .collect()
}
/// Muestra a cuánto sale cada metro o unidad, para notar un cero de más.
fn por_unidad(app: &Rc<App>, f: &Form) {
    let (Some(a), Some(c), Some(costo)) = (
        f.id_elegido("material"),
        f.cantidad("cantidad").filter(|c| *c > 0),
        f.dinero("costo"),
    ) else {
        return;
    };
    let Some(Some(a)) = app.leer(|t| t.articulo(&a)) else {
        return;
    };
    let cada = nucleo::calculo::dividir_redondeando(i128::from(costo) * 1000, i128::from(c));
    f.ayuda(
        "costo",
        &format!(
            "= {}, a {} por {}",
            pesos(costo),
            pesos(cada),
            textos::una_unidad(&a.unidad)
        ),
    );
}
fn vacio_si_cero(n: i64, f: impl Fn(i64) -> String) -> String {
    if n == 0 { String::new() } else { f(n) }
}

fn fila_articulo(a: &ArticuloResumen) -> FilaLista {
    FilaLista {
        id: a.id.as_str().into(),
        titulo: a.nombre.as_str().into(),
        derecha: con_unidad(a.disponible, &a.unidad).into(),
        apoyo: textos::apoyo_articulo(a).into(),
        aviso: if a.archivado {
            "Archivado"
        } else if a.disponible < 0 {
            "Falta"
        } else if a.falta {
            "Queda poco"
        } else {
            ""
        }
        .into(),
        ..FilaLista::default()
    }
}
fn fila_modelo(m: &Modelo) -> FilaLista {
    let n = i64::try_from(m.materiales.len()).unwrap_or(i64::MAX);
    FilaLista {
        id: m.id.as_str().into(),
        titulo: m.nombre.as_str().into(),
        derecha: if m.precio > 0 {
            pesos(m.precio)
        } else {
            String::new()
        }
        .into(),
        apoyo: if n == 0 {
            "Sin materiales anotados".into()
        } else {
            textos::plural(n, "material", "materiales")
        }
        .into(),
        aviso: if m.archivado { "Archivado" } else { "" }.into(),
        ..FilaLista::default()
    }
}
fn ficha_articulo(a: &ArticuloResumen) -> Ficha {
    Ficha {
        titulo: a.nombre.as_str().into(),
        resumen: match a.tipo {
            TipoArticulo::Prenda if a.precio_venta > 0 => {
                format!("Prenda hecha, a {}", pesos(a.precio_venta))
            }
            TipoArticulo::Prenda => "Prenda hecha".into(),
            TipoArticulo::Material => format!("Material, se mide en {}", nombre_unidad(&a.unidad)),
        }
        .into(),
        destacado: con_unidad(a.disponible, &a.unidad).into(),
        destacado_etiqueta: if a.disponible < 0 {
            "faltan para tus pedidos"
        } else {
            "disponible"
        }
        .into(),
        notas: SharedString::default(),
        archivada: a.archivado,
    }
}
fn cifras_articulo(a: &ArticuloResumen, costo: i64) -> Vec<Cifra> {
    let mut c = vec![
        cifra(
            "Hay en total",
            con_unidad(a.existencia, &a.unidad),
            a.existencia < 0,
        ),
        cifra(
            "Reservado en pedidos",
            con_unidad(a.reservado, &a.unidad),
            false,
        ),
    ];
    if a.minimo > 0 {
        c.push(cifra(
            "Avisar bajo",
            con_unidad(a.minimo, &a.unidad),
            a.falta,
        ));
    }
    c.push(cifra(
        &format!("Costo por {}", textos::una_unidad(&a.unidad)),
        pesos(costo),
        false,
    ));
    c
}
