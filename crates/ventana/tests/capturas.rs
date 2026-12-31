//! Dibuja cada pantalla sin abrir ventanas y guarda la imagen en `target/capturas`.
//! `CAPTURAS=1 cargo test -p ventana --test capturas` guarda los PNG; sin eso solo comprueba que se dibuja.
#![allow(clippy::unwrap_used)]

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, ModelRc, PhysicalSize, PlatformError, SharedString, VecModel};
use std::{path::PathBuf, rc::Rc};
use ventana::interfaz::*;

struct SinVentana(Rc<MinimalSoftwareWindow>);
impl Platform for SinVentana {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

fn m<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}
fn s(t: &str) -> SharedString {
    t.into()
}

fn guardar(v: &Principal, nombre: &str) {
    slint::platform::update_timers_and_animations();
    std::thread::sleep(std::time::Duration::from_millis(260));
    slint::platform::update_timers_and_animations();
    let b = v.window().take_snapshot().unwrap();
    // La barra lateral siempre se dibuja: solo cuenta lo que está a su derecha.
    let ancho = b.width() as usize;
    let primero = b.as_slice()[ancho - 1];
    assert!(
        b.as_slice()
            .chunks(ancho)
            .any(|fila| fila[178..].iter().any(|p| *p != primero)),
        "{nombre} quedó en blanco"
    );
    if std::env::var_os("CAPTURAS").is_none() {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/capturas");
    std::fs::create_dir_all(&dir).unwrap();
    let f = std::fs::File::create(dir.join(format!("{nombre}.png"))).unwrap();
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), b.width(), b.height());
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header()
        .unwrap()
        .write_image_data(b.as_bytes())
        .unwrap();
}

fn fila(titulo: &str, derecha: &str, apoyo: &str, aviso: &str, paso: i32) -> FilaLista {
    FilaLista {
        id: s(titulo),
        titulo: s(titulo),
        derecha: s(derecha),
        apoyo: s(apoyo),
        aviso: s(aviso),
        paso,
        descripcion_paso: s(""),
    }
}
fn suceso(titulo: &str, apoyo: &str, derecha: &str, tipo: i32, anulado: bool) -> FilaSuceso {
    FilaSuceso {
        id: s(titulo),
        tipo,
        titulo: s(titulo),
        apoyo: s(apoyo),
        derecha: s(derecha),
        anulado,
        se_deshace: !anulado,
        se_corrige: !anulado,
    }
}
fn linea(titulo: &str, apoyo: &str, derecha: &str, aviso: &str) -> LineaDetalle {
    LineaDetalle {
        titulo: s(titulo),
        apoyo: s(apoyo),
        derecha: s(derecha),
        aviso: s(aviso),
    }
}
fn cifra(etiqueta: &str, valor: &str, alerta: bool) -> Cifra {
    Cifra {
        etiqueta: s(etiqueta),
        valor: s(valor),
        alerta,
    }
}
fn campo(clase: ClaseCampo, etiqueta: &str, valor: &str, ayuda: &str, ancho: f32) -> CampoForm {
    CampoForm {
        clase,
        etiqueta: s(etiqueta),
        valor: s(valor),
        ayuda: s(ayuda),
        ancho,
        ..Default::default()
    }
}
fn f(campos: Vec<CampoForm>) -> FilaForm {
    FilaForm {
        campos: m(campos),
        ..Default::default()
    }
}

fn llenar(v: &Principal) {
    let pedidos = vec![
        fila(
            "Carolina Muñoz",
            "$25.000",
            "Vestido de lino, atrasado 2 días",
            "Falta anticipo",
            1,
        ),
        fila("Fernanda Rojas", "$0", "2 blusas, mañana", "", 3),
        fila(
            "María José Contreras de la Fuente",
            "$1.250.000",
            "Uniformes para colegio con bordado, vie 8 ene",
            "",
            2,
        ),
        fila(
            "Ana Soto",
            "$18.000",
            "Arreglo de basta, sin fecha",
            "Revisar",
            1,
        ),
        fila(
            "Paula Díaz",
            "$40.000",
            "Abrigo de paño, lun 18 ene",
            "",
            -1,
        ),
    ];
    let p = v.global::<Pedidos>();
    p.set_lista(m(pedidos.clone()));
    p.set_elegido(0);
    p.set_hay_detalle(true);
    p.set_detalle(DetallePedido {
        clienta: s("Carolina Muñoz"),
        resumen: s("Entrega 22 dic, atrasado 2 días"),
        paso: 1,
        saldo: s("$50.000"),
        saldo_etiqueta: s("por cobrar"),
        total: s("$50.000"),
        pagado: s("$0"),
        anticipo: s("$25.000"),
        texto_anticipo: s("Falta el anticipo de $25.000"),
        notas: s("Quiere el escote un poco más cerrado."),
        accion_principal: s("Recibí el anticipo"),
        segunda_accion: s("Empezar a confeccionar"),
        puede_pagar: true,
        puede_volver: true,
        puede_cancelar: true,
        ..Default::default()
    });
    p.set_items(m(vec![linea(
        "Vestido de lino con forro",
        "1 × $50.000, 4 h de trabajo",
        "$50.000",
        "",
    )]));
    p.set_materiales(m(vec![
        linea("Lino crudo", "Disponible 1,2 m", "2,5 m", "Faltan 1,3 m"),
        linea("Cierre invisible", "Disponible 12", "1", ""),
    ]));
    p.set_movimientos(m(vec![
        suceso("Anticipo", "20 dic", "$25.000", 0, false),
        suceso("Pago", "18 dic, anulado", "$2.500", 0, true),
    ]));
    p.set_titulo_form(s("Nuevo pedido"));
    p.set_form(m(vec![
        f(vec![CampoForm {
            opciones: m(vec![
                Opcion {
                    texto: s("Carolina Muñoz"),
                    detalle: s("9 8765 4321"),
                },
                Opcion {
                    texto: s("Crear «Caro»"),
                    detalle: s(""),
                },
            ]),
            ..campo(ClaseCampo::Buscador, "Clienta", "Caro", "", 1.0)
        }]),
        f(vec![campo(ClaseCampo::Seccion, "Prendas", "", "", 1.0)]),
        f(vec![
            campo(ClaseCampo::Campo, "Qué es", "Vestido de lino", "", 3.0),
            campo(ClaseCampo::Campo, "Cantidad", "1", "", 1.0),
            campo(
                ClaseCampo::Campo,
                "Precio de cada una",
                "50000",
                "= $50.000",
                2.0,
            ),
        ]),
        f(vec![
            campo(
                ClaseCampo::Buscador,
                "Material",
                "Lino crudo",
                "Disponible 1,2 m",
                3.0,
            ),
            CampoForm {
                error: s("Escribe una cantidad, por ejemplo 1,5"),
                ..campo(ClaseCampo::Campo, "Cantidad", "dos", "", 2.0)
            },
            CampoForm {
                pista: s("alineado"),
                ..campo(ClaseCampo::Boton, "Quitar", "", "", 1.0)
            },
        ]),
        f(vec![campo(
            ClaseCampo::Casilla,
            "La tela la trae ella",
            "",
            "",
            1.0,
        )]),
        f(vec![campo(
            ClaseCampo::Boton,
            "Agregar material",
            "",
            "",
            1.0,
        )]),
        f(vec![campo(ClaseCampo::Parrafo, "Notas", "", "", 1.0)]),
    ]));
    p.set_cuenta(m(vec![
        linea("Materiales", "Al costo de hoy", "$12.400", ""),
        linea("Tu tiempo", "4 h a $4.000", "$16.000", ""),
        linea("Precio sugerido", "Con 30 % de margen", "$36.920", ""),
        linea("Total del pedido", "", "$50.000", ""),
        linea("Anticipo", "La mitad", "$25.000", ""),
    ]));

    let i = v.global::<Inventario>();
    i.set_lista(m(vec![
        fila(
            "Lino crudo",
            "1,2 m",
            "Quedan 3,7 m, 2,5 m reservados",
            "Falta",
            0,
        ),
        fila("Hilo negro", "8 conos", "Nada reservado", "", 0),
    ]));
    i.set_elegido(0);
    i.set_hay_detalle(true);
    i.set_ficha(Ficha {
        titulo: s("Lino crudo"),
        resumen: s("Material, se mide en metros"),
        destacado: s("1,2 m"),
        destacado_etiqueta: s("disponible"),
        ..Default::default()
    });
    i.set_cifras(m(vec![
        cifra("Existencia", "3,7 m", false),
        cifra("Reservado", "2,5 m", false),
        cifra("Avisar bajo", "2 m", true),
        cifra("Costo por metro", "$4.960", false),
    ]));
    i.set_movimientos(m(vec![
        suceso("Compra", "18 dic, Feria de telas", "+3 m", 0, false),
        suceso("Se usó en Fernanda Rojas", "15 dic", "−1,3 m", 0, false),
    ]));

    let c = v.global::<Clientas>();
    c.set_lista(m(vec![
        fila(
            "Carolina Muñoz",
            "$50.000",
            "1 pedido abierto",
            "Falta anticipo",
            0,
        ),
        fila("Fernanda Rojas", "", "1 pedido abierto", "", 0),
    ]));
    c.set_elegido(0);
    c.set_hay_detalle(true);
    c.set_ficha(Ficha {
        titulo: s("Carolina Muñoz"),
        resumen: s("9 8765 4321"),
        notas: s("Prefiere que le escriban por la tarde."),
        destacado: s("$50.000"),
        destacado_etiqueta: s("por cobrar"),
        ..Default::default()
    });
    c.set_cifras(m(vec![
        cifra("Busto", "92 cm", false),
        cifra("Cintura", "74 cm", false),
    ]));
    c.set_pedidos(m(vec![pedidos[0].clone()]));

    let h = v.global::<Hoy>();
    h.set_fecha(s("Jueves 24 de diciembre"));
    h.set_secciones(m(vec![
        SeccionHoy {
            titulo: s("Por entregar"),
            clase: s("pedido"),
            filas: m(pedidos[..3].to_vec()),
        },
        SeccionHoy {
            titulo: s("Falta comprar"),
            clase: s("articulo"),
            filas: m(vec![fila(
                "Lino crudo",
                "faltan 1,3 m",
                "Para Carolina Muñoz",
                "",
                0,
            )]),
        },
    ]));

    let d = v.global::<Dinero>();
    d.set_mes(s("Diciembre 2026"));
    d.set_ganancia(s("$184.300"));
    d.set_caja(s("−$12.700"));
    d.set_por_hora(s("Son $6.100 por hora de trabajo."));
    d.set_desglose_ganancia(m(vec![
        cifra("Pedidos entregados", "$240.000", false),
        cifra("Materiales usados", "−$48.200", false),
        cifra("Gastos", "−$7.500", false),
    ]));
    d.set_desglose_caja(m(vec![
        cifra("Pagos de clientas", "$132.000", false),
        cifra("Compras de material", "−$144.700", false),
    ]));
    d.set_movimientos(m((0..30)
        .map(|n| {
            suceso(
                if n % 6 == 0 {
                    "Viernes 18 de diciembre"
                } else {
                    "Compra de Lino crudo"
                },
                "Feria de telas",
                "−$14.700",
                i32::from(n % 6 == 0),
                n == 2,
            )
        })
        .collect()));
    v.global::<Historial>().set_sucesos(d.get_movimientos());

    let a = v.global::<Ajustes>();
    a.set_valores(m(vec![
        cifra("Valor de tu hora", "$4.000", false),
        cifra("Margen sugerido", "30 %", false),
        cifra("Anticipo", "50 %", false),
        cifra("Avisar entregas con", "3 días", false),
    ]));
    a.set_version(s("0.1.0"));
    a.set_ultima_copia(s(
        "La última copia automática es de hoy. Se guardan las 14 más recientes.",
    ));
}

#[test]
fn todas_las_pantallas_se_dibujan() {
    let w = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(SinVentana(w.clone()))).unwrap();
    let v = Principal::new().unwrap();
    w.set_size(PhysicalSize::new(1180, 760));
    llenar(&v);
    v.show().unwrap();
    for (tema, nombre) in [
        (slint::language::ColorScheme::Light, "claro"),
        (slint::language::ColorScheme::Dark, "oscuro"),
    ] {
        v.global::<Palette>().set_color_scheme(tema);
        for (n, pantalla) in [
            "hoy",
            "pedidos",
            "inventario",
            "clientas",
            "dinero",
            "historial",
            "ajustes",
        ]
        .iter()
        .enumerate()
        {
            v.set_pantalla(n as i32);
            guardar(&v, &format!("{pantalla}-{nombre}"));
        }
        v.set_pantalla(1);
        v.global::<Pedidos>().set_editando(true);
        guardar(&v, &format!("editor-{nombre}"));
        v.global::<Pedidos>().set_editando(false);
        v.set_d_titulo(s("Registrar pago"));
        v.set_d_texto(s("Carolina Muñoz debe $50.000."));
        v.set_d_filas(m(vec![
            f(vec![
                campo(ClaseCampo::Campo, "Importe", "25000", "= $25.000", 1.0),
                campo(ClaseCampo::Campo, "Fecha", "24/12", "hoy", 1.0),
            ]),
            f(vec![campo(
                ClaseCampo::Casilla,
                "Lo recibí antes de usar la app",
                "",
                "",
                1.0,
            )]),
        ]));
        v.set_d_aceptar(s("Registrar"));
        v.set_d_cancelar(s("Cancelar"));
        v.global::<Capas>().set_actual(1);
        v.set_dialogo(true);
        guardar(&v, &format!("dialogo-{nombre}"));
        v.set_dialogo(false);
        v.global::<Capas>().set_actual(0);
    }
    v.set_aviso(s("Pago registrado"));
    v.set_aviso_deshacer(true);
    w.set_size(PhysicalSize::new(960, 600));
    guardar(&v, "minima");
}
