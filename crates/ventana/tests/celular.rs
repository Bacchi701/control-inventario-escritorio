//! Sincronizar, usado como lo haría ella, contra el servidor falso.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Local;
use comun::equipo::{Aparato, Llaves, activacion};
use comun::red::RedFalsa;
use comun::servidor::INSTALACION;
use comun::{Prueba, abrir, abrir_con, abrir_en, arrancar};
use nucleo::repos::{Clienta, ItemEditable, PedidoEditable};
use nucleo::sincronizacion::{Codigo, Resultado, Tarea};
use slint::{ComponentHandle, Model};
use ventana::interfaz::*;

// ---------- Ayudas ----------

/// Deja que la app termine todo lo que está hablando con el servidor.
fn esperar(p: &Prueba) {
    let desde = Instant::now();
    loop {
        slint::platform::update_timers_and_animations();
        if !p.app.red_ocupada() && !p.v.get_ocupado() {
            return;
        }
        assert!(desde.elapsed() < Duration::from_secs(30), "no termina");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn ajustes(p: &Prueba, accion: &str) {
    p.v.invoke_ir(6);
    esperar(p);
    p.v.global::<Ajustes>().invoke_accion(accion.into());
    esperar(p);
}

fn lineas(p: &Prueba) -> String {
    p.v.invoke_ir(6);
    esperar(p);
    let g = p.v.global::<Ajustes>();
    g.get_celular_lineas()
        .iter()
        .map(|l| l.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn avisos(p: &Prueba) -> String {
    p.v.global::<Ajustes>()
        .get_celular_avisos()
        .iter()
        .map(|a| a.texto.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn estado(p: &Prueba) -> i32 {
    p.v.global::<Ajustes>().get_celular_estado()
}

fn titulo(p: &Prueba) -> String {
    if p.v.get_dialogo() {
        p.v.get_d_titulo().into()
    } else {
        String::new()
    }
}

/// Activa la sincronización y deja abierto el diálogo de la hoja.
fn activar(p: &Prueba) {
    ajustes(p, "activar");
    assert_eq!(titulo(p), "Activar la sincronización");
    assert_eq!(p.valor("equipo", 0), "Computador");
    p.escribir("codigo", 0, &activacion(INSTALACION));
    p.aceptar();
    esperar(p);
    assert_eq!(
        titulo(p),
        "Guarda tu hoja de recuperación",
        "{}",
        p.v.get_aviso()
    );
}

/// Guarda la hoja en un PDF y confirma. Devuelve el código impreso en ella.
fn guardar_hoja(p: &Prueba) -> String {
    let pdf = p.dir.path().join("hoja.pdf");
    *p.archivo.borrow_mut() = Some(pdf.clone());
    p.aceptar();
    assert_eq!(titulo(p), "¿Ya guardaste la hoja?");
    p.aceptar_y_cerrar();
    codigo_del_pdf(&fs::read(pdf).unwrap())
}

fn codigo_del_pdf(pdf: &[u8]) -> String {
    let texto: String = pdf.iter().map(|b| char::from(*b)).collect();
    texto
        .lines()
        .filter_map(|l| l.strip_suffix(") Tj ET")?.split_once('(').map(|p| p.1))
        .skip_while(|l| !l.starts_with("taller:1:"))
        .take_while(|l| !l.contains(' '))
        .collect()
}

/// Una app activada y con la hoja guardada.
fn activada(preparar: impl FnOnce(&mut nucleo::Taller)) -> (Prueba, String) {
    let p = abrir_con(preparar);
    activar(&p);
    let hoja = guardar_hoja(&p);
    esperar(&p);
    (p, hoja)
}

/// Lee el QR que se ve en la ventana.
fn leer_qr(p: &Prueba) -> String {
    slint::platform::update_timers_and_animations();
    std::thread::sleep(Duration::from_millis(270));
    slint::platform::update_timers_and_animations();
    let foto = p.v.window().take_snapshot().unwrap();
    let (ancho, alto) = (foto.width() as usize, foto.height() as usize);
    let puntos = foto.as_slice();
    let mut imagen = rqrr::PreparedImage::prepare_from_greyscale(ancho, alto, |x, y| {
        let p = puntos[y * ancho + x];
        ((u32::from(p.r) + u32::from(p.g) + u32::from(p.b)) / 3) as u8
    });
    let rejillas = imagen.detect_grids();
    assert_eq!(rejillas.len(), 1, "un QR en pantalla");
    rejillas[0].decode().unwrap().1
}

/// Un celular (sin ventana) que lee el QR de la app.
fn conectar_celular(p: &Prueba) -> Aparato {
    ajustes(p, "conectar");
    assert_eq!(titulo(p), "Conectar un celular", "{}", p.v.get_aviso());
    let codigo = leer_qr(p);
    let mut celular = Aparato::nuevo();
    let tarea = celular
        .motor()
        .vincular(&codigo, "Celular de Rosa")
        .unwrap();
    let fin = celular.correr(&p.red.servidor, tarea);
    assert_eq!(fin.resultado, Resultado::Sincronizado);
    // El diálogo se cierra solo al aparecer el equipo nuevo.
    let desde = Instant::now();
    while p.v.get_dialogo() {
        p.app.vencer_codigo(Duration::from_secs(1));
        esperar(p);
        assert!(desde.elapsed() < Duration::from_secs(10), "no se cierra");
    }
    assert!(
        p.v.get_aviso().contains("Celular de Rosa"),
        "{}",
        p.v.get_aviso()
    );
    esperar(p);
    celular
}

fn sincronizar(p: &Prueba) {
    ajustes(p, "ahora");
}

fn clienta(t: &mut nucleo::Taller, id: &str, nombre: &str) {
    t.guardar_clienta(&Clienta {
        id: id.into(),
        nombre: nombre.into(),
        ..Default::default()
    })
    .unwrap();
}

fn pedido(t: &mut nucleo::Taller) {
    clienta(t, "c1", "Ana");
    t.guardar_pedido(&PedidoEditable {
        id: "p1".into(),
        clienta_id: "c1".into(),
        items: vec![ItemEditable {
            id: "i1".into(),
            descripcion: "Falda".into(),
            cantidad: 1,
            precio_unitario: 30_000,
            ..Default::default()
        }],
        ..Default::default()
    })
    .unwrap();
}

fn nombres(p: &Prueba) -> Vec<String> {
    p.v.invoke_ir(3);
    esperar(p);
    p.v.global::<Clientas>()
        .get_lista()
        .iter()
        .map(|f| f.titulo.to_string())
        .collect()
}

fn nueva_clienta(p: &Prueba, nombre: &str) {
    p.v.invoke_ir(3);
    esperar(p);
    p.v.global::<Clientas>().invoke_accion("nueva".into());
    p.escribir("nombre", 0, nombre);
    p.aceptar_y_cerrar();
}

fn abrir_pedido(p: &Prueba) {
    p.v.invoke_ir(1);
    esperar(p);
    p.v.global::<Pedidos>().invoke_elegir(0);
}

// ---------- Activar, la hoja y el código ----------

#[test]
fn sin_configurar_se_explica_y_nada_despierta_a_la_app() {
    let p = abrir();
    p.v.invoke_ir(6);
    esperar(&p);
    assert_eq!(estado(&p), 0);
    assert_eq!(p.app.proxima_sincronizacion(), None);
    nueva_clienta(&p, "Ana");
    assert_eq!(p.app.proxima_sincronizacion(), None);
    assert!(!p.app.red_ocupada());
    p.v.invoke_ir(6);
    p.foto("celular-sin-configurar");
    assert!(p.red.servidor.pedidas().is_empty());
}

#[test]
fn activar_abre_la_hoja_y_no_la_da_por_guardada_sin_que_ella_confirme() {
    let p = abrir_con(pedido);
    ajustes(&p, "activar");
    p.foto("celular-activar");
    p.escribir("codigo", 0, "esto no es un código");
    p.aceptar();
    assert_eq!(titulo(&p), "Activar la sincronización");
    assert!(!p.campo("codigo", 0).2.error.is_empty());
    p.v.global::<Formularios>().invoke_cerrar();

    activar(&p);
    p.foto("celular-hoja");
    assert!(
        p.v.get_d_texto()
            .contains("Quien tenga esta hoja puede ver tus datos")
    );
    let pdf = p.dir.path().join("hoja.pdf");
    *p.archivo.borrow_mut() = Some(pdf.clone());
    p.aceptar();
    p.foto("celular-hoja-guardada");
    let codigo = codigo_del_pdf(&fs::read(&pdf).unwrap());
    assert!(
        matches!(Codigo::leer(&codigo), Some(Codigo::Recuperar { .. })),
        "{codigo}"
    );
    p.tocar("abrir", 0);
    assert_eq!(*p.mostrados.borrow(), [pdf]);
    // «Todavía no»: sigue el aviso en Ajustes.
    p.v.global::<Formularios>().invoke_cerrar();
    p.v.invoke_ir(6);
    esperar(&p);
    assert_eq!(estado(&p), 2);
    assert!(
        avisos(&p).contains("hoja de recuperación"),
        "{}",
        avisos(&p)
    );
    p.foto("celular-activa-sin-hoja");

    ajustes(&p, "hoja");
    guardar_hoja(&p);
    p.v.invoke_ir(6);
    esperar(&p);
    assert!(!avisos(&p).contains("hoja"), "{}", avisos(&p));
    assert!(
        lineas(&p).contains("Última sincronización: hoy"),
        "{}",
        lineas(&p)
    );
    assert!(lineas(&p).contains("No hay cambios por enviar"));
    p.foto("celular-activa");
}

#[test]
fn el_qr_se_lee_en_claro_y_en_oscuro_y_el_celular_se_conecta() {
    let (p, _) = activada(pedido);
    ajustes(&p, "conectar");
    let claro = leer_qr(&p);
    assert!(matches!(
        Codigo::leer(&claro),
        Some(Codigo::Vincular { .. })
    ));
    p.foto("celular-qr-claro");
    p.v.global::<Palette>()
        .set_color_scheme(slint::language::ColorScheme::Dark);
    assert_eq!(leer_qr(&p), claro);
    p.foto("celular-qr-oscuro");
    // El código nunca está como texto.
    assert!(p.filas().iter().all(|f| {
        f.campos
            .iter()
            .all(|c| !c.etiqueta.contains("taller:") && !c.valor.contains("taller:"))
    }));
    p.v.global::<Formularios>().invoke_cerrar();
    esperar(&p);

    let mut celular = conectar_celular(&p);
    assert_eq!(celular.clientas(), ["Ana"]);
    p.v.invoke_ir(6);
    esperar(&p);
    let equipos: Vec<(String, bool)> =
        p.v.global::<Ajustes>()
            .get_celular_equipos()
            .iter()
            .map(|e| (e.nombre.to_string(), e.este))
            .collect();
    assert_eq!(equipos.len(), 2, "{equipos:?}");
    assert!(equipos.contains(&("Celular de Rosa".into(), false)));
    assert!(equipos.contains(&("Computador".into(), true)));
    p.foto("celular-equipos");
}

#[test]
fn un_codigo_vencido_ofrece_otro() {
    let (p, _) = activada(|_| ());
    ajustes(&p, "conectar");
    let primero = leer_qr(&p);
    // Los segundos que muestra «Vence en m:ss».
    let restan = |p: &Prueba| -> u64 {
        let texto = p.campo("vence", 0).2.etiqueta.to_string();
        let (m, s) = texto
            .strip_prefix("Vence en ")
            .and_then(|t| t.split_once(':'))
            .unwrap_or_else(|| panic!("{texto}"));
        m.parse::<u64>().unwrap() * 60 + s.parse::<u64>().unwrap()
    };
    let antes = restan(&p);
    assert!((590..=600).contains(&antes), "{antes}");
    p.app.vencer_codigo(Duration::from_secs(61));
    esperar(&p);
    // Con margen para el tiempo real que pasa entre una lectura y la otra.
    let despues = restan(&p);
    assert!(
        (antes - 71..=antes - 61).contains(&despues),
        "{antes} {despues}"
    );
    p.app.vencer_codigo(Duration::from_secs(600));
    esperar(&p);
    assert_eq!(p.campo("vence", 0).2.etiqueta, "El código venció");
    p.foto("celular-qr-vencido");
    p.tocar("otro", 0);
    esperar(&p);
    assert_ne!(leer_qr(&p), primero);
}

#[test]
fn dos_apps_se_pasan_un_pedido_y_su_pago() {
    let (a, hoja) = activada(pedido);
    let b = abrir_en(a.red.clone(), |_| ());
    ajustes(&b, "recuperar");
    assert_eq!(titulo(&b), "Recuperar con la hoja");
    b.escribir("codigo", 0, &hoja);
    b.escribir("equipo", 0, "Computador nuevo");
    b.aceptar();
    esperar(&b);
    assert_eq!(nombres(&b), ["Ana"]);
    abrir_pedido(&b);
    assert_eq!(b.detalle().total, "$30.000");

    b.pedido("pagar");
    b.escribir("importe", 0, "12.000");
    b.aceptar_y_cerrar();
    // El cambio sale solo, tres segundos después.
    assert_eq!(b.app.proxima_sincronizacion(), Some(Duration::from_secs(3)));
    b.app.vencer_reloj();
    esperar(&b);
    assert_eq!(
        b.app.proxima_sincronizacion(),
        Some(Duration::from_secs(60))
    );

    abrir_pedido(&a);
    assert_eq!(a.detalle().pagado, "$0");
    a.app.vencer_reloj();
    esperar(&a);
    assert_eq!(a.detalle().pagado, "$12.000");
}

#[test]
fn cada_minuto_solo_con_la_ventana_activa() {
    let (p, _) = activada(|_| ());
    assert_eq!(
        p.app.proxima_sincronizacion(),
        Some(Duration::from_secs(60))
    );
    p.activa.set(false);
    let antes = p.red.servidor.pedidas().len();
    p.app.vencer_reloj();
    esperar(&p);
    assert_eq!(p.red.servidor.pedidas().len(), antes);
    assert_eq!(
        p.app.proxima_sincronizacion(),
        Some(Duration::from_secs(60))
    );
    p.activa.set(true);
    p.app.vencer_reloj();
    esperar(&p);
    assert!(p.red.servidor.pedidas().len() > antes);
}

#[test]
fn sin_internet_se_dice_en_ajustes_sin_molestar_y_al_volver_se_envia() {
    let (p, _) = activada(|_| ());
    p.red.cortar(true);
    nueva_clienta(&p, "Berta");
    let aviso = p.v.get_aviso();
    for segundos in [30, 60, 120] {
        p.app.vencer_reloj();
        esperar(&p);
        assert_eq!(
            p.app.proxima_sincronizacion(),
            Some(Duration::from_secs(segundos))
        );
    }
    assert_eq!(p.v.get_aviso(), aviso, "sin avisos que molesten");
    assert!(!p.v.get_dialogo());
    assert!(
        lineas(&p).contains("Sin conexión a internet"),
        "{}",
        lineas(&p)
    );
    assert!(
        lineas(&p).contains("Falta enviar 1 cambio"),
        "{}",
        lineas(&p)
    );
    p.foto("celular-sin-red");
    p.red.cortar(false);
    sincronizar(&p);
    assert!(
        lineas(&p).contains("No hay cambios por enviar"),
        "{}",
        lineas(&p)
    );
    assert!(!lineas(&p).contains("Sin conexión"));
}

#[test]
fn si_lo_quitan_desde_el_celular_avisa_y_no_borra_nada() {
    let (p, _) = activada(pedido);
    let mut celular = conectar_celular(&p);
    let Resultado::Equipos(equipos) = celular
        .correr(&p.red.servidor, Tarea::listar_equipos())
        .resultado
    else {
        panic!();
    };
    let computador = equipos.iter().find(|e| !e.este).unwrap().id.clone();
    celular.correr(&p.red.servidor, Tarea::revocar(computador));
    p.app.vencer_reloj();
    esperar(&p);
    assert!(
        p.v.get_aviso().contains("ya no sincroniza"),
        "{}",
        p.v.get_aviso()
    );
    assert_eq!(nombres(&p), ["Ana"]);
    p.v.invoke_ir(6);
    esperar(&p);
    assert_eq!(estado(&p), 0);
    assert!(
        avisos(&p).contains("Tus datos siguen aquí"),
        "{}",
        avisos(&p)
    );
    assert_eq!(p.app.proxima_sincronizacion(), None);
    p.foto("celular-quitado");
    let aviso =
        p.v.global::<Ajustes>()
            .get_celular_avisos()
            .row_data(0)
            .unwrap();
    p.v.global::<Ajustes>().invoke_accion(aviso.accion);
    assert_eq!(avisos(&p), "");
}

#[test]
fn quitar_un_equipo_y_dejar_de_sincronizar_piden_confirmacion() {
    let (p, _) = activada(|_| ());
    let mut celular = conectar_celular(&p);
    p.v.invoke_ir(6);
    esperar(&p);
    let otro =
        p.v.global::<Ajustes>()
            .get_celular_equipos()
            .iter()
            .find(|e| !e.este)
            .unwrap();
    p.v.global::<Ajustes>().invoke_quitar_equipo(otro.id);
    assert_eq!(titulo(&p), "¿Quitar Celular de Rosa?");
    p.foto("celular-quitar");
    p.aceptar();
    esperar(&p);
    assert_eq!(
        celular.sincronizar(&p.red.servidor).resultado,
        Resultado::SinAcceso
    );
    assert_eq!(p.v.global::<Ajustes>().get_celular_equipos().row_count(), 1);

    ajustes(&p, "dejar");
    assert_eq!(titulo(&p), "¿Dejar de sincronizar?");
    p.aceptar();
    esperar(&p);
    p.v.invoke_ir(6);
    esperar(&p);
    assert_eq!(estado(&p), 0);
    assert_eq!(p.app.proxima_sincronizacion(), None);
}

// ---------- Elegir con qué datos quedarse ----------

/// Una app activada con «Ana» y otra con «Rosa» que recupera con la hoja.
fn por_elegir() -> (Prueba, Prueba) {
    let (a, hoja) = activada(pedido);
    let b = abrir_en(a.red.clone(), |t| clienta(t, "r", "Rosa"));
    ajustes(&b, "recuperar");
    b.escribir("codigo", 0, &hoja);
    b.aceptar();
    esperar(&b);
    assert_eq!(
        titulo(&b),
        "Elige con qué datos quedarte",
        "{}",
        b.v.get_aviso()
    );
    (a, b)
}

#[test]
fn quedarse_con_los_de_los_otros_equipos_es_lo_recomendado_y_guarda_copia() {
    let (_a, b) = por_elegir();
    b.foto("celular-elegir");
    let opciones = b.campo("datos", 0).2;
    assert_eq!(opciones.elegido, 0);
    assert!(
        opciones
            .segmentos
            .row_data(0)
            .unwrap()
            .contains("recomendado")
    );
    assert!(b.v.get_d_texto().contains("copia"));
    // Puede decidir después: queda pendiente en Ajustes y no se mezcla nada.
    b.v.global::<Formularios>().invoke_cerrar();
    assert_eq!(b.app.proxima_sincronizacion(), None);
    assert_eq!(nombres(&b), ["Rosa"]);
    ajustes(&b, "elegir");
    b.aceptar();
    esperar(&b);
    assert_eq!(nombres(&b), ["Ana"]);
    let copias = nucleo::respaldo::copias_locales(&b.dir.path().join("copias"));
    assert!(copias.iter().any(|c| c.antes_de_importar));
}

#[test]
fn quedarse_con_los_de_este_computador_los_cambia_en_todos() {
    let (a, b) = por_elegir();
    b.elegir_segmento("datos", 1);
    b.aceptar();
    assert_eq!(titulo(&b), "¿Cambiar los datos de todos los equipos?");
    b.foto("celular-confirmar-reemplazo");
    b.aceptar();
    esperar(&b);
    assert_eq!(nombres(&b), ["Rosa"]);
    a.app.vencer_reloj();
    esperar(&a);
    assert_eq!(nombres(&a), ["Rosa"]);
    assert!(
        a.v.get_aviso().contains("Otro equipo reemplazó"),
        "{}",
        a.v.get_aviso()
    );
    a.v.invoke_ir(6);
    esperar(&a);
    assert!(
        avisos(&a).contains("copia de este computador"),
        "{}",
        avisos(&a)
    );
    a.foto("celular-relevo");
}

#[test]
fn un_reemplazo_cortado_se_retoma_al_abrir_otra_vez() {
    let (a, b) = por_elegir();
    b.elegir_segmento("datos", 1);
    b.aceptar();
    // Alcanza a preguntar y abrir, y se corta al enviar.
    b.red.cortar_tras(2);
    b.aceptar();
    esperar(&b);
    assert!(
        b.v.get_aviso().contains("Sin conexión"),
        "{}",
        b.v.get_aviso()
    );
    let (dir, red, llaves) = (b.dir.clone(), b.red.clone(), b.llaves.clone());
    let _ = b.v.hide();
    drop(b);
    red.cortar(false);
    let b = arrancar(dir, red, llaves);
    esperar(&b);
    a.app.vencer_reloj();
    esperar(&a);
    assert_eq!(nombres(&a), ["Rosa"]);
    assert_eq!(nombres(&b), ["Rosa"]);
}

// ---------- Lo que llega mientras ella trabaja ----------

#[test]
fn si_el_pedido_cambio_en_el_celular_al_guardar_avisa_y_junta_los_cambios() {
    let (p, _) = activada(pedido);
    let mut celular = conectar_celular(&p);
    abrir_pedido(&p);
    p.pedido("editar");
    p.escribir("entrega", 0, "8/1");

    let t = celular.t();
    let mut otro = t.detalle_pedido("p1").unwrap().unwrap().editable();
    otro.items[0].precio_unitario = 45_000;
    otro.notas = "Con forro".into();
    t.guardar_pedido(&otro).unwrap();
    celular.al_dia(&p.red.servidor);
    p.app.vencer_reloj();
    esperar(&p);
    // No toca lo que ella está escribiendo.
    assert_eq!(p.valor("entrega", 0), "8/1");
    assert_eq!(p.valor("notas", 0), "");
    assert!(!p.v.get_dialogo());

    p.aceptar();
    assert_eq!(titulo(&p), "Este pedido cambió en el celular");
    p.foto("celular-pedido-cambiado");
    p.aceptar();
    assert!(!p.v.get_dialogo(), "{}", p.v.get_aviso());
    assert_eq!(p.detalle().total, "$45.000");
    assert_eq!(p.detalle().notas, "Con forro");
    assert!(
        p.detalle().resumen.contains("8 de enero"),
        "{}",
        p.detalle().resumen
    );
}

#[test]
fn tambien_puede_descartar_lo_suyo() {
    let (p, _) = activada(pedido);
    let mut celular = conectar_celular(&p);
    abrir_pedido(&p);
    p.pedido("editar");
    p.escribir("notas", 0, "Lo mío");
    let t = celular.t();
    let mut otro = t.detalle_pedido("p1").unwrap().unwrap().editable();
    otro.notas = "Lo del celular".into();
    t.guardar_pedido(&otro).unwrap();
    celular.al_dia(&p.red.servidor);
    p.app.vencer_reloj();
    esperar(&p);
    p.aceptar();
    p.elegir_segmento("salida", 1);
    p.aceptar();
    assert!(!p.v.get_dialogo());
    assert!(!p.v.global::<Pedidos>().get_editando());
    assert_eq!(p.detalle().notas, "Lo del celular");
}

#[test]
fn editar_una_clienta_no_pisa_lo_que_llego_mientras_tanto() {
    let (p, _) = activada(pedido);
    let mut celular = conectar_celular(&p);
    p.v.invoke_ir(3);
    esperar(&p);
    p.v.global::<Clientas>().invoke_elegir(0);
    p.v.global::<Clientas>().invoke_accion("editar".into());
    p.escribir("notas", 0, "Prefiere tardes");
    let t = celular.t();
    let mut ana = t.clienta("c1").unwrap().unwrap();
    ana.telefono = "9 1111 2222".into();
    t.guardar_clienta(&ana).unwrap();
    celular.al_dia(&p.red.servidor);
    p.app.vencer_reloj();
    esperar(&p);
    assert_eq!(p.valor("telefono", 0), "", "el diálogo abierto no se toca");
    p.aceptar_y_cerrar();
    let ficha = p.v.global::<Clientas>().get_ficha();
    assert_eq!(ficha.resumen, "9 1111 2222");
    assert_eq!(ficha.notas, "Prefiere tardes");
}

#[test]
fn al_recibir_no_pierde_el_foco_ni_la_busqueda() {
    let (p, _) = activada(|t| {
        for n in 0..40 {
            clienta(t, &format!("c{n}"), &format!("Clienta {n:02}"));
        }
    });
    let mut celular = conectar_celular(&p);
    p.v.invoke_ir(3);
    esperar(&p);
    // Ctrl+F y escribe en la búsqueda; después baja la lista.
    let tecla = |texto: slint::SharedString| {
        use slint::platform::WindowEvent::{KeyPressed, KeyReleased};
        p.v.window().dispatch_event(KeyPressed {
            text: texto.clone(),
        });
        p.v.window().dispatch_event(KeyReleased { text: texto });
    };
    let control: slint::SharedString = slint::platform::Key::Control.into();
    p.v.window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed {
            text: control.clone(),
        });
    tecla("f".into());
    p.v.window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased { text: control });
    tecla("C".into());
    assert_eq!(p.v.global::<Clientas>().get_buscar(), "C");
    p.v.window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(300.0, 500.0),
            delta_x: 0.0,
            delta_y: -600.0,
        });
    let lista = || {
        slint::platform::update_timers_and_animations();
        std::thread::sleep(Duration::from_millis(300));
        slint::platform::update_timers_and_animations();
        let foto = p.v.window().take_snapshot().unwrap();
        let ancho = foto.width() as usize;
        // La columna de la lista, bajo el buscador.
        (200..700)
            .flat_map(|y| foto.as_slice()[y * ancho + 180..y * ancho + 500].to_vec())
            .collect::<Vec<_>>()
    };
    let antes = lista();
    celular
        .t()
        .gastar("g", 1000, Local::now().date_naive(), "hilo")
        .unwrap();
    celular.al_dia(&p.red.servidor);
    p.app.vencer_reloj();
    esperar(&p);
    assert!(lista() == antes, "la lista se movió");
    tecla("l".into());
    assert_eq!(
        p.v.global::<Clientas>().get_buscar(),
        "Cl",
        "perdió el foco"
    );
}

#[test]
fn cerrar_la_ventana_no_espera_a_la_red() {
    let (p, _) = activada(|_| ());
    p.red.detener(true);
    p.app.vencer_reloj();
    assert!(p.app.red_ocupada() && !p.v.get_ocupado());
    p.v.window()
        .dispatch_event(slint::platform::WindowEvent::CloseRequested);
    assert!(!p.v.window().is_visible());
    p.red.detener(false);
}

// ---------- Copias ----------

/// Activada, con una copia cifrada hecha antes de agregar a «Berta».
fn con_copia() -> (Prueba, std::path::PathBuf) {
    let (p, _) = activada(pedido);
    let copia = p.dir.path().join("vieja.taller");
    nucleo::respaldo::exportar(&p.dir.path().join("taller.db"), &copia, "clave larga").unwrap();
    nueva_clienta(&p, "Berta");
    p.app.vencer_reloj();
    esperar(&p);
    *p.archivo.borrow_mut() = Some(copia.clone());
    (p, copia)
}

fn importar(p: &Prueba, opcion: usize) {
    ajustes(p, "importar");
    p.escribir("clave", 0, "clave larga");
    p.elegir_segmento("equipos", opcion);
    p.aceptar();
    p.esperar();
    esperar(p);
}

#[test]
fn importar_con_sincronizacion_pregunta_y_solo_reparar_vuelve_a_lo_ultimo() {
    let (p, _) = con_copia();
    ajustes(&p, "importar");
    let opciones = p.campo("equipos", 0).2.segmentos;
    assert_eq!(
        [opciones.row_data(0).unwrap(), opciones.row_data(1).unwrap()],
        [
            "Solo reparar este computador",
            "Volver todos los equipos a esta copia"
        ]
    );
    p.foto("celular-importar");
    p.v.global::<Formularios>().invoke_cerrar();
    importar(&p, 0);
    assert_eq!(nombres(&p), ["Ana", "Berta"]);
}

#[test]
fn importar_y_volver_todos_a_la_copia() {
    let (p, _) = con_copia();
    let mut celular = conectar_celular(&p);
    *p.archivo.borrow_mut() = Some(p.dir.path().join("vieja.taller"));
    importar(&p, 1);
    assert_eq!(nombres(&p), ["Ana"]);
    celular.al_dia(&p.red.servidor);
    assert_eq!(celular.clientas(), ["Ana"]);
}

#[test]
fn sin_internet_no_se_vuelve_a_todos_y_no_se_importa() {
    let (p, _) = con_copia();
    p.red.cortar(true);
    importar(&p, 1);
    assert!(
        p.v.get_aviso().contains("No se cambió nada"),
        "{}",
        p.v.get_aviso()
    );
    assert_eq!(nombres(&p), ["Ana", "Berta"]);
}

#[test]
fn una_restauracion_hecha_al_arrancar_tambien_pregunta() {
    let (p, _) = activada(pedido);
    let base = p.dir.path().join("taller.db");
    let copias = p.dir.path().join("copias");
    let hoy = Local::now().date_naive();
    nucleo::Taller::abrir(&base)
        .unwrap()
        .respaldo_diario(&copias, hoy)
        .unwrap();
    let (dir, red, llaves) = (p.dir.clone(), p.red.clone(), p.llaves.clone());
    let _ = p.v.hide();
    drop(p);
    fs::write(&base, "dañada".repeat(500)).unwrap();
    struct Si;
    impl ventana::arranque::Mensajes for Si {
        fn avisar(&self, _: &str) {}
        fn preguntar(&self, _: &str) -> bool {
            true
        }
    }
    drop(ventana::arranque::abrir(&base, &copias, hoy, &Si).unwrap());
    let antes = red.servidor.pedidas().len();
    let p = arrancar(dir, red, llaves);
    esperar(&p);
    assert_eq!(titulo(&p), "Recuperaste una copia");
    assert_eq!(
        p.red.servidor.pedidas().len(),
        antes,
        "nada se envía ni se recibe antes"
    );
    assert_eq!(p.app.proxima_sincronizacion(), None);
    p.foto("celular-tras-restaurar");
    // Aunque la cierre, vuelve a preguntar.
    p.v.global::<Formularios>().invoke_cerrar();
    p.v.invoke_ir(6);
    esperar(&p);
    assert!(avisos(&p).contains("copia"), "{}", avisos(&p));
    ajustes(&p, "elegir");
    p.aceptar();
    esperar(&p);
    assert_eq!(
        p.app.proxima_sincronizacion(),
        Some(Duration::from_secs(60))
    );
}

// ---------- La hora ----------

#[test]
fn con_la_hora_mal_avisa_y_despues_ofrece_reparar() {
    let (p, _) = activada(|_| ());
    p.red.servidor.con(|e| e.desfase = 30 * 3_600_000);
    nueva_clienta(&p, "Ana");
    p.app.vencer_reloj();
    esperar(&p);
    assert!(
        p.v.get_aviso().contains("fecha y hora"),
        "{}",
        p.v.get_aviso()
    );
    assert!(!avisos(&p).contains("Reparar"));
    p.red.servidor.con(|e| e.desfase = 0);

    // Algo anotado con el reloj tres días adelante.
    let (dir, red, llaves) = (p.dir.clone(), p.red.clone(), p.llaves.clone());
    let _ = p.v.hide();
    drop(p);
    let conn = rusqlite::Connection::open(dir.path().join("taller.db")).unwrap();
    let equipo: String = conn
        .query_row("SELECT id FROM equipo", [], |f| f.get(0))
        .unwrap();
    let ms = chrono::Utc::now().timestamp_millis() + 3 * 86_400_000;
    conn.execute(
        "UPDATE equipo SET ultimo_reloj = ?1",
        [format!("{ms:013}-0000-{equipo}")],
    )
    .unwrap();
    drop(conn);
    let p = arrancar(dir, red, llaves);
    esperar(&p);
    nueva_clienta(&p, "Futura");
    p.app.vencer_reloj();
    esperar(&p);
    p.v.invoke_ir(6);
    esperar(&p);
    assert!(avisos(&p).contains("fecha adelantada"), "{}", avisos(&p));
    p.foto("celular-reparar-hora");
    ajustes(&p, "reparar");
    p.aceptar();
    esperar(&p);
    p.app.vencer_reloj();
    esperar(&p);
    assert!(
        lineas(&p).contains("No hay cambios por enviar"),
        "{}",
        lineas(&p)
    );
    assert!(!avisos(&p).contains("adelantada"));
}

#[test]
fn abrir_otra_vez_con_llaves_sincroniza_sola() {
    let (p, _) = activada(|_| ());
    let (dir, red, llaves): (_, Arc<RedFalsa>, Llaves) =
        (p.dir.clone(), p.red.clone(), p.llaves.clone());
    let _ = p.v.hide();
    drop(p);
    let antes = red.servidor.pedidas().len();
    let p = arrancar(dir, red, llaves);
    esperar(&p);
    assert!(p.red.servidor.pedidas().len() > antes);
}

#[test]
fn enter_en_el_aviso_del_pedido_cambiado_no_descarta_lo_suyo() {
    let (p, _) = activada(pedido);
    let mut celular = conectar_celular(&p);
    abrir_pedido(&p);
    p.pedido("editar");
    p.escribir("notas", 0, "Lo mío");
    let t = celular.t();
    let mut otro = t.detalle_pedido("p1").unwrap().unwrap().editable();
    otro.items[0].precio_unitario = 45_000;
    t.guardar_pedido(&otro).unwrap();
    celular.al_dia(&p.red.servidor);
    p.app.vencer_reloj();
    esperar(&p);
    p.aceptar();
    assert_eq!(titulo(&p), "Este pedido cambió en el celular");
    slint::platform::update_timers_and_animations();
    let tecla: slint::SharedString = slint::platform::Key::Return.into();
    p.v.window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed {
            text: tecla.clone(),
        });
    p.v.window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased { text: tecla });
    assert!(!p.v.get_dialogo());
    assert_eq!(p.detalle().notas, "Lo mío", "Enter descartó lo suyo");
    assert_eq!(p.detalle().total, "$45.000");
}

#[test]
fn una_respuesta_que_llega_mientras_recupera_una_copia_no_desbloquea_la_ventana() {
    let (p, _) = con_copia();
    p.v.invoke_ir(6);
    esperar(&p);
    p.v.global::<Ajustes>().invoke_accion("importar".into());
    p.escribir("clave", 0, "clave larga");
    // Una sincronización de fondo en camino, y su respuesta llega durante la recuperación.
    p.app.vencer_reloj();
    p.aceptar();
    std::thread::sleep(Duration::from_millis(100));
    slint::platform::update_timers_and_animations();
    assert!(p.v.get_ocupado(), "se desbloqueó a mitad del trabajo");
    p.esperar();
    esperar(&p);
    assert_eq!(nombres(&p), ["Ana", "Berta"]);
    assert_eq!(
        p.app.proxima_sincronizacion(),
        Some(Duration::from_secs(60))
    );
}

#[test]
fn si_la_recuperacion_falla_se_sigue_sincronizando() {
    let (p, _) = con_copia();
    ajustes(&p, "importar");
    p.escribir("clave", 0, "otra clave");
    p.aceptar();
    p.esperar();
    esperar(&p);
    assert!(p.v.get_aviso().contains("no es esa"), "{}", p.v.get_aviso());
    assert_eq!(
        p.app.proxima_sincronizacion(),
        Some(Duration::from_secs(60))
    );
}

#[test]
fn un_aviso_que_sigue_valiendo_no_vuelve_a_salir_cada_minuto() {
    let (p, _) = activada(|_| ());
    p.red.servidor.con(|e| e.desfase = 30 * 3_600_000);
    p.app.vencer_reloj();
    esperar(&p);
    assert!(
        p.v.get_aviso().contains("fecha y hora"),
        "{}",
        p.v.get_aviso()
    );
    p.v.invoke_cerrar_aviso();
    p.app.vencer_reloj();
    esperar(&p);
    assert_eq!(p.v.get_aviso(), "");
    // Si ella lo pide, sí se le contesta.
    sincronizar(&p);
    assert!(p.v.get_aviso().contains("fecha"), "{}", p.v.get_aviso());
}

// ---------- La marca de una copia recuperada ----------

fn junto(p: &Prueba, sufijo: &str) -> std::path::PathBuf {
    p.dir.path().join(format!("taller.db{sufijo}"))
}

/// Cierra la app y la vuelve a abrir sobre los mismos datos, haciendo algo entremedio.
fn reabrir(p: Prueba, entremedio: impl FnOnce(&std::path::Path)) -> Prueba {
    let (dir, red, llaves) = (p.dir.clone(), p.red.clone(), p.llaves.clone());
    let _ = p.v.hide();
    drop(p);
    entremedio(dir.path());
    let p = arrancar(dir, red, llaves);
    esperar(&p);
    p
}

#[test]
fn un_reemplazo_de_copia_que_termina_de_fondo_quita_la_marca() {
    let (p, _) = con_copia();
    ajustes(&p, "importar");
    p.escribir("clave", 0, "clave larga");
    p.elegir_segmento("equipos", 1);
    // Comprueba, pregunta y abre; se corta al enviar.
    p.red.cortar_tras(3);
    p.aceptar();
    p.esperar();
    esperar(&p);
    assert!(junto(&p, ".restaurada").exists(), "{}", p.v.get_aviso());
    p.red.cortar(false);
    p.app.vencer_reloj();
    esperar(&p);
    assert!(!junto(&p, ".restaurada").exists());
    assert_eq!(
        p.app.proxima_sincronizacion(),
        Some(Duration::from_secs(60))
    );
}

#[test]
fn con_la_marca_pendiente_nada_sincroniza_sin_preguntar() {
    let (p, _) = activada(pedido);
    let p = reabrir(p, |dir| {
        fs::write(dir.join("taller.db.restaurada"), "").unwrap()
    });
    assert_eq!(titulo(&p), "Recuperaste una copia");
    for accion in ["ahora", "conectar"] {
        p.v.global::<Formularios>().invoke_cerrar();
        p.v.invoke_ir(6);
        esperar(&p);
        let antes = p.red.servidor.pedidas().len();
        p.v.global::<Ajustes>().invoke_accion(accion.into());
        esperar(&p);
        assert_eq!(titulo(&p), "Recuperaste una copia", "{accion}");
        let nuevas = p.red.servidor.pedidas()[antes..].to_vec();
        assert!(
            !nuevas
                .iter()
                .any(|r| r.contains("operaciones") || r.contains("invitaciones")),
            "{accion}: {nuevas:?}"
        );
    }
}

// ---------- Llaves que no se pueden leer ----------

#[test]
fn con_las_llaves_danadas_se_puede_quitarlas() {
    let (p, _) = activada(pedido);
    let llaves = p.llaves.clone();
    let p = reabrir(p, |_| *llaves.0.lock().unwrap() = Some(b"basura".to_vec()));
    p.v.invoke_ir(6);
    esperar(&p);
    assert_eq!(estado(&p), 4);
    assert!(avisos(&p).contains("llaves"), "{}", avisos(&p));
    assert!(
        p.app.proxima_sincronizacion().is_some(),
        "se vuelve a probar"
    );
    p.foto("celular-llaves-danadas");
    ajustes(&p, "llaves");
    assert_eq!(titulo(&p), "¿Quitar las llaves dañadas?");
    p.aceptar();
    esperar(&p);
    p.v.invoke_ir(6);
    esperar(&p);
    assert_eq!(estado(&p), 0, "{}", p.v.get_aviso());
    assert_eq!(p.app.proxima_sincronizacion(), None);
    assert_eq!(nombres(&p), ["Ana"]);
}

#[test]
fn un_fallo_pasajero_al_leer_las_llaves_no_detiene_la_sincronizacion() {
    let (p, _) = activada(|_| ());
    let buenas = p.llaves.0.lock().unwrap().clone();
    *p.llaves.0.lock().unwrap() = Some(b"a medias".to_vec());
    p.app.vencer_reloj();
    esperar(&p);
    assert!(p.app.proxima_sincronizacion().is_some());
    *p.llaves.0.lock().unwrap() = buenas;
    let antes = p.red.servidor.pedidas().len();
    p.app.vencer_reloj();
    esperar(&p);
    assert!(p.red.servidor.pedidas().len() > antes);
}

// ---------- Avisos ----------

#[test]
fn el_aviso_de_un_reemplazo_queda_anotado_aunque_se_cierre_antes_de_terminar() {
    let (p, _) = activada(pedido);
    let mut celular = conectar_celular(&p);
    celular
        .t()
        .gastar("g", 1000, Local::now().date_naive(), "hilo")
        .unwrap();
    celular.correr(&p.red.servidor, Tarea::reemplazar_los_de_todos());
    // Pasan el 409 y la descarga; la siguiente petición se queda esperando.
    p.red.detener_tras(2);
    p.app.vencer_reloj();
    let avisos = junto(&p, ".avisos");
    let desde = Instant::now();
    while p.red.servidor.pedidas().is_empty() || p.app.red_ocupada() {
        slint::platform::update_timers_and_animations();
        std::thread::sleep(Duration::from_millis(5));
        if desde.elapsed() > Duration::from_secs(2) {
            break;
        }
    }
    assert!(p.app.red_ocupada(), "la tarea sigue en curso");
    let texto = fs::read_to_string(&avisos).unwrap_or_default();
    assert!(texto.contains("Otro equipo reemplazó"), "{texto:?}");
    p.red.detener(false);
    esperar(&p);
    let texto = fs::read_to_string(&avisos).unwrap();
    assert_eq!(texto.matches("Otro equipo reemplazó").count(), 1, "{texto}");
}

#[test]
fn entendido_quita_solo_ese_aviso() {
    let (p, _) = activada(|_| ());
    fs::write(junto(&p, ".avisos"), "Primero\nSegundo").unwrap();
    p.v.invoke_ir(6);
    esperar(&p);
    let primero =
        p.v.global::<Ajustes>()
            .get_celular_avisos()
            .iter()
            .find(|a| a.texto == "Primero")
            .unwrap();
    p.v.global::<Ajustes>().invoke_accion(primero.accion);
    esperar(&p);
    assert_eq!(avisos(&p), "Segundo");
}

// ---------- Sin red al elegir ----------

#[test]
fn sin_red_al_elegir_no_promete_nada_y_al_abrir_vuelve_a_preguntar() {
    let (_a, b) = por_elegir();
    b.red.cortar(true);
    b.aceptar();
    esperar(&b);
    assert!(
        b.v.get_aviso().contains("No se cambió nada"),
        "{}",
        b.v.get_aviso()
    );
    assert!(
        !b.v.get_aviso().contains("Se enviará"),
        "{}",
        b.v.get_aviso()
    );
    assert!(!lineas(&b).contains("Se enviará"), "{}", lineas(&b));
    b.red.cortar(false);
    let b = reabrir(b, |_| {});
    assert_eq!(
        titulo(&b),
        "Elige con qué datos quedarte",
        "{}",
        b.v.get_aviso()
    );
}

// ---------- La hora ----------

#[test]
fn no_se_invita_a_un_celular_sin_haber_podido_enviar() {
    let (p, _) = activada(pedido);
    p.red.servidor.con(|e| e.desfase = 30 * 3_600_000);
    nueva_clienta(&p, "Berta");
    ajustes(&p, "conectar");
    assert!(!p.v.get_dialogo(), "{}", titulo(&p));
    assert!(p.v.get_aviso().contains("fecha"), "{}", p.v.get_aviso());
    assert!(
        !p.red
            .servidor
            .pedidas()
            .iter()
            .any(|r| r.contains("invitaciones"))
    );
}

/// Deja el reloj del equipo tres días adelante.
fn adelantar(base: &std::path::Path) {
    let conn = rusqlite::Connection::open(base).unwrap();
    let equipo: String = conn
        .query_row("SELECT id FROM equipo", [], |f| f.get(0))
        .unwrap();
    let ms = chrono::Utc::now().timestamp_millis() + 3 * 86_400_000;
    conn.execute(
        "UPDATE equipo SET ultimo_reloj = ?1",
        [format!("{ms:013}-0000-{equipo}")],
    )
    .unwrap();
}

#[test]
fn al_llevar_lo_propio_a_todos_se_dice_lo_que_no_paso() {
    let (a, hoja) = activada(pedido);
    let b = abrir_en(a.red.clone(), |t| clienta(t, "r", "Rosa"));
    let b = reabrir(b, |dir| {
        let base = dir.join("taller.db");
        adelantar(&base);
        clienta(&mut nucleo::Taller::abrir(&base).unwrap(), "f", "Futura");
    });
    ajustes(&b, "recuperar");
    b.escribir("codigo", 0, &hoja);
    b.aceptar();
    esperar(&b);
    b.elegir_segmento("datos", 1);
    b.aceptar();
    b.aceptar();
    esperar(&b);
    assert!(
        b.v.get_aviso().contains("con un detalle"),
        "{}",
        b.v.get_aviso()
    );
    b.v.invoke_ir(6);
    esperar(&b);
    assert!(avisos(&b).contains("no se pudo pasar"), "{}", avisos(&b));
    assert!(
        !avisos(&b).contains("Todos los equipos tienen ahora"),
        "{}",
        avisos(&b)
    );
}

// ---------- Trabajos con archivos ----------

#[test]
fn una_sincronizacion_de_fondo_no_desbloquea_la_ventana_mientras_guarda_una_copia() {
    let (p, _) = activada(pedido);
    p.v.invoke_ir(6);
    esperar(&p);
    *p.archivo.borrow_mut() = Some(p.dir.path().join("mia.taller"));
    p.v.global::<Ajustes>().invoke_accion("exportar".into());
    p.escribir("una", 0, "clave larga");
    p.escribir("dos", 0, "clave larga");
    p.app.vencer_reloj();
    p.aceptar();
    assert!(p.v.get_ocupado());
    let desde = Instant::now();
    while p.app.red_ocupada() {
        slint::platform::update_timers_and_animations();
        std::thread::sleep(Duration::from_millis(5));
        assert!(desde.elapsed() < Duration::from_secs(10));
    }
    assert!(
        p.v.get_ocupado() || p.dir.path().join("mia.taller").exists(),
        "se desbloqueó a mitad de la copia"
    );
    p.esperar();
}

#[test]
fn al_abrir_se_borran_las_copias_sin_cifrar_que_quedaron_a_medias() {
    let (p, _) = activada(pedido);
    let p = reabrir(p, |dir| {
        for nombre in [
            "taller.db.exportar",
            "taller.db.exportar-wal",
            "taller.db.importar",
        ] {
            fs::write(dir.join(nombre), "datos a la vista").unwrap();
        }
    });
    for sufijo in [".exportar", ".exportar-wal", ".importar"] {
        assert!(!junto(&p, sufijo).exists(), "{sufijo}");
    }
}

// ---------- Un pedido que ya no está ----------

#[test]
fn guardar_un_pedido_que_desaparecio_no_lo_crea_de_nuevo() {
    let (p, _) = activada(pedido);
    let mut celular = conectar_celular(&p);
    abrir_pedido(&p);
    p.pedido("editar");
    p.escribir("notas", 0, "Lo mío");
    // El otro equipo vuelve todo a unos datos con la clienta pero sin ese pedido.
    let mut otro = Aparato::nuevo();
    clienta(otro.t(), "c1", "Ana");
    let codigo = celular.invitar(&p.red.servidor);
    let tarea = otro.motor().vincular(&codigo, "Tablet").unwrap();
    otro.correr(&p.red.servidor, tarea);
    otro.correr(&p.red.servidor, Tarea::reemplazar_los_de_todos());
    p.app.vencer_reloj();
    esperar(&p);
    p.aceptar();
    assert!(
        p.v.get_aviso().contains("ya no está"),
        "{}",
        p.v.get_aviso()
    );
    assert_eq!(p.valor("notas", 0), "Lo mío", "no se pierde lo escrito");
    let p = reabrir(p, |_| {});
    p.v.invoke_ir(1);
    esperar(&p);
    assert_eq!(
        p.v.global::<Pedidos>().get_lista().row_count(),
        0,
        "se creó de nuevo"
    );
}

#[test]
fn cambiar_un_taller_grande_no_congela_la_ventana() {
    let (p, _) = activada(pedido);
    let mut celular = conectar_celular(&p);
    let muchas = (0..2_500)
        .map(|n| nucleo::Cambio {
            tabla: "clienta",
            id: nucleo::identificadores::nuevo(),
            campos: vec![
                ("nombre", serde_json::json!(format!("c{n}"))),
                ("creado_en", serde_json::json!(1)),
            ],
        })
        .collect();
    celular.t().registrar(muchas).unwrap();
    celular.correr(&p.red.servidor, Tarea::reemplazar_los_de_todos());
    p.app.vencer_reloj();
    // Es una sincronización de fondo: solo se ocupa mientras aplica, en otro hilo.
    let mut ocupada = false;
    let desde = Instant::now();
    while p.app.red_ocupada() {
        slint::platform::update_timers_and_animations();
        ocupada |= p.v.get_ocupado();
        std::thread::sleep(Duration::from_millis(2));
        assert!(desde.elapsed() < Duration::from_secs(60));
    }
    assert!(ocupada, "aplicó en el hilo de la ventana");
    assert!(!p.v.get_ocupado());
    assert_eq!(nombres(&p).len(), 2_501);
}
