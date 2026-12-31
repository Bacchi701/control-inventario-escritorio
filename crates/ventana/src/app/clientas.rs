//! Lista y ficha de clientas.

use std::cell::RefCell;
use std::rc::Rc;

use nucleo::formato::pesos;
use nucleo::repos::{Clienta, ClientaResumen, Medida};
use slint::{ComponentHandle, SharedString};

use super::hoy::apoyo_clienta;
use super::mezcla::campo;
use super::pedidos::fila_pedido;
use super::{App, Dialogo, Tras, clave, global, id_de, modelo, modelo_filas, posicion};
use crate::form::{Campo, Form};
use crate::interfaz::{Cifra, Clientas, Ficha, FilaLista, Principal};

/// Las medidas que casi siempre se toman; las que queden vacías no se guardan.
const MEDIDAS: [&str; 4] = ["Busto", "Cintura", "Cadera", "Largo"];

impl App {
    pub(super) fn conectar_clientas(self: &Rc<Self>, v: &Principal) {
        let g = v.global::<Clientas>();
        g.on_elegir(self.al(|app, i| {
            let id = app
                .ventana
                .upgrade()
                .and_then(|v| id_de(&global::<Clientas>(&v).get_lista(), i));
            *app.clienta.borrow_mut() = id;
            app.mostrar_clienta();
        }));
        let yo = Rc::downgrade(self);
        g.on_filtrar(move || {
            if let Some(app) = yo.upgrade() {
                app.refrescar_clientas();
            }
        });
        g.on_abrir_pedido(self.al(|app, id: SharedString| app.abrir_pedido(&id)));
        g.on_accion(self.al(|app, a: SharedString| {
            let actual = app.clienta.borrow().clone();
            match a.as_str() {
                "nueva" => app.editar_clienta(None),
                "editar" => {
                    if let Some(Some(c)) = actual.and_then(|id| app.leer(|t| t.clienta(&id))) {
                        app.editar_clienta(Some(&c));
                    }
                }
                "pedido" => app.nuevo_pedido(actual.as_deref(), None),
                _ => {}
            }
        }));
    }

    pub(super) fn refrescar_clientas(self: &Rc<Self>) {
        let Some(v) = self.ventana.upgrade() else {
            return;
        };
        let g = global::<Clientas>(&v);
        let buscar = g.get_buscar();
        let Some(lista) = self.leer(|t| t.clientas(buscar.trim())) else {
            return;
        };
        // Las archivadas solo aparecen si se las busca por su nombre.
        let filas: Vec<FilaLista> = lista
            .iter()
            .filter(|c| !c.archivada || !buscar.trim().is_empty())
            .map(fila)
            .collect();
        let elegida = self.clienta.borrow().clone();
        g.set_elegido(posicion(&filas, elegida.as_deref()));
        g.set_lista(modelo_filas(filas));
        self.mostrar_clienta();
    }

    fn mostrar_clienta(self: &Rc<Self>) {
        let id = self.clienta.borrow().clone();
        let hoy = self.hoy();
        let datos =
            id.and_then(|id| self.leer(|t| Ok((t.clienta(&id)?, t.pedidos_de_clienta(&id)?))));
        self.ver(|v| {
            let g = global::<Clientas>(v);
            let Some((Some(c), pedidos)) = datos else {
                g.set_hay_detalle(false);
                return;
            };
            let debe = pedidos
                .iter()
                .filter(|p| p.estado != nucleo::calculo::Estado::Presupuesto)
                .map(|p| p.marcas.saldo)
                .fold(0, i64::saturating_add);
            g.set_ficha(Ficha {
                titulo: c.nombre.as_str().into(),
                resumen: if c.telefono.is_empty() {
                    "Sin teléfono anotado"
                } else {
                    &c.telefono
                }
                .into(),
                destacado: if debe == 0 {
                    String::new()
                } else {
                    pesos(debe.saturating_abs())
                }
                .into(),
                destacado_etiqueta: if debe > 0 { "por cobrar" } else { "a su favor" }.into(),
                notas: c.notas.as_str().into(),
                archivada: c.archivada,
            });
            g.set_cifras(modelo(
                c.medidas
                    .iter()
                    .map(|m| Cifra {
                        etiqueta: m.nombre.as_str().into(),
                        valor: m.valor.as_str().into(),
                        alerta: false,
                    })
                    .collect(),
            ));
            // En su propia ficha el nombre sobra: el título de cada fila es la prenda.
            let filas = pedidos
                .iter()
                .map(|p| {
                    let mut f = fila_pedido(p, hoy);
                    f.titulo = if p.descripcion.is_empty() {
                        "Pedido"
                    } else {
                        &p.descripcion
                    }
                    .into();
                    f.apoyo = super::textos::estado(p.estado).into();
                    f
                })
                .collect();
            g.set_pedidos(modelo_filas(filas));
            g.set_hay_detalle(true);
        });
    }

    pub(super) fn editar_clienta(self: &Rc<Self>, c: Option<&Clienta>) {
        let nueva = c.is_none();
        let id = c.map_or_else(clave, |c| c.id.clone());
        let archivada = c.is_some_and(|c| c.archivada);
        let c = c.cloned().unwrap_or_default();
        let mut filas = vec![
            vec![
                Campo::texto("nombre", "Nombre")
                    .obligatorio()
                    .valor(c.nombre.as_str())
                    .ancho(3.0),
                Campo::texto("telefono", "Teléfono")
                    .valor(c.telefono.as_str())
                    .ancho(2.0),
            ],
            vec![Campo::seccion("Medidas")],
            vec![Campo::boton("mas", "Agregar otra medida").con_borde()],
            vec![Campo::parrafo("notas", "Notas").valor(c.notas.as_str())],
        ];
        if !nueva {
            filas.push(vec![Campo::casilla(
                "archivar",
                "Archivar: ya no quiero verla en la lista",
                archivada,
            )]);
        }
        let form = self.formulario(filas);
        let medidas: Rc<RefCell<Vec<String>>> = Rc::default();
        for m in &c.medidas {
            fila_medida(&form, &medidas, &m.nombre, &m.valor);
        }
        if c.medidas.is_empty() {
            for n in MEDIDAS {
                fila_medida(&form, &medidas, n, "");
            }
        }
        let (m1, m2) = (medidas.clone(), medidas);
        let original = c;
        self.abrir(
            Dialogo::new(
                if nueva {
                    "Nueva clienta"
                } else {
                    "Editar clienta"
                },
                form,
                "Guardar",
                move |app, f| {
                    let medidas = m1
                        .borrow()
                        .iter()
                        .map(|k| Medida {
                            nombre: f.texto(&format!("mn-{k}")),
                            valor: f.texto(&format!("mv-{k}")),
                        })
                        .filter(|m| !m.valor.is_empty())
                        .map(|mut m| {
                            if m.nombre.is_empty() {
                                m.nombre = "Medida".into();
                            }
                            m
                        })
                        .collect();
                    let mut c = Clienta {
                        id: id.clone(),
                        nombre: f.texto("nombre"),
                        telefono: f.texto("telefono"),
                        medidas,
                        notas: f.texto("notas"),
                        archivada: f.marcada("archivar"),
                    };
                    // Lo que ella no tocó queda como está ahora: pudo llegar del celular.
                    if !nueva && let Some(actual) = app.leer(|t| t.clienta(&id)) {
                        // Ya no está: guardarla la crearía de nuevo.
                        let Some(actual) = actual else {
                            app.informar(&nucleo::Error::NoExiste("clienta"));
                            return Tras::Quedar;
                        };
                        c.nombre = campo(&original.nombre, c.nombre, actual.nombre);
                        c.telefono = campo(&original.telefono, c.telefono, actual.telefono);
                        c.medidas = campo(&original.medidas, c.medidas, actual.medidas);
                        c.notas = campo(&original.notas, c.notas, actual.notas);
                        c.archivada = campo(&original.archivada, c.archivada, actual.archivada);
                    }
                    *app.clienta.borrow_mut() = Some(id.clone());
                    if app.escribir(
                        if nueva {
                            "Clienta guardada"
                        } else {
                            "Cambios guardados"
                        },
                        None,
                        |t| t.guardar_clienta(&c),
                    ) {
                        Tras::Cerrar
                    } else {
                        Tras::Quedar
                    }
                },
            )
            .al_accionar(move |_, f, id| {
                if id == "mas" {
                    fila_medida(f, &m2, "", "");
                } else if let Some(k) = id.strip_prefix("mx-") {
                    f.quitar_fila(id);
                    m2.borrow_mut().retain(|x| x != k);
                }
            }),
        );
    }
}

fn fila_medida(f: &Form, medidas: &RefCell<Vec<String>>, nombre: &str, valor: &str) {
    let k = clave();
    f.insertar(
        f.posicion("mas").unwrap_or(0),
        vec![
            Campo::texto(&format!("mn-{k}"), "Medida")
                .valor(nombre)
                .ancho(3.0),
            Campo::texto(&format!("mv-{k}"), "Valor")
                .pista("92 cm")
                .valor(valor)
                .ancho(2.0),
            Campo::boton(&format!("mx-{k}"), "Quitar")
                .alineado()
                .ancho(1.2),
        ],
    );
    medidas.borrow_mut().push(k);
}

fn fila(c: &ClientaResumen) -> FilaLista {
    FilaLista {
        id: c.id.as_str().into(),
        titulo: c.nombre.as_str().into(),
        derecha: if c.saldo > 0 {
            pesos(c.saldo)
        } else {
            String::new()
        }
        .into(),
        apoyo: apoyo_clienta(c).into(),
        aviso: if c.archivada {
            "Archivada"
        } else if c.anticipo_pendiente > 0 {
            "Falta anticipo"
        } else {
            ""
        }
        .into(),
        ..FilaLista::default()
    }
}
