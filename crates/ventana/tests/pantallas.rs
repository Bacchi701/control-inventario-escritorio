//! Los casos que fallaban en cada pantalla, usados como lo haría ella.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use std::cell::RefCell;
use std::fs;

use chrono::{Datelike, Days, Local, NaiveDate};
use comun::{Prueba, abrir, abrir_con};
use nucleo::Taller;
use nucleo::repos::{
    ArticuloEditable, Clienta, ItemEditable, MaterialModeloEditable, ModeloEditable,
    PedidoEditable, TipoArticulo,
};
use slint::platform::WindowEvent;
use slint::{ComponentHandle, Model};
use ventana::arranque::{self, Mensajes};
use ventana::interfaz::*;

fn hoy() -> NaiveDate {
    Local::now().date_naive()
}

fn articulo(t: &mut Taller, id: &str, nombre: &str, tipo: TipoArticulo, unidad: &str, hay: i64) {
    t.guardar_articulo(&ArticuloEditable {
        id: id.into(),
        nombre: nombre.into(),
        tipo,
        unidad: unidad.into(),
        ..Default::default()
    })
    .unwrap();
    if hay > 0 {
        t.cargar_inicial(&format!("ini-{id}"), id, hay, 1000, hoy())
            .unwrap();
    }
}

fn clienta(t: &mut Taller, id: &str, nombre: &str, telefono: &str) {
    t.guardar_clienta(&Clienta {
        id: id.into(),
        nombre: nombre.into(),
        telefono: telefono.into(),
        ..Default::default()
    })
    .unwrap();
}

fn lista_inventario(p: &Prueba, tipo: i32, buscar: &str) -> Vec<(String, String)> {
    p.v.invoke_ir(2);
    let i = p.v.global::<Inventario>();
    i.set_tipo(tipo);
    i.set_buscar(buscar.into());
    i.invoke_filtrar();
    i.get_lista()
        .iter()
        .map(|f| (f.titulo.to_string(), f.aviso.to_string()))
        .collect()
}

fn abrir_articulo(p: &Prueba, tipo: i32) {
    lista_inventario(p, tipo, "");
    p.v.global::<Inventario>().invoke_elegir(0);
}

fn accion(p: &Prueba, a: &str) {
    p.v.global::<Inventario>().invoke_accion(a.into());
}

fn pedido_a_medias(p: &Prueba) {
    p.v.invoke_ir(1);
    p.pedido("nuevo");
    p.escribir("que", 0, "Falda larga");
}

fn cerrar_ventana(p: &Prueba) {
    p.v.window().dispatch_event(WindowEvent::CloseRequested);
}

fn ajustes(p: &Prueba, a: &str) {
    p.v.invoke_ir(6);
    p.v.global::<Ajustes>().invoke_accion(a.into());
}

fn nombres_clientas(p: &Prueba, buscar: &str) -> Vec<String> {
    p.v.invoke_ir(3);
    let c = p.v.global::<Clientas>();
    c.set_buscar(buscar.into());
    c.invoke_filtrar();
    c.get_lista().iter().map(|f| f.titulo.to_string()).collect()
}

// 0
#[test]
fn se_puede_volver_a_lo_que_habia_antes_de_recuperar() {
    let p = abrir_con(|t| clienta(t, "a", "Ana", ""));
    let copia = p.dir.path().join("vieja.taller");
    nucleo::respaldo::exportar(&p.dir.path().join("taller.db"), &copia, "clave larga").unwrap();
    p.v.global::<Clientas>().invoke_accion("nueva".into());
    p.escribir("nombre", 0, "Berta");
    p.aceptar_y_cerrar();

    *p.archivo.borrow_mut() = Some(copia);
    ajustes(&p, "importar");
    p.escribir("clave", 0, "clave larga");
    p.aceptar();
    p.esperar();
    assert_eq!(nombres_clientas(&p, ""), ["Ana"]);

    ajustes(&p, "volver");
    assert_eq!(p.v.get_d_titulo(), "Volver a una copia de este computador");
    let opciones: Vec<String> = p
        .campo("copia", 0)
        .2
        .segmentos
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(opciones.len(), 1, "{opciones:?}");
    assert!(opciones[0].contains(':'), "{opciones:?}");
    assert!(
        opciones[0].contains("antes de cambiar los datos"),
        "{opciones:?}"
    );
    p.foto("volver-a-una-copia");
    p.aceptar();
    p.esperar();
    assert_eq!(p.v.get_aviso(), "Datos recuperados");
    assert_eq!(nombres_clientas(&p, ""), ["Ana", "Berta"]);
}

// 1
#[test]
fn hice_mas_multiplica_el_material_del_modelo() {
    let p = abrir_con(|t| {
        articulo(t, "lino", "Lino", TipoArticulo::Material, "m", 20_000);
        articulo(t, "hilo", "Hilo", TipoArticulo::Material, "cono", 20_000);
        articulo(t, "v", "Vestido", TipoArticulo::Prenda, "unidad", 1000);
        let material = |id: &str, a: &str, cantidad| MaterialModeloEditable {
            id: id.into(),
            articulo_id: a.into(),
            cantidad,
        };
        t.guardar_modelo(&ModeloEditable {
            id: "m".into(),
            nombre: "Vestido".into(),
            materiales: vec![material("m1", "lino", 2000), material("m2", "hilo", 1000)],
            ..Default::default()
        })
        .unwrap();
    });
    abrir_articulo(&p, 1);
    accion(&p, "producir");
    p.escribir("cantidad", 0, "3");
    assert_eq!(
        (p.valor("matc", 0), p.valor("matc", 1)),
        ("6".into(), "3".into())
    );
    // Lo que ella corrige a mano ya no se mueve.
    p.escribir("matc", 1, "1,5");
    p.escribir("cantidad", 0, "4");
    assert_eq!(
        (p.valor("matc", 0), p.valor("matc", 1)),
        ("8".into(), "1,5".into())
    );
    p.foto("hice-mas");
    p.aceptar_y_cerrar();
    assert_eq!(p.disponible("Lino", 0), "12 m");
}

// 2 y 16
#[test]
fn cerrar_la_ventana_con_un_pedido_a_medias_pregunta() {
    let p = abrir();
    cerrar_ventana(&p);
    assert!(!p.v.window().is_visible(), "sin cambios se cierra");
    p.v.show().unwrap();

    // Un pedido abierto sin tocar tampoco pregunta.
    p.v.invoke_ir(1);
    p.pedido("nuevo");
    cerrar_ventana(&p);
    assert!(!p.v.window().is_visible());
    p.v.show().unwrap();

    p.escribir("que", 0, "Falda larga");
    p.v.invoke_ir(4);
    cerrar_ventana(&p);
    assert!(p.v.window().is_visible());
    assert_eq!(p.v.get_pantalla(), 1);
    assert_eq!(p.v.get_d_titulo(), "¿Cerrar sin guardar este pedido?");
    p.foto("cerrar-con-pedido");
    // Vuelve: el pedido sigue ahí.
    p.v.global::<Formularios>().invoke_cerrar();
    assert_eq!(p.valor("que", 0), "Falda larga");

    cerrar_ventana(&p);
    p.aceptar();
    assert!(!p.v.window().is_visible());
    assert!(!p.v.global::<Pedidos>().get_editando());
}

// 16
#[test]
fn no_se_cierra_mientras_trabaja() {
    let p = abrir();
    *p.archivo.borrow_mut() = Some(p.dir.path().join("mia.taller"));
    ajustes(&p, "exportar");
    p.escribir("una", 0, "clave larga");
    p.escribir("dos", 0, "clave larga");
    p.aceptar();
    assert!(p.v.get_ocupado());
    cerrar_ventana(&p);
    assert!(p.v.window().is_visible());
    p.esperar();
    cerrar_ventana(&p);
    assert!(!p.v.window().is_visible());
}

fn copia_cifrada(p: &Prueba) {
    let copia = p.dir.path().join("mia.taller");
    nucleo::respaldo::exportar(&p.dir.path().join("taller.db"), &copia, "clave larga").unwrap();
    *p.archivo.borrow_mut() = Some(copia);
}

// 3
#[test]
fn una_recuperacion_que_falla_no_borra_el_pedido_a_medias() {
    let p = abrir();
    copia_cifrada(&p);
    pedido_a_medias(&p);
    ajustes(&p, "importar");
    assert!(p.v.get_d_texto().contains("pedido a medio escribir"));
    p.escribir("clave", 0, "otra clave");
    p.aceptar();
    p.esperar();
    assert!(p.v.get_aviso().contains("no es esa"), "{}", p.v.get_aviso());
    p.v.invoke_ir(1);
    assert!(p.v.global::<Pedidos>().get_editando());
    assert_eq!(p.valor("que", 0), "Falda larga");

    // La que sí resulta lo reemplaza todo.
    ajustes(&p, "importar");
    p.escribir("clave", 0, "clave larga");
    p.aceptar();
    p.esperar();
    assert!(!p.v.global::<Pedidos>().get_editando());
}

// 4
#[test]
fn si_los_datos_no_se_pueden_reabrir_lo_dice_y_deja_probar_otra_vez() {
    let p = abrir();
    copia_cifrada(&p);
    ajustes(&p, "importar");
    p.escribir("clave", 0, "otra clave");
    p.aceptar();
    // Con la contraseña mala el archivo no se toca: se estropea mientras trabaja.
    let base = p.dir.path().join("taller.db");
    let sano = fs::read(&base).unwrap();
    fs::write(&base, "no es una base".repeat(500)).unwrap();
    p.esperar();
    assert_eq!(
        p.v.get_d_titulo(),
        "No se pudieron volver a abrir los datos"
    );
    assert_eq!(p.v.get_d_aceptar(), "Probar otra vez");
    p.foto("no-se-pudo-reabrir");
    p.aceptar();
    assert!(p.v.get_dialogo(), "sigue sin poder abrir");
    fs::write(&base, sano).unwrap();
    p.aceptar_y_cerrar();
    p.v.global::<Clientas>().invoke_accion("nueva".into());
    p.escribir("nombre", 0, "Eva");
    p.aceptar_y_cerrar();
}

// 5
#[test]
fn el_buscador_de_clientas_encuentra_por_telefono() {
    let p = abrir_con(|t| {
        clienta(t, "a", "Ana", "+56 9 8765 4321");
        clienta(t, "b", "Berta", "");
    });
    assert_eq!(nombres_clientas(&p, "98765"), ["Ana"]);
}

// 6
#[test]
fn un_ajuste_al_contar_no_se_corrige() {
    let p = abrir_con(|t| {
        articulo(t, "lino", "Lino", TipoArticulo::Material, "m", 10_000);
        t.contar("c", "lino", 3000, hoy(), "").unwrap();
    });
    abrir_articulo(&p, 0);
    let filas = p.v.global::<Inventario>().get_movimientos();
    let ajuste = filas
        .iter()
        .find(|f| f.titulo == "Ajuste al contar")
        .unwrap();
    assert!(ajuste.se_deshace && !ajuste.se_corrige);
    p.v.invoke_ir(5);
    let filas = p.v.global::<Historial>().get_sucesos();
    let ajuste = filas
        .iter()
        .find(|f| f.titulo == "Ajuste al contar")
        .unwrap();
    assert!(!ajuste.se_corrige);
}

// 9, 10 y 11
#[test]
fn al_cambiar_de_dia_copia_y_pasa_al_mes_nuevo() {
    let p = abrir();
    let manana = hoy().checked_add_days(Days::new(40)).unwrap();
    let copia = p
        .dir
        .path()
        .join("copias")
        .join(format!("taller-{manana}.db"));
    p.v.invoke_ir(4);
    let antes = p.v.global::<Dinero>().get_mes();

    // Con un diálogo abierto espera.
    p.v.global::<Dinero>().invoke_accion("gasto".into());
    p.app.revisar_dia(manana);
    assert!(!copia.exists());
    assert_eq!(p.v.global::<Dinero>().get_mes(), antes);
    p.v.global::<Formularios>().invoke_cerrar();

    p.app.revisar_dia(manana);
    assert!(copia.exists());
    let mes = p.v.global::<Dinero>().get_mes();
    assert_ne!(mes, antes);
    assert!(mes.contains(&manana.year().to_string()));
}

#[test]
fn al_cambiar_de_dia_no_mueve_el_mes_que_estaba_mirando() {
    let p = abrir();
    p.v.invoke_ir(4);
    p.v.global::<Dinero>().invoke_mover_mes(-1);
    let antes = p.v.global::<Dinero>().get_mes();
    p.app
        .revisar_dia(hoy().checked_add_days(Days::new(40)).unwrap());
    assert_eq!(p.v.global::<Dinero>().get_mes(), antes);
}

// 13
#[test]
fn lo_archivado_se_encuentra_y_se_recupera() {
    let p = abrir_con(|t| {
        articulo(t, "lino", "Lino", TipoArticulo::Material, "m", 0);
        t.guardar_modelo(&ModeloEditable {
            id: "m".into(),
            nombre: "Falda".into(),
            ..Default::default()
        })
        .unwrap();
    });
    for (tipo, nombre) in [(0, "Lino"), (2, "Falda")] {
        abrir_articulo(&p, tipo);
        accion(&p, "editar");
        let (f, k, _) = p.campo("archivar", 0);
        p.poner(f, k, |c| c.marcada = true);
        p.aceptar_y_cerrar();
        assert!(lista_inventario(&p, tipo, "").is_empty());
        assert_eq!(
            lista_inventario(&p, tipo, nombre),
            [(nombre.to_string(), "Archivado".to_string())]
        );
        p.v.global::<Inventario>().invoke_elegir(0);
        accion(&p, "editar");
        let (f, k, c) = p.campo("archivar", 0);
        assert!(c.marcada, "{nombre}");
        p.poner(f, k, |c| c.marcada = false);
        p.aceptar_y_cerrar();
        assert_eq!(lista_inventario(&p, tipo, "").len(), 1);
    }
}

// 14
#[test]
fn hoy_muestra_lo_entregado_sin_cobrar() {
    let p = abrir_con(|t| {
        clienta(t, "a", "Ana", "");
        t.guardar_pedido(&PedidoEditable {
            id: "p".into(),
            clienta_id: "a".into(),
            items: vec![ItemEditable {
                id: "i".into(),
                descripcion: "Vestido".into(),
                cantidad: 1,
                precio_unitario: 60_000,
                ..Default::default()
            }],
            ..Default::default()
        })
        .unwrap();
        for estado in [
            nucleo::calculo::Estado::Confirmado,
            nucleo::calculo::Estado::EnConfeccion,
            nucleo::calculo::Estado::Listo,
            nucleo::calculo::Estado::Entregado,
        ] {
            t.cambiar_estado("p", estado, &[], false, hoy()).unwrap();
        }
    });
    p.v.invoke_ir(0);
    let titulos: Vec<String> =
        p.v.global::<Hoy>()
            .get_secciones()
            .iter()
            .map(|s| s.titulo.to_string())
            .collect();
    assert_eq!(titulos, ["Entregados, falta cobrar"]);
    p.foto("hoy-falta-cobrar");
}

// 17 se prueba en textos.rs.

// 18
#[test]
fn una_sola_unidad_no_se_dice_en_plural() {
    let p = abrir_con(|t| {
        articulo(t, "v", "Vestido", TipoArticulo::Prenda, "unidad", 1000);
        t.guardar_articulo(&ArticuloEditable {
            id: "h".into(),
            nombre: "Hilo".into(),
            tipo: TipoArticulo::Material,
            unidad: "cono".into(),
            minimo: 3000,
            ..Default::default()
        })
        .unwrap();
        t.cargar_inicial("ih", "h", 1000, 100, hoy()).unwrap();
    });
    p.v.invoke_ir(0);
    let fila =
        p.v.global::<Hoy>()
            .get_secciones()
            .row_data(0)
            .unwrap()
            .filas
            .row_data(0)
            .unwrap();
    assert_eq!(fila.derecha, "Falta: 2 conos");
    assert_eq!(fila.apoyo, "Disponible 1 cono, avisar bajo 3 conos");
    abrir_articulo(&p, 1);
    accion(&p, "vender");
    assert_eq!(p.v.get_d_texto(), "Disponible 1 unidad.");
}

// 19
#[test]
fn vender_de_mas_avisa_sin_perder_lo_escrito() {
    let p = abrir_con(|t| articulo(t, "v", "Vestido", TipoArticulo::Prenda, "unidad", 1000));
    abrir_articulo(&p, 1);
    accion(&p, "vender");
    p.escribir("cantidad", 0, "11");
    p.escribir("importe", 0, "30000");
    p.escribir("nota", 0, "Rosa");
    p.aceptar();
    assert!(p.v.get_dialogo());
    assert_eq!(p.v.get_d_titulo(), "Vender Vestido");
    assert_eq!(
        p.campo("cantidad", 0).2.error,
        "Solo hay 1. Si la vendiste igual, pulsa Registrar venta otra vez"
    );
    assert_eq!(p.valor("nota", 0), "Rosa");
    p.foto("vender-de-mas");
    // Con otra cantidad vuelve a avisar.
    p.escribir("cantidad", 0, "2");
    p.aceptar();
    assert!(p.v.get_dialogo());
    p.aceptar_y_cerrar();
    assert_eq!(p.v.get_aviso(), "Venta registrada");
}

// 20
#[test]
fn contar_es_siempre_de_hoy() {
    let p = abrir_con(|t| articulo(t, "lino", "Lino", TipoArticulo::Material, "m", 5000));
    abrir_articulo(&p, 0);
    accion(&p, "contar");
    let ids: Vec<String> = p
        .filas()
        .iter()
        .flat_map(|f| {
            f.campos
                .iter()
                .map(|c| c.id.to_string())
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(ids, ["real", "nota"]);
    p.foto("contar");
}

// 21
#[test]
fn una_prenda_no_se_corrige_con_decimales() {
    let p = abrir_con(|t| {
        articulo(t, "v", "Vestido", TipoArticulo::Prenda, "unidad", 3000);
        t.vender("venta", "v", 1000, 30_000, hoy(), "").unwrap();
    });
    abrir_articulo(&p, 1);
    let venta =
        p.v.global::<Inventario>()
            .get_movimientos()
            .iter()
            .find(|f| f.titulo == "Venta")
            .unwrap();
    p.v.global::<Inventario>().invoke_corregir(venta.id);
    p.escribir("cantidad", 0, "1,5");
    p.aceptar();
    assert!(p.v.get_dialogo());
    assert_eq!(
        p.campo("cantidad", 0).2.error,
        "Las prendas se cuentan enteras"
    );
}

// 7, 8 y 12: el arranque, con las respuestas puestas por la prueba.
struct Respuestas {
    si: bool,
    preguntas: RefCell<Vec<String>>,
    avisos: RefCell<Vec<String>>,
}

impl Respuestas {
    fn new(si: bool) -> Self {
        Self {
            si,
            preguntas: RefCell::default(),
            avisos: RefCell::default(),
        }
    }
}

impl Mensajes for Respuestas {
    fn avisar(&self, texto: &str) {
        self.avisos.borrow_mut().push(texto.into());
    }
    fn preguntar(&self, texto: &str) -> bool {
        self.preguntas.borrow_mut().push(texto.into());
        self.si
    }
}

/// Una carpeta con dos copias diarias de una base que tiene a Ana.
fn con_copias() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("taller.db");
    let copias = dir.path().join("copias");
    let mut t = Taller::abrir(&base).unwrap();
    clienta(&mut t, "a", "Ana", "");
    for d in [1, 2] {
        t.respaldo_diario(&copias, NaiveDate::from_ymd_opt(2026, 12, d).unwrap())
            .unwrap();
    }
    (dir, base, copias)
}

#[test]
fn un_fallo_del_equipo_no_descarta_las_copias() {
    let (dir, base, copias) = con_copias();
    fs::write(&base, "dañado".repeat(500)).unwrap();
    // No se puede escribir el archivo de trabajo, como con el disco lleno.
    fs::create_dir(dir.path().join("taller.db.importar")).unwrap();
    let r = Respuestas::new(true);
    assert!(arranque::abrir(&base, &copias, hoy(), &r).is_none());
    assert_eq!(r.preguntas.borrow().len(), 1);
    assert_eq!(r.avisos.borrow().len(), 1);
    assert!(!r.avisos.borrow()[0].contains("ninguna"));
    assert!(
        r.preguntas.borrow()[0].contains("se hizo al empezar el día"),
        "{}",
        r.preguntas.borrow()[0]
    );
}

#[test]
fn si_falta_el_archivo_de_datos_ofrece_la_copia() {
    let (_dir, base, copias) = con_copias();
    fs::remove_file(&base).unwrap();
    let r = Respuestas::new(true);
    let t = arranque::abrir(&base, &copias, hoy(), &r).unwrap();
    assert!(r.preguntas.borrow()[0].starts_with("No se encuentra el archivo de datos."));
    assert_eq!(t.clientas("").unwrap().len(), 1);
}

#[test]
fn si_falta_el_archivo_y_no_quiere_la_copia_empieza_vacio() {
    let (_dir, base, copias) = con_copias();
    fs::remove_file(&base).unwrap();
    let r = Respuestas::new(false);
    let t = arranque::abrir(&base, &copias, hoy(), &r).unwrap();
    assert_eq!(r.preguntas.borrow().len(), 1);
    assert!(t.clientas("").unwrap().is_empty());
    // Las copias de antes quedan aparte, donde las nuevas no las borran.
    assert!(!copias.exists());
    let aparte = copias.with_file_name(format!("copias anteriores {} 1", hoy()));
    assert!(!nucleo::respaldo::copias(&aparte).is_empty());
}

#[test]
fn la_primera_vez_no_pregunta_nada() {
    let dir = tempfile::tempdir().unwrap();
    let r = Respuestas::new(true);
    let base = dir.path().join("taller.db");
    assert!(arranque::abrir(&base, &dir.path().join("copias"), hoy(), &r).is_some());
    assert!(r.preguntas.borrow().is_empty() && r.avisos.borrow().is_empty());
}
