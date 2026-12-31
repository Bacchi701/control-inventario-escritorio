//! Datos feos pero reales: nombres largos y de una letra, importes de nueve cifras, listas
//! de 5.000, letra al doble y ventana mínima. Con `CAPTURAS=1` guarda las imágenes.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use chrono::{Days, Local};
use comun::abrir_con;
use nucleo::Taller;
use nucleo::calculo::Estado;
use nucleo::identificadores::nuevo;
use nucleo::repos::*;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, Model, PhysicalSize};
use std::time::Instant;
use ventana::interfaz::*;

const CLIENTAS: [(&str, &str); 8] = [
    (
        "María José de la Cruz y Fernández-Goyeneche",
        "+56 9 8765 4321, o al trabajo 2 2345 6789",
    ),
    ("J", ""),
    ("Aleksandra Wiśniewska-Kowalczyk", "9"),
    ("Seán O'Brien-Ó Súilleabháin", "9 1111 2222"),
    ("Đặng Thị Ngọc Hân", "9 3333 4444"),
    ("王秀英", "9 5555 6666"),
    (
        "🦊 Zorrita",
        "bartholomew.fitzgerald@northwind-industries-holdings.example.com",
    ),
    ("<b>Ana</b> &amp; \"Co\"", "9 7777 8888"),
];
const PRENDAS: [&str; 4] = [
    "Uniforme completo para colegio con bordado de insignia, falda tableada, blazer, dos poleras y corbata",
    "Basta",
    "Vestidodefiestaconpedreriahechoamanosinespacios",
    "Traje de cueca\ncon enagua",
];

fn llenar(t: &mut Taller) {
    let hoy = Local::now().date_naive();
    let tela = nuevo();
    t.guardar_articulo(&ArticuloEditable {
        id: tela.clone(),
        nombre: "Lino crudo importado de Bélgica, ancho 1,50 m, partida 2026-B, tono arena".into(),
        tipo: TipoArticulo::Material,
        unidad: "m".into(),
        minimo: 10_000,
        ..Default::default()
    })
    .unwrap();
    t.cargar_inicial(&nuevo(), &tela, 1_234_567_890, 987_654_321, hoy)
        .unwrap();
    let hilo = nuevo();
    t.guardar_articulo(&ArticuloEditable {
        id: hilo.clone(),
        nombre: "Hilo".into(),
        tipo: TipoArticulo::Material,
        unidad: "cono".into(),
        minimo: 1000,
        ..Default::default()
    })
    .unwrap();
    for (n, (nombre, telefono)) in CLIENTAS.iter().enumerate() {
        let c = Clienta {
            id: nuevo(),
            nombre: (*nombre).into(),
            telefono: (*telefono).into(),
            medidas: vec![Medida {
                nombre: "Contorno de brazo a la altura del codo con el brazo doblado".into(),
                valor: "32,5 cm relajado, 34 en tensión".into(),
            }],
            notas: "Prefiere tardes. ".repeat(60),
            ..Default::default()
        };
        t.guardar_clienta(&c).unwrap();
        let precio = if n % 2 == 0 { 123_456_789 } else { 1 };
        let p = PedidoEditable {
            id: nuevo(),
            clienta_id: c.id.clone(),
            anticipo: precio / 2,
            entrega: (n != 1).then(|| {
                hoy.checked_sub_days(Days::new(400))
                    .unwrap()
                    .checked_add_days(Days::new(n as u64 * 99))
                    .unwrap()
            }),
            notas: "Nota larga. ".repeat(40),
            items: (0..=n % 3)
                .map(|k| ItemEditable {
                    id: nuevo(),
                    descripcion: PRENDAS[(n + k) % 4].into(),
                    cantidad: if k == 0 { 1 } else { 40 },
                    precio_unitario: precio,
                    minutos: 100_000,
                    materiales: vec![
                        MaterialEditable {
                            id: nuevo(),
                            articulo_id: tela.clone(),
                            cantidad: 1_500,
                            aporta_clienta: false,
                        },
                        MaterialEditable {
                            id: nuevo(),
                            articulo_id: hilo.clone(),
                            cantidad: 12_345_678,
                            aporta_clienta: false,
                        },
                    ],
                    ..Default::default()
                })
                .collect(),
        };
        t.guardar_pedido(&p).unwrap();
        if n > 0 {
            t.cambiar_estado(&p.id, Estado::Confirmado, &[], false, hoy)
                .unwrap();
        }
        if n == 2 {
            // De más, para que quede a favor de la clienta.
            t.pagar(&nuevo(), &p.id, 999_999_999, hoy, false).unwrap();
        }
    }
    t.gastar(&nuevo(), 123_456_789, hoy, "Arriendo del taller de la calle principal, luz, agua, internet y gastos comunes de todo el año pasado y parte de este").unwrap();
    // Muchas filas para medir listas largas.
    let c = Clienta {
        id: nuevo(),
        nombre: "Carolina Muñoz".into(),
        ..Default::default()
    };
    t.guardar_clienta(&c).unwrap();
    for n in 0..1_000 {
        t.guardar_pedido(&PedidoEditable {
            id: nuevo(),
            clienta_id: c.id.clone(),
            entrega: hoy.checked_add_days(Days::new(n)),
            items: vec![ItemEditable {
                id: nuevo(),
                descripcion: format!("Blusa {n}"),
                cantidad: 1,
                precio_unitario: 12_500,
                ..Default::default()
            }],
            ..Default::default()
        })
        .unwrap();
    }
}

#[test]
fn nada_se_rompe_con_datos_extremos() {
    let p = abrir_con(llenar);
    let v = &p.v;
    let fotos = |nombre: &str| {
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
            v.invoke_ir(n as i32);
            p.foto(&format!("extremo-{nombre}-{pantalla}"));
        }
    };
    let g = v.global::<Pedidos>();
    v.invoke_ir(1);
    assert!(g.get_lista().row_count() > 1_000);
    let fila = g
        .get_lista()
        .iter()
        .position(|f| f.titulo.starts_with("Aleksandra"))
        .unwrap();
    g.invoke_elegir(fila as i32);
    g.set_elegido(fila as i32);
    let d = p.detalle();
    assert_eq!(d.saldo_etiqueta, "por cobrar");
    v.invoke_ir(2);
    v.global::<Inventario>().invoke_elegir(1);
    v.global::<Inventario>().set_elegido(1);
    v.invoke_ir(3);
    let c = v.global::<Clientas>();
    let fila = c
        .get_lista()
        .iter()
        .position(|f| f.titulo.starts_with("María José"))
        .unwrap();
    c.invoke_elegir(fila as i32);
    c.set_elegido(fila as i32);
    fotos("normal");

    // Un pedido enorme en el editor y sus diálogos.
    v.invoke_ir(1);
    p.pedido("editar");
    p.foto("extremo-normal-editor");
    v.global::<Formularios>().invoke_cerrar();
    assert!(!g.get_editando(), "sin cambios no debe preguntar");
    p.pedido("segunda");
    p.foto("extremo-normal-dialogo");
    v.global::<Formularios>().invoke_cerrar();

    p.w.set_size(PhysicalSize::new(960, 600));
    fotos("minima");
    v.global::<Palette>()
        .set_color_scheme(slint::language::ColorScheme::Dark);

    // Windows al 200 %: los mismos 960 × 600 lógicos con el doble de puntos.
    v.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });
    p.w.set_size(PhysicalSize::new(1920, 1200));
    fotos("doble");

    // Escribir en el buscador con mil pedidos no puede sentirse lento.
    v.invoke_ir(1);
    let desde = Instant::now();
    g.set_buscar("blusa 99".into());
    g.invoke_filtrar();
    let tarda = desde.elapsed();
    assert_eq!(g.get_lista().row_count(), 11, "99 y 990 a 999");
    println!("buscar entre {} pedidos: {} ms", 1_008, tarda.as_millis());
}

/// Las pantallas y diálogos que cambiaron después de la primera pasada.
#[test]
fn los_dialogos_aguantan_datos_extremos() {
    let hoy = Local::now().date_naive();
    let p = abrir_con(|t| {
        llenar(t);
        let prenda = nuevo();
        t.guardar_articulo(&ArticuloEditable {
            id: prenda.clone(),
            nombre: "Chaqueta de mezclilla con forro de polar y bordado en la espalda, talla XL"
                .into(),
            tipo: TipoArticulo::Prenda,
            unidad: "unidad".into(),
            precio_venta: 123_456_789,
            ..Default::default()
        })
        .unwrap();
        t.cargar_inicial(&nuevo(), &prenda, 1_000, 1, hoy).unwrap();
        let telas = t
            .articulos(Some(TipoArticulo::Material), false, "")
            .unwrap();
        t.guardar_modelo(&ModeloEditable {
            id: nuevo(),
            nombre: "Chaqueta de mezclilla con forro de polar y bordado en la espalda, talla XL"
                .into(),
            minutos: 999_999,
            precio: 1,
            archivado: false,
            materiales: (0..12)
                .map(|n| MaterialModeloEditable {
                    id: nuevo(),
                    articulo_id: telas[n % 2].id.clone(),
                    cantidad: 1_234_567,
                })
                .collect(),
        })
        .unwrap();
        t.guardar_clienta(&Clienta {
            id: nuevo(),
            nombre: "AAA con muchas medidas".into(),
            medidas: (0..20)
                .map(|n| Medida {
                    nombre: format!("Medida {n}"),
                    valor: "1".into(),
                })
                .collect(),
            ..Default::default()
        })
        .unwrap();
    });
    let v = &p.v;
    // Un mes de copias en este computador.
    let copias = p.dir.path().join("copias");
    std::fs::create_dir_all(&copias).unwrap();
    for n in 0..30_u64 {
        let f = hoy.checked_sub_days(Days::new(n)).unwrap();
        std::fs::write(copias.join(format!("taller-{f}.db")), "x").unwrap();
    }
    let cerrar = || v.global::<Formularios>().invoke_cerrar();
    let todo = |tam: &str| {
        let i = v.global::<Inventario>();
        for (tipo, nombre) in [(1, "prendas"), (2, "modelos")] {
            v.invoke_ir(2);
            i.set_tipo(tipo);
            i.invoke_filtrar();
            i.set_elegido(0);
            i.invoke_elegir(0);
            p.foto(&format!("fin-{tam}-{nombre}"));
            i.invoke_accion("editar".into());
            p.foto(&format!("fin-{tam}-{nombre}-editar"));
            cerrar();
        }
        i.set_tipo(1);
        i.invoke_filtrar();
        i.invoke_elegir(0);
        i.invoke_accion("producir".into());
        p.foto(&format!("fin-{tam}-producir"));
        cerrar();
        let c = v.global::<Clientas>();
        v.invoke_ir(3);
        c.invoke_elegir(0);
        let n = c
            .get_lista()
            .iter()
            .position(|f| f.titulo.starts_with("AAA"))
            .unwrap();
        c.invoke_elegir(n as i32);
        c.invoke_accion("editar".into());
        p.foto(&format!("fin-{tam}-clienta-editar"));
        cerrar();
        v.invoke_ir(6);
        v.global::<ventana::interfaz::Ajustes>()
            .invoke_accion("volver".into());
        assert!(v.get_dialogo(), "no abrió la lista de copias");
        p.foto(&format!("fin-{tam}-copias"));
        cerrar();
        v.invoke_ir(1);
        let g = v.global::<Pedidos>();
        g.set_filtro(1);
        g.invoke_filtrar();
        p.foto(&format!("fin-{tam}-cerrados-vacio"));
        g.set_filtro(0);
        g.invoke_filtrar();
        g.invoke_elegir(1);
        p.pedido("cancelar");
        p.foto(&format!("fin-{tam}-cancelar"));
        cerrar();
        v.set_aviso("Un aviso larguísimo que explica con detalle qué pasó, qué se guardó y qué conviene hacer después con el inventario".into());
        v.set_aviso_deshacer(true);
        p.pedido("nuevo");
        p.foto(&format!("fin-{tam}-aviso-editor"));
        cerrar();
        v.set_aviso("".into());
    };
    todo("normal");
    p.w.set_size(PhysicalSize::new(960, 600));
    v.global::<Palette>()
        .set_color_scheme(slint::language::ColorScheme::Dark);
    todo("minima");
}

/// Las pantallas del celular con diez equipos de nombres larguísimos, en ventana mínima y
/// tema oscuro.
#[test]
fn las_pantallas_del_celular_aguantan_datos_extremos() {
    use comun::equipo::{Aparato, Llaves, activacion};
    use comun::red::RedFalsa;
    use comun::servidor::INSTALACION;
    use nucleo::sincronizacion::{Motor, Resultado, Tarea};

    let red = std::sync::Arc::new(RedFalsa::default());
    let llaves = Llaves::default();
    let dir = std::rc::Rc::new(tempfile::tempdir().unwrap());
    let base = dir.path().join("taller.db");
    let largo = |n: usize| {
        format!("Computador del taller de la señora María José de la Cruz {n:02}")
            .chars()
            .take(60)
            .collect::<String>()
    };
    let esperar = |p: &comun::Prueba| {
        let desde = Instant::now();
        while p.app.red_ocupada() || p.v.get_ocupado() {
            assert!(desde.elapsed().as_secs() < 30, "no termina");
            std::thread::sleep(std::time::Duration::from_millis(5));
            slint::platform::update_timers_and_animations();
        }
    };

    // Primero sin configurar, en la ventana más chica y en oscuro.
    let oscuro = |p: &comun::Prueba| {
        p.w.set_size(PhysicalSize::new(960, 600));
        p.v.global::<Palette>()
            .set_color_scheme(slint::language::ColorScheme::Dark);
    };
    let p = comun::arrancar(dir.clone(), red.clone(), llaves.clone());
    oscuro(&p);
    let ajustes = |p: &comun::Prueba, accion: &str| {
        p.v.invoke_ir(6);
        esperar(p);
        p.v.global::<ventana::interfaz::Ajustes>()
            .invoke_accion(accion.into());
        esperar(p);
    };
    p.v.invoke_ir(6);
    p.foto("extremo-celular-sin-configurar");
    ajustes(&p, "recuperar");
    p.escribir("codigo", 0, &"taller:1:mal".repeat(30));
    p.escribir("equipo", 0, &largo(0));
    p.aceptar();
    p.foto("extremo-celular-recuperar-mal");
    p.v.global::<Formularios>().invoke_cerrar();
    let _ = p.v.hide();
    drop(p);

    // Este equipo y nueve más.
    let mut t = Taller::abrir(&base).unwrap();
    let motor = Motor::new(Box::new(llaves.clone()), &dir.path().join("copias"));
    let tarea = motor.crear(&activacion(INSTALACION), &largo(1)).unwrap();
    motor.ejecutar(&mut t, tarea, &red.servidor).unwrap();
    for n in 2..=10 {
        let Resultado::Invitacion { codigo, .. } = motor
            .ejecutar(&mut t, Tarea::invitar(), &red.servidor)
            .unwrap()
            .resultado
        else {
            panic!();
        };
        let mut otro = Aparato::nuevo();
        let tarea = otro
            .motor()
            .vincular(&codigo.escribir(), &largo(n))
            .unwrap();
        otro.correr(&red.servidor, tarea);
    }
    drop(t);
    // Avisos pendientes largos.
    std::fs::write(
        dir.path().join("taller.db.avisos"),
        "Otro equipo reemplazó los datos de todos. Lo que había aquí quedó en «Volver a una copia de este computador». 123456 anotaciones que no se habían enviado están solo en esa copia\nLa sincronización volvió a un momento anterior. No se borró nada: elige con qué datos quedarte",
    )
    .unwrap();

    let p = comun::arrancar(dir, red.clone(), llaves);
    oscuro(&p);
    esperar(&p);
    p.v.invoke_ir(6);
    esperar(&p);
    assert_eq!(
        p.v.global::<ventana::interfaz::Ajustes>()
            .get_celular_equipos()
            .row_count(),
        10
    );
    p.foto("extremo-celular-ajustes-arriba");
    let bajar = || {
        p.v.window().dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(500.0, 300.0),
            delta_x: 0.0,
            delta_y: -330.0,
        });
    };
    for n in 1..=3 {
        bajar();
        std::thread::sleep(std::time::Duration::from_millis(300));
        slint::platform::update_timers_and_animations();
        p.foto(&format!("extremo-celular-ajustes-{n}"));
    }
    let otro =
        p.v.global::<ventana::interfaz::Ajustes>()
            .get_celular_equipos()
            .iter()
            .find(|e| !e.este)
            .unwrap();
    p.v.global::<ventana::interfaz::Ajustes>()
        .invoke_quitar_equipo(otro.id);
    p.foto("extremo-celular-quitar");
    p.v.global::<Formularios>().invoke_cerrar();
    ajustes(&p, "hoja");
    p.foto("extremo-celular-hoja");
    p.v.global::<Formularios>().invoke_cerrar();
    ajustes(&p, "conectar");
    p.foto("extremo-celular-qr");
    p.app.vencer_codigo(std::time::Duration::from_secs(700));
    p.foto("extremo-celular-qr-vencido");
    p.v.global::<Formularios>().invoke_cerrar();
    ajustes(&p, "dejar");
    p.foto("extremo-celular-dejar");
    p.v.global::<Formularios>().invoke_cerrar();
    ajustes(&p, "volver");
    if p.v.get_dialogo() {
        p.foto("extremo-celular-copias");
    }
}
