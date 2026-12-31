//! Crear y editar un pedido en una sola pantalla, con la cuenta al lado.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use nucleo::Error;
use nucleo::calculo::{
    CantidadArticulo, Estado, LineaPrecio, anticipo_sugerido, dividir_hacia_arriba,
    precio_sugerido, precio_total,
};
use nucleo::formato::pesos;
use nucleo::repos::{
    Ajustes, Clienta, ItemEditable, MaterialEditable, PedidoDetalle, PedidoEditable, TipoArticulo,
};

use super::mezcla;
use super::textos::{con_unidad, dinero, disponible, duracion};
use super::{App, Dialogo, Pantalla, Tras, clave, global, modelo};
use crate::form::{Campo, Form, Fuente, Hallazgo, TOPE, cantidad_campo, fecha_campo};
use crate::interfaz::{LineaDetalle, Pedidos};

const YA_NO_ESTA: &str = "Este pedido ya no está: otro equipo cambió los datos y no se guardó. Copia lo que quieras conservar antes de salir";
/// Lo que responde el núcleo al cambiar las prendas de un pedido entregado.
const ENTREGADO: &str = "prendas de un pedido entregado: hay que volverlo a listo";

/// Tope de prendas y de minutos por ítem, acordado con la app del celular.
const MILLON: i64 = 1_000_000;

struct Material {
    id: String,
    /// Cantidad por prenda si vino de un modelo y ella no la cambió: sigue a la cantidad
    /// de prendas.
    por_prenda: Option<i64>,
}
struct Item {
    id: String,
    modelo: Option<String>,
    /// Prenda ya hecha: se entrega del stock, sin materiales ni tiempo de trabajo.
    hecha: Option<String>,
    materiales: Vec<Material>,
}

pub struct Editor {
    pub form: Form,
    pedido: String,
    nuevo: bool,
    clave_pago: String,
    clienta_nueva: String,
    items: RefCell<Vec<Item>>,
    /// Ella escribió el anticipo a mano: ya no sigue al precio.
    anticipo_fijo: Cell<bool>,
    ajustes: RefCell<Ajustes>,
    al_abrir: RefCell<String>,
    /// El pedido como estaba en los datos al abrirlo, y como lo leyó el formulario: para
    /// saber si cambió mientras tanto y juntar los dos cambios.
    base: Option<(Estado, PedidoEditable)>,
    base_form: RefCell<Option<PedidoEditable>>,
}

/// `que-<id>` -> (`que`, `<id>`).
fn partes(id: &str) -> (&str, &str) {
    id.split_once('-').unwrap_or((id, ""))
}
fn de(prefijo: &str, id: &str) -> String {
    format!("{prefijo}-{id}")
}

impl App {
    pub(crate) fn editor_actual(&self) -> Option<Rc<Editor>> {
        self.editor.borrow().clone()
    }

    /// Hay un pedido abierto con algo escrito que se perdería.
    pub(crate) fn editor_con_cambios(&self) -> bool {
        self.editor_actual()
            .is_some_and(|e| e.form.huella() != *e.al_abrir.borrow())
    }
    /// Antes de abrir otro pedido: si el que se escribe no tiene cambios se cierra; si los
    /// tiene, se vuelve a él y se explica. Devuelve si se puede seguir.
    pub(crate) fn dejar_editor(self: &Rc<Self>) -> bool {
        if self.editor_con_cambios() {
            self.ir(Pantalla::Pedidos);
            self.avisar("Primero guarda este pedido o sal sin guardar", None);
            return false;
        }
        if self.editor_actual().is_some() {
            self.cerrar_editor();
        }
        true
    }
    /// Al volver a Pedidos: ella pudo cambiar el valor de su hora en Ajustes.
    pub(crate) fn refrescar_editor(self: &Rc<Self>) {
        if let Some(e) = self.editor_actual()
            && let Some(a) = self.leer(|t| t.ajustes())
        {
            *e.ajustes.borrow_mut() = a;
            self.recalcular(&e);
        }
    }

    /// Abre un pedido nuevo, con clienta o modelo ya puestos si vienen.
    pub(crate) fn nuevo_pedido(self: &Rc<Self>, clienta: Option<&str>, modelo: Option<&str>) {
        if !self.dejar_editor() {
            return;
        }
        let Some(ajustes) = self.leer(|t| t.ajustes()) else {
            return;
        };
        let elegida = clienta.and_then(|id| self.leer(|t| t.clienta(id)).flatten());
        let mut c = Campo::buscador("clienta", "Clienta", self.fuente_clientas(true)).obligatorio();
        if let Some(cl) = &elegida {
            c = c.elegido(&cl.id, &cl.nombre);
        }
        let form = self.formulario(vec![
            vec![
                c.pista("Nombre o teléfono").ancho(4.0),
                Campo::fecha("entrega", "Entrega prometida").ancho(3.34),
            ],
            vec![Campo::seccion("Prendas")],
            vec![Campo::boton("prenda", "Agregar otra prenda").con_borde()],
            vec![Campo::seccion("Anticipo y notas")],
            vec![
                Campo::dinero("anticipo", "Anticipo que le pides").ancho(4.0),
                Campo::dinero("pagado", "¿Ya te pagó algo?")
                    .pista("Déjalo vacío si no")
                    .ancho(3.34),
            ],
            vec![Campo::casilla(
                "presupuesto",
                "Es solo un presupuesto, todavía no confirma",
                false,
            )],
            vec![Campo::parrafo("notas", "Notas")],
        ]);
        let e = Rc::new(Editor {
            form,
            pedido: clave(),
            nuevo: true,
            clave_pago: clave(),
            clienta_nueva: clave(),
            items: RefCell::default(),
            anticipo_fijo: Cell::new(false),
            ajustes: RefCell::new(ajustes),
            al_abrir: RefCell::default(),
            base: None,
            base_form: RefCell::default(),
        });
        self.agregar_item(&e, None);
        if let Some(m) = modelo {
            let id = e.items.borrow()[0].id.clone();
            self.poner_modelo(&e, &id, m);
        }
        self.mostrar_editor(e, "Nuevo pedido");
    }

    pub(crate) fn editar_pedido(self: &Rc<Self>, d: &PedidoDetalle) {
        let Some(ajustes) = self.leer(|t| t.ajustes()) else {
            return;
        };
        let p = d.editable();
        let lineas: Vec<LineaPrecio> = p
            .items
            .iter()
            .map(|i| LineaPrecio {
                cantidad: i.cantidad,
                precio_unitario: i.precio_unitario,
                es_prenda_hecha: i.prenda_id.is_some(),
            })
            .collect();
        // Si era el sugerido, sigue a las prendas; si ella acordó otro, se respeta.
        let fijo = p.anticipo != anticipo_sugerido(&lineas, ajustes.anticipo_pct);
        let mut entrega = Campo::fecha("entrega", "Entrega prometida").ancho(3.34);
        if let Some(f) = p.entrega {
            entrega = entrega.valor(fecha_campo(f));
        }
        let form = self.formulario(vec![
            vec![
                Campo::buscador("clienta", "Clienta", self.fuente_clientas(true))
                    .obligatorio()
                    .elegido(&p.clienta_id, &d.resumen.clienta)
                    .ancho(4.0),
                entrega,
            ],
            vec![Campo::seccion("Prendas")],
            vec![Campo::boton("prenda", "Agregar otra prenda").con_borde()],
            vec![Campo::seccion("Anticipo y notas")],
            vec![Campo::dinero("anticipo", "Anticipo que le pides").valor(p.anticipo.to_string())],
            vec![Campo::parrafo("notas", "Notas").valor(p.notas.as_str())],
        ]);
        let e = Rc::new(Editor {
            form,
            pedido: p.id.clone(),
            nuevo: false,
            clave_pago: String::new(),
            clienta_nueva: clave(),
            items: RefCell::default(),
            anticipo_fijo: Cell::new(fijo),
            ajustes: RefCell::new(ajustes),
            al_abrir: RefCell::default(),
            base: Some((d.resumen.estado, p.clone())),
            base_form: RefCell::default(),
        });
        for i in &p.items {
            self.agregar_item(&e, Some(i));
        }
        self.mostrar_editor(e.clone(), "Editar pedido");
        *e.base_form.borrow_mut() = Some(Self::reunir(&e, p.clienta_id.clone()));
    }

    fn mostrar_editor(self: &Rc<Self>, e: Rc<Editor>, titulo: &str) {
        self.recalcular(&e);
        *e.al_abrir.borrow_mut() = e.form.huella();
        self.ver(|v| {
            let p = global::<Pedidos>(v);
            p.set_titulo_form(titulo.into());
            p.set_form(e.form.modelo());
        });
        *self.editor.borrow_mut() = Some(e);
        self.ir(Pantalla::Pedidos);
        self.ver(|v| global::<Pedidos>(v).set_editando(true));
    }

    // ---------- Prendas y materiales ----------

    fn agregar_item(self: &Rc<Self>, e: &Editor, datos: Option<&ItemEditable>) {
        let id = datos.map_or_else(clave, |i| i.id.clone());
        let hecha = datos.and_then(|i| i.prenda_id.clone());
        let en = e.form.posicion("prenda").unwrap_or(0);
        let que = Campo::sugerencia(&de("que", &id), "Qué es", self.fuente_prendas())
            .obligatorio()
            .pista("Vestido, basta, un modelo guardado…")
            .valor(datos.map(|i| i.descripcion.as_str()).unwrap_or_default());
        let cuantas = Campo::entero(&de("cant", &id), "Cuántas")
            .positivo()
            .hasta(MILLON)
            .valor(datos.map_or_else(|| "1".into(), |i| i.cantidad.to_string()));
        let precio = Campo::dinero(&de("precio", &id), "Precio de una")
            .obligatorio()
            .valor(
                datos
                    .map(|i| i.precio_unitario.to_string())
                    .unwrap_or_default(),
            );
        e.form.insertar(
            en,
            vec![que.ancho(4.0), cuantas.ancho(1.2), precio.ancho(2.0)],
        );
        if hecha.is_none() {
            let minutos = Campo::entero(&de("min", &id), "Minutos por prenda")
                .hasta(MILLON)
                .valor(
                    datos
                        .filter(|i| i.minutos > 0)
                        .map(|i| i.minutos.to_string())
                        .unwrap_or_default(),
                );
            let usar = Campo::boton(&de("usar", &id), "Usar sugerido").alineado();
            e.form
                .insertar(en + 1, vec![minutos.ancho(4.0), usar.ancho(3.34)]);
        }
        let mut botones = vec![Campo::boton(&de("fuera", &id), "Quitar esta prenda")];
        botones.insert(
            0,
            if hecha.is_none() {
                Campo::boton(&de("mas", &id), "Agregar material").con_borde()
            } else {
                Campo::boton(&de("hacer", &id), "Hay que confeccionarla")
            },
        );
        let fin = e.form.posicion("prenda").unwrap_or(en);
        e.form.insertar(fin, botones);
        e.items.borrow_mut().push(Item {
            id: id.clone(),
            modelo: datos.and_then(|i| i.modelo_id.clone()),
            hecha,
            materiales: Vec::new(),
        });
        self.ayuda_hecha(e, &id);
        // Lo que sigue igual que en el modelo se ajusta con la cantidad de prendas.
        let modelo = datos
            .and_then(|i| i.modelo_id.as_deref())
            .and_then(|m| self.leer(|t| t.modelo(m)).flatten());
        for m in datos.iter().flat_map(|i| &i.materiales) {
            let cuantas = datos.map_or(1, |i| i.cantidad);
            let por_prenda = modelo
                .iter()
                .flat_map(|x| &x.materiales)
                .find(|x| {
                    x.articulo_id == m.articulo_id
                        && x.cantidad.saturating_mul(cuantas) == m.cantidad
                })
                .map(|x| x.cantidad);
            self.agregar_material(e, &id, Some(m), por_prenda);
        }
    }

    fn agregar_material(
        self: &Rc<Self>,
        e: &Editor,
        item: &str,
        datos: Option<&MaterialEditable>,
        por_prenda: Option<i64>,
    ) {
        let id = datos.map_or_else(clave, |m| m.id.clone());
        let articulo = datos.and_then(|m| self.leer(|t| t.articulo(&m.articulo_id)).flatten());
        let unidad = articulo
            .as_ref()
            .map(|a| a.unidad.clone())
            .unwrap_or_default();
        let mut material = Campo::buscador(
            &de("mat", &id),
            "Material",
            self.fuente_articulos(TipoArticulo::Material),
        )
        .obligatorio();
        if let Some(a) = &articulo {
            material = material.elegido(&a.id, &a.nombre);
        }
        let cantidad = Campo::cantidad(&de("matc", &id), "Cantidad total", &unidad)
            .positivo()
            .valor(
                datos
                    .map(|m| cantidad_campo(m.cantidad))
                    .unwrap_or_default(),
            );
        let ella = Campo::casilla(
            &de("mate", &id),
            "La trae ella",
            datos.is_some_and(|m| m.aporta_clienta),
        );
        let quitar = Campo::boton(&de("matx", &id), "Quitar");
        let en = e.form.posicion(&de("mas", item)).unwrap_or(0);
        e.form.insertar(
            en,
            vec![
                material.ancho(2.5),
                cantidad.ancho(1.7),
                ella.alineado().ancho(1.6),
                quitar.alineado().ancho(1.5),
            ],
        );
        if let Some(a) = &articulo {
            e.form
                .ayuda(&de("mat", &id), &disponible(a.disponible, &a.unidad));
        }
        if let Some(i) = e.items.borrow_mut().iter_mut().find(|i| i.id == item) {
            i.materiales.push(Material { id, por_prenda });
        }
    }

    /// Quita del formulario los materiales y el tiempo de un ítem.
    fn vaciar_item(e: &Editor, item: &str) {
        let materiales = e
            .items
            .borrow_mut()
            .iter_mut()
            .find(|i| i.id == item)
            .map(|i| std::mem::take(&mut i.materiales))
            .unwrap_or_default();
        for m in materiales {
            e.form.quitar_fila(&de("mat", &m.id));
        }
    }

    fn poner_modelo(self: &Rc<Self>, e: &Editor, item: &str, modelo: &str) {
        let Some(m) = self.leer(|t| t.modelo(modelo)).flatten() else {
            return;
        };
        self.volver_a_confeccionar(e, item);
        Self::vaciar_item(e, item);
        if let Some(i) = e.items.borrow_mut().iter_mut().find(|i| i.id == item) {
            i.modelo = Some(m.id.clone());
        }
        e.form.poner(&de("que", item), &m.nombre);
        if m.precio > 0 {
            e.form.poner(&de("precio", item), &m.precio.to_string());
        }
        e.form.poner(
            &de("min", item),
            &if m.minutos > 0 {
                m.minutos.to_string()
            } else {
                String::new()
            },
        );
        let cuantas = e.form.entero(&de("cant", item)).unwrap_or(1);
        for x in &m.materiales {
            let datos = MaterialEditable {
                id: clave(),
                articulo_id: x.articulo_id.clone(),
                cantidad: x.cantidad.saturating_mul(cuantas),
                aporta_clienta: false,
            };
            self.agregar_material(e, item, Some(&datos), Some(x.cantidad));
        }
    }

    fn poner_prenda(self: &Rc<Self>, e: &Editor, item: &str, prenda: &str) {
        let Some(a) = self.leer(|t| t.articulo(prenda)).flatten() else {
            return;
        };
        Self::vaciar_item(e, item);
        e.form.quitar_fila(&de("min", item));
        Self::poner_botones(e, item, true);
        if let Some(i) = e.items.borrow_mut().iter_mut().find(|i| i.id == item) {
            i.hecha = Some(a.id.clone());
            i.modelo = None;
        }
        e.form.poner(&de("que", item), &a.nombre);
        self.ayuda_hecha(e, item);
        if a.precio_venta > 0 {
            e.form
                .poner(&de("precio", item), &a.precio_venta.to_string());
        }
    }

    /// Una prenda del stock pasa a ser por confeccionar: recupera tiempo y materiales.
    fn volver_a_confeccionar(self: &Rc<Self>, e: &Editor, item: &str) {
        let era_hecha = e
            .items
            .borrow_mut()
            .iter_mut()
            .find(|i| i.id == item)
            .is_some_and(|i| i.hecha.take().is_some());
        if !era_hecha {
            return;
        }
        let en = e.form.posicion(&de("que", item)).unwrap_or(0) + 1;
        e.form.insertar(
            en,
            vec![
                Campo::entero(&de("min", item), "Minutos por prenda")
                    .hasta(MILLON)
                    .ancho(4.0),
                Campo::boton(&de("usar", item), "Usar sugerido")
                    .alineado()
                    .ancho(3.34),
            ],
        );
        Self::poner_botones(e, item, false);
    }

    /// Los botones al pie de una prenda, según sea del stock o por confeccionar.
    fn poner_botones(e: &Editor, item: &str, hecha: bool) {
        let primero = if hecha {
            Campo::boton(&de("hacer", item), "Hay que confeccionarla")
        } else {
            Campo::boton(&de("mas", item), "Agregar material").con_borde()
        };
        if let Some(en) = e.form.posicion(&de("fuera", item)) {
            e.form.quitar_fila(&de("fuera", item));
            e.form.insertar(
                en,
                vec![
                    primero,
                    Campo::boton(&de("fuera", item), "Quitar esta prenda"),
                ],
            );
        }
    }
    /// Recuerda bajo el nombre que esa prenda sale del inventario.
    fn ayuda_hecha(self: &Rc<Self>, e: &Editor, item: &str) {
        let prenda = e
            .items
            .borrow()
            .iter()
            .find(|i| i.id == item)
            .and_then(|i| i.hecha.clone());
        if let Some(a) = prenda.and_then(|p| self.leer(|t| t.articulo(&p)).flatten()) {
            let texto = format!(
                "Ya hecha, sale del inventario. Hay {}",
                con_unidad(a.existencia, &a.unidad)
            );
            e.form.ayuda(&de("que", item), &texto);
        }
    }

    // ---------- Lo que ella hace en el formulario ----------

    pub(crate) fn editor_cambiado(self: &Rc<Self>, e: &Rc<Editor>, id: &str) {
        let (campo, clave) = partes(id);
        match campo {
            "que" => match e.form.id_elegido(id) {
                Some(x) => match partes(&x) {
                    ("modelo", m) => self.poner_modelo(e, clave, m),
                    ("prenda", p) => self.poner_prenda(e, clave, p),
                    _ => {}
                },
                // Cambiar la descripción no cambia de dónde sale la prenda: para eso está el botón.
                None => self.ayuda_hecha(e, clave),
            },
            "cant" => {
                if let Some(n) = e.form.entero(id) {
                    let items = e.items.borrow();
                    for m in items
                        .iter()
                        .filter(|i| i.id == clave)
                        .flat_map(|i| &i.materiales)
                    {
                        if let Some(c) = m.por_prenda {
                            e.form
                                .poner(&de("matc", &m.id), &cantidad_campo(c.saturating_mul(n)));
                        }
                    }
                }
            }
            "mat" => {
                if let Some(a) = e
                    .form
                    .id_elegido(id)
                    .and_then(|a| self.leer(|t| t.articulo(&a)).flatten())
                {
                    e.form.unidad(&de("matc", clave), &a.unidad);
                }
            }
            "matc" => {
                for m in e
                    .items
                    .borrow_mut()
                    .iter_mut()
                    .flat_map(|i| &mut i.materiales)
                {
                    if m.id == clave {
                        m.por_prenda = None;
                    }
                }
            }
            // También al borrarlo: rellenarlo mientras escribe mezclaría las dos cifras.
            "anticipo" => e.anticipo_fijo.set(true),
            _ => {}
        }
        self.recalcular(e);
    }

    pub(crate) fn editor_accion(self: &Rc<Self>, e: &Rc<Editor>, id: &str) {
        let (accion, clave) = partes(id);
        match accion {
            "prenda" => self.agregar_item(e, None),
            "hacer" => self.volver_a_confeccionar(e, clave),
            "sugerido" => e.anticipo_fijo.set(false),
            "mas" => self.agregar_material(e, clave, None, None),
            "matx" => {
                for i in e.items.borrow_mut().iter_mut() {
                    i.materiales.retain(|m| m.id != clave);
                }
                e.form.quitar_fila(id);
            }
            "fuera" => {
                Self::vaciar_item(e, clave);
                e.items.borrow_mut().retain(|i| i.id != clave);
                for campo in ["que", "min", "fuera"] {
                    e.form.quitar_fila(&de(campo, clave));
                }
            }
            "usar" => {
                let sugerido = e
                    .items
                    .borrow()
                    .iter()
                    .find(|i| i.id == clave)
                    .and_then(|i| self.sugerido(e, i));
                match sugerido {
                    Some(p) => {
                        e.form.poner(&de("precio", clave), &p.to_string());
                    }
                    None => self.avisar(
                        if e.ajustes.borrow().valor_hora == 0 {
                            "Pon primero el valor de tu hora en Ajustes"
                        } else {
                            "Escribe los minutos de trabajo para calcular un precio"
                        },
                        None,
                    ),
                }
            }
            _ => {}
        }
        self.recalcular(e);
    }

    // ---------- La cuenta ----------

    /// Costo de los materiales que pone ella para estos ítems, al precio de hoy.
    fn costo_items<'a>(self: &Rc<Self>, e: &Editor, items: impl Iterator<Item = &'a Item>) -> i64 {
        let lineas: Vec<CantidadArticulo> = items
            .flat_map(|i| &i.materiales)
            .filter(|m| !e.form.marcada(&de("mate", &m.id)))
            .filter_map(|m| {
                Some(CantidadArticulo {
                    articulo_id: e.form.id_elegido(&de("mat", &m.id))?,
                    cantidad: e.form.cantidad(&de("matc", &m.id))?,
                })
            })
            .collect();
        if lineas.is_empty() {
            0
        } else {
            self.leer(|t| t.costo_materiales(&lineas)).unwrap_or(0)
        }
    }
    /// Precio sugerido para cada unidad de un ítem. `None` si no hay de qué calcularlo.
    fn sugerido(self: &Rc<Self>, e: &Editor, i: &Item) -> Option<i64> {
        if e.ajustes.borrow().valor_hora == 0 {
            return None;
        }
        let cuantas = e.form.entero(&de("cant", &i.id)).filter(|n| *n > 0)?;
        let minutos = e
            .form
            .entero(&de("min", &i.id))
            // Sin el tiempo, el precio saldría muy por debajo de lo que vale.
            .filter(|m| *m > 0)?
            .saturating_mul(cuantas);
        let costo = self.costo_items(e, std::iter::once(i));
        let total = precio_sugerido(
            costo,
            minutos,
            e.ajustes.borrow().valor_hora,
            e.ajustes.borrow().margen,
        );
        (total > 0).then(|| dividir_hacia_arriba(i128::from(total), i128::from(cuantas)))
    }
    fn lineas(e: &Editor) -> Vec<LineaPrecio> {
        e.items
            .borrow()
            .iter()
            .map(|i| LineaPrecio {
                cantidad: e.form.entero(&de("cant", &i.id)).unwrap_or(0),
                precio_unitario: e.form.dinero(&de("precio", &i.id)).unwrap_or(0),
                es_prenda_hecha: i.hecha.is_some(),
            })
            .collect()
    }

    fn recalcular(self: &Rc<Self>, e: &Editor) {
        let lineas = Self::lineas(e);
        let total = precio_total(&lineas);
        let sugerido = anticipo_sugerido(&lineas, e.ajustes.borrow().anticipo_pct);
        if !e.anticipo_fijo.get() {
            e.form.poner(
                "anticipo",
                &if sugerido > 0 {
                    sugerido.to_string()
                } else {
                    String::new()
                },
            );
        }
        let anticipo = e.form.dinero("anticipo").unwrap_or(0);
        // Si ella puso otro, se ofrece volver al sugerido debajo del campo.
        let ofrecer = e.anticipo_fijo.get() && anticipo != sugerido;
        if ofrecer && !e.form.existe("sugerido") {
            let en = e.form.posicion("anticipo").map_or(0, |f| f + 1);
            e.form.insertar(en, vec![Campo::boton("sugerido", "")]);
        } else if !ofrecer && e.form.existe("sugerido") {
            e.form.quitar_fila("sugerido");
        }
        if ofrecer {
            e.form.rotular(
                "sugerido",
                &format!("Usar el sugerido, {}", pesos(sugerido)),
            );
        }

        let items = e.items.borrow();
        let costo = self.costo_items(e, items.iter());
        let minutos: i64 = items
            .iter()
            .filter(|i| i.hecha.is_none())
            .map(|i| {
                e.form
                    .entero(&de("min", &i.id))
                    .unwrap_or(0)
                    .saturating_mul(e.form.entero(&de("cant", &i.id)).unwrap_or(0))
            })
            .fold(0, i64::saturating_add);
        for i in items.iter().filter(|i| i.hecha.is_none()) {
            let min = e
                .form
                .entero(&de("min", &i.id))
                .filter(|m| *m >= 60)
                .map(|m| format!("Son {}", duracion(m)));
            e.form.ayuda(&de("min", &i.id), &min.unwrap_or_default());
            let texto = self.sugerido(e, i).map_or_else(
                || "Usar sugerido".to_string(),
                |p| format!("Usar sugerido, {}", pesos(p)),
            );
            e.form.rotular(&de("usar", &i.id), &texto);
        }
        drop(items);

        let linea = |t: &str, apoyo: String, derecha: String| LineaDetalle {
            titulo: t.into(),
            apoyo: apoyo.into(),
            derecha: derecha.into(),
            aviso: "".into(),
        };
        let mut cuenta = Vec::new();
        if costo > 0 {
            cuenta.push(linea(
                "Materiales",
                "A lo que te cuestan hoy".into(),
                pesos(costo),
            ));
        }
        if minutos > 0 && e.ajustes.borrow().valor_hora > 0 {
            let vale = precio_sugerido(0, minutos, e.ajustes.borrow().valor_hora, 0);
            cuenta.push(linea(
                "Tu tiempo",
                format!(
                    "{} a {} la hora",
                    duracion(minutos),
                    pesos(e.ajustes.borrow().valor_hora)
                ),
                pesos(vale),
            ));
        }
        if minutos > 0 && e.ajustes.borrow().valor_hora == 0 {
            cuenta.push(linea(
                "Tu tiempo",
                "Pon el valor de tu hora en Ajustes para sugerirte un precio".into(),
                duracion(minutos),
            ));
        }
        let precio = precio_sugerido(
            costo,
            minutos,
            e.ajustes.borrow().valor_hora,
            e.ajustes.borrow().margen,
        );
        if precio > 0 && minutos > 0 && e.ajustes.borrow().valor_hora > 0 {
            cuenta.push(linea(
                "Precio sugerido",
                format!("Con {} % de margen", e.ajustes.borrow().margen),
                pesos(precio),
            ));
        }
        cuenta.push(linea("Total del pedido", String::new(), pesos(total)));
        let como = if e.anticipo_fijo.get() {
            String::new()
        } else {
            format!(
                "{} % de lo que hay que hacer",
                e.ajustes.borrow().anticipo_pct
            )
        };
        cuenta.push(linea(
            "Anticipo",
            if anticipo > 0 {
                como
            } else {
                "No le pides".into()
            },
            pesos(anticipo),
        ));
        let queda = total.saturating_sub(e.form.dinero("pagado").unwrap_or(0));
        if queda != total {
            cuenta.push(linea(
                if queda >= 0 {
                    "Quedará por cobrar"
                } else {
                    "Quedará a su favor"
                },
                String::new(),
                dinero(queda.saturating_abs()),
            ));
        }
        let aviso = if total > 0 && costo > total {
            "El precio no alcanza a cubrir los materiales."
        } else if anticipo > total {
            "El anticipo es mayor que el precio."
        } else {
            ""
        };
        self.ver(|v| {
            let p = global::<Pedidos>(v);
            p.set_cuenta(modelo(cuenta));
            p.set_aviso_form(aviso.into());
        });
    }

    // ---------- Guardar y salir ----------

    fn reunir(e: &Editor, clienta_id: String) -> PedidoEditable {
        let items = e
            .items
            .borrow()
            .iter()
            .map(|i| ItemEditable {
                id: i.id.clone(),
                descripcion: e.form.texto(&de("que", &i.id)),
                modelo_id: i.modelo.clone(),
                prenda_id: i.hecha.clone(),
                cantidad: e.form.entero(&de("cant", &i.id)).unwrap_or(1),
                precio_unitario: e.form.dinero(&de("precio", &i.id)).unwrap_or(0),
                minutos: e.form.entero(&de("min", &i.id)).unwrap_or(0),
                materiales: i
                    .materiales
                    .iter()
                    .filter_map(|m| {
                        Some(MaterialEditable {
                            id: m.id.clone(),
                            articulo_id: e.form.id_elegido(&de("mat", &m.id))?,
                            cantidad: e.form.cantidad(&de("matc", &m.id))?,
                            aporta_clienta: e.form.marcada(&de("mate", &m.id)),
                        })
                    })
                    .collect(),
            })
            .collect();
        PedidoEditable {
            id: e.pedido.clone(),
            clienta_id,
            anticipo: e.form.dinero("anticipo").unwrap_or(0),
            entrega: e.form.fecha("entrega"),
            notas: e.form.texto("notas"),
            items,
        }
    }

    /// Un ítem cuyo subtotal pasa del tope.
    fn item_enorme(e: &Editor) -> Option<String> {
        let items = e.items.borrow();
        let mut pares = items.iter().zip(Self::lineas(e));
        pares
            .find(|(_, l)| {
                l.cantidad
                    .checked_mul(l.precio_unitario)
                    .is_none_or(|s| s > TOPE)
            })
            .map(|(i, _)| i.id.clone())
    }

    pub(crate) fn guardar_editor(self: &Rc<Self>, e: &Rc<Editor>) {
        if !e.form.validar() {
            self.avisar("Falta algo: mira los campos marcados en rojo", None);
            return;
        }
        if e.items.borrow().is_empty() {
            self.avisar("Agrega al menos una prenda", None);
            return;
        }
        if let Some(id) = Self::item_enorme(e) {
            e.form
                .error(&de("precio", &id), "El total es demasiado grande");
            self.avisar("Revisa la cantidad y el precio", None);
            return;
        }
        let elegida = e.form.id_elegido("clienta").unwrap_or_default();
        // Una clienta nueva se crea con el pedido. Su id es fijo en el editor para que un
        // segundo intento no cree otra.
        let nueva = elegida.strip_prefix("nueva-").map(|nombre| Clienta {
            id: e.clienta_nueva.clone(),
            nombre: nombre.into(),
            ..Clienta::default()
        });
        let clienta_id = nueva.as_ref().map_or(elegida.clone(), |c| c.id.clone());
        let p = Self::reunir(e, clienta_id);
        if let Some((estado, base)) = &e.base {
            match self.leer(|t| t.detalle_pedido(&e.pedido)) {
                // Guardarlo lo crearía de nuevo, como presupuesto y sin sus pagos.
                Some(None) => {
                    self.avisar(YA_NO_ESTA, None);
                    return;
                }
                Some(Some(d)) if d.resumen.estado != *estado || d.editable() != *base => {
                    self.pedido_cambiado(e, p, nueva);
                    return;
                }
                _ => {}
            }
        }
        self.guardar_pedido_editado(e, p, nueva);
    }

    /// Mientras lo editaba llegaron cambios: ella elige, sin que se pise nada en silencio.
    fn pedido_cambiado(
        self: &Rc<Self>,
        e: &Rc<Editor>,
        mio: PedidoEditable,
        nueva: Option<Clienta>,
    ) {
        // Las dos salidas son una opción, con la que no pierde nada ya marcada: así Enter
        // nunca descarta lo que ella escribió.
        let form = self.formulario(vec![vec![Campo::segmentos(
            "salida",
            "",
            &[
                "Guardar lo que cambié, sin borrar lo que llegó",
                "Descartar lo mío y ver lo del celular",
            ],
            0,
        )]]);
        let e = e.clone();
        self.abrir(
            Dialogo::new(
                "Este pedido cambió en el celular",
                form,
                "Continuar",
                move |app, f| {
                    if f.segmento("salida") == 1 {
                        app.cerrar_editor();
                        return Tras::Cerrar;
                    }
                    let Some(Some(d)) = app.leer(|t| t.detalle_pedido(&e.pedido)) else {
                        app.avisar(YA_NO_ESTA, None);
                        return Tras::Cerrar;
                    };
                    let junto = e.base_form.borrow().as_ref().map_or_else(
                        || mio.clone(),
                        |base| mezcla::pedido(base, &mio, &d.editable()),
                    );
                    app.guardar_pedido_editado(&e, junto, nueva.clone());
                    Tras::Cerrar
                },
            )
            .volver("Seguir editando")
            .texto("Llegaron cambios mientras lo editabas."),
        );
    }

    fn guardar_pedido_editado(
        self: &Rc<Self>,
        e: &Rc<Editor>,
        p: PedidoEditable,
        nueva: Option<Clienta>,
    ) {
        let confirma = e.nuevo && !e.form.marcada("presupuesto");
        let pagado = if e.nuevo {
            e.form.dinero("pagado").unwrap_or(0)
        } else {
            0
        };
        let hoy = self.hoy();
        *self.pedido.borrow_mut() = Some(p.id.clone());
        // Los tres pasos se pueden repetir sin duplicar: usan claves fijas del editor.
        let guardar = {
            let (p, nueva, clave_pago) = (p.clone(), nueva.clone(), e.clave_pago.clone());
            move |t: &mut nucleo::Taller| {
                if let Some(c) = &nueva {
                    t.guardar_clienta(c)?;
                }
                t.guardar_pedido(&p)?;
                if confirma {
                    t.cambiar_estado(&p.id, Estado::Confirmado, &[], false, hoy)?;
                }
                if pagado > 0 {
                    t.pagar(&clave_pago, &p.id, pagado, hoy, false)?;
                }
                Ok(())
            }
        };
        let r = self.intentar(
            if e.nuevo {
                "Pedido guardado"
            } else {
                "Cambios guardados"
            },
            None,
            &guardar,
        );
        match r {
            Ok(()) => self.cerrar_editor(),
            // No es un bloqueo: se ofrece aquí mismo el paso que falta.
            Err(Error::DatoInvalido(ENTREGADO)) => self.preguntar(
                "El pedido ya se entregó",
                "Para cambiar sus prendas tiene que volver a Listo. Se guardan tus cambios y después lo entregas otra vez.",
                "Volver a Listo y guardar",
                false,
                move |app| {
                    let bien = app.escribir("Cambios guardados. El pedido volvió a Listo", None, |t| {
                        t.cambiar_estado(&p.id, Estado::Listo, &[], false, hoy)?;
                        guardar(t)
                    });
                    if bien {
                        app.ver(|v| global::<Pedidos>(v).set_filtro(0));
                        app.cerrar_editor();
                    }
                },
            ),
            Err(e) => self.informar(&e),
        }
    }
    pub(crate) fn salir_editor(self: &Rc<Self>) {
        let Some(e) = self.editor_actual() else {
            return;
        };
        if e.form.huella() == *e.al_abrir.borrow() {
            self.cerrar_editor();
            return;
        }
        // Un intento de guardar pudo fallar a mitad de camino.
        let a_medias =
            e.nuevo && matches!(self.leer(|t| t.detalle_pedido(&e.pedido)), Some(Some(_)));
        self.preguntar(
            "¿Salir sin guardar?",
            if a_medias {
                "El pedido quedó en la lista, pero sin terminar de guardar. Se perderá lo que falta."
            } else {
                "Se perderá lo que escribiste en este pedido."
            },
            "Salir sin guardar",
            true,
            App::cerrar_editor,
        );
    }
    fn cerrar_editor(self: &Rc<Self>) {
        self.editor.borrow_mut().take();
        self.ver(|v| global::<Pedidos>(v).set_editando(false));
        self.refrescar();
    }

    // ---------- Buscadores, también para los diálogos de otras pantallas ----------

    /// Clientas por nombre o teléfono. Con `crear`, la última opción es crear una nueva;
    /// su identificador es `nueva-<nombre>`.
    pub(crate) fn fuente_clientas(self: &Rc<Self>, crear: bool) -> Fuente {
        let yo = Rc::downgrade(self);
        Rc::new(move |texto| {
            let Some(app) = yo.upgrade() else {
                return Vec::new();
            };
            let mut lista: Vec<Hallazgo> = app
                .leer(|t| t.clientas(texto))
                .unwrap_or_default()
                .into_iter()
                .filter(|c| !c.archivada)
                .take(5)
                .map(|c| Hallazgo {
                    id: c.id,
                    texto: c.nombre,
                    detalle: c.telefono,
                })
                .collect();
            let existe = lista
                .iter()
                .any(|h| h.texto.to_lowercase() == texto.to_lowercase());
            if crear && !existe && texto.chars().any(char::is_alphabetic) {
                lista.push(Hallazgo {
                    id: format!("nueva-{texto}"),
                    texto: texto.into(),
                    detalle: "Clienta nueva".into(),
                });
            }
            lista
        })
    }
    pub(crate) fn fuente_articulos(self: &Rc<Self>, tipo: TipoArticulo) -> Fuente {
        let yo = Rc::downgrade(self);
        Rc::new(move |texto| {
            let Some(app) = yo.upgrade() else {
                return Vec::new();
            };
            app.leer(|t| t.articulos(Some(tipo), false, texto))
                .unwrap_or_default()
                .into_iter()
                .take(6)
                .map(|a| Hallazgo {
                    detalle: disponible(a.disponible, &a.unidad),
                    id: a.id,
                    texto: a.nombre,
                })
                .collect()
        })
    }
    /// Modelos guardados y prendas ya hechas.
    fn fuente_prendas(self: &Rc<Self>) -> Fuente {
        let yo = Rc::downgrade(self);
        Rc::new(move |texto| {
            let Some(app) = yo.upgrade() else {
                return Vec::new();
            };
            let busca = super::textos::sin_tildes(texto);
            let mut prendas = app
                .leer(|t| t.articulos(Some(TipoArticulo::Prenda), false, texto))
                .unwrap_or_default();
            // Las que no quedan también se pueden elegir: la app avisa, no impide.
            prendas.sort_by_key(|a| a.disponible <= 0);
            let mut lista: Vec<Hallazgo> = prendas
                .into_iter()
                .take(3)
                .map(|a| Hallazgo {
                    id: format!("prenda-{}", a.id),
                    detalle: if a.disponible > 0 {
                        format!("Ya hecha, hay {}", con_unidad(a.disponible, &a.unidad))
                    } else {
                        "Ya hecha, no queda disponible".into()
                    },
                    texto: a.nombre,
                })
                .collect();
            lista.extend(
                app.leer(|t| t.modelos(false))
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|m| super::textos::sin_tildes(&m.nombre).contains(&busca))
                    .take(3)
                    .map(|m| Hallazgo {
                        id: format!("modelo-{}", m.id),
                        detalle: "Modelo guardado".into(),
                        texto: m.nombre,
                    }),
            );
            lista
        })
    }
}
