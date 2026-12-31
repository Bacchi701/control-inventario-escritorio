//! El motor contra el servidor falso: el recorrido normal y los casos raros.

#[path = "comun/taller.rs"]
mod ayudas;
mod comun;
#[path = "comun/equipo.rs"]
mod equipo;
#[path = "comun/servidor.rs"]
mod servidor;

use std::time::Duration;

use ayudas::{borrador, clienta, comprar, dia, id, item, material, material_de};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use comun::{EQUIPO_B, filas, op, volcado};
use equipo::*;
use nucleo::Error;
use nucleo::calculo::Estado;
use nucleo::respaldo::{ResultadoImportar, restaurar};
use nucleo::sincronizacion::*;
use rusqlite::Connection;
use serde_json::json;
use servidor::*;

/// Anota de todo un poco, con nombres que dicen quién fue.
fn anotar(a: &mut Aparato, quien: &str) {
    let t = a.t();
    let c = clienta(t, &format!("Clienta de {quien}"));
    let tela = material(t, &format!("Tela de {quien}"));
    comprar(t, &tela, 10_000, 40_000, "2026-03-02");
    let pedido = t
        .guardar_pedido(&borrador(
            &c,
            vec![item("Falda", 20_000, vec![material_de(&tela, 1_500)])],
        ))
        .unwrap();
    t.cambiar_estado(&pedido, Estado::Confirmado, &[], false, dia("2026-03-03"))
        .unwrap();
    t.pagar(&id(), &pedido, 5_000, dia("2026-03-04"), false)
        .unwrap();
}

fn iguales(equipos: &mut [&mut Aparato]) {
    let primero = volcado(equipos[0].t());
    assert!(!primero.is_empty());
    for otro in &mut equipos[1..] {
        assert_eq!(volcado(otro.t()), primero);
    }
}

fn copias_antes(a: &Aparato) -> Vec<std::path::PathBuf> {
    nucleo::respaldo::copias_locales(&a.copias())
        .into_iter()
        .filter(|c| c.antes_de_importar)
        .map(|c| c.ruta)
        .collect()
}

fn clientas_de(ruta: &std::path::Path) -> Vec<String> {
    let conn = Connection::open(ruta).unwrap();
    let mut consulta = conn
        .prepare("SELECT nombre FROM clienta ORDER BY nombre")
        .unwrap();
    consulta
        .query_map([], |f| f.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn crear_vincular_y_quedar_iguales() {
    let s = Servidor::default();
    let (mut a, mut b) = (Aparato::nuevo(), Aparato::nuevo());
    anotar(&mut a, "Ana");
    let propias = a.pendientes();
    let fin = a.crear(&s);
    assert_eq!(fin.resultado, Resultado::Sincronizado);
    assert_eq!(fin.informe.enviadas, propias);
    assert_eq!(a.pendientes(), 0);
    let estado = a.motor().estado(a.t()).unwrap();
    assert_eq!(estado.conexion, Conexion::Activa);
    assert!(estado.hoja_sin_guardar);

    let fin = b.vincular(&s, &mut a);
    assert_eq!(fin.resultado, Resultado::Sincronizado);
    assert_eq!(fin.informe.recibidas, propias);
    iguales(&mut [&mut a, &mut b]);
    assert!(!b.motor().estado(b.t()).unwrap().hoja_sin_guardar);
    // Nada de lo que viaja lleva nombres ni importes a la vista.
    s.espacio(|e| {
        for (_, c) in &e.vigente.operaciones {
            let bytes = URL_SAFE_NO_PAD.decode(c).unwrap();
            for claro in ["Clienta", "clienta", "Falda"] {
                assert!(!bytes.windows(claro.len()).any(|v| v == claro.as_bytes()));
            }
        }
    });
}

#[test]
fn la_hoja_de_recuperacion_sirve_hasta_que_se_confirma_y_recupera_todo() {
    let s = Servidor::default();
    let (mut a, mut c) = (Aparato::nuevo(), Aparato::nuevo());
    anotar(&mut a, "Ana");
    a.crear(&s);
    let hoja = a.motor().hoja_de_recuperacion().unwrap().unwrap();
    assert!(matches!(
        Codigo::leer(&hoja),
        Some(Codigo::Recuperar { .. })
    ));
    a.motor().hoja_guardada().unwrap();
    assert!(a.motor().hoja_de_recuperacion().unwrap().is_none());
    assert!(!a.motor().estado(a.t()).unwrap().hoja_sin_guardar);

    let tarea = c.motor().recuperar(&hoja, "Nuevo").unwrap();
    assert_eq!(c.correr(&s, tarea).resultado, Resultado::Sincronizado);
    iguales(&mut [&mut a, &mut c]);
}

#[test]
fn un_codigo_de_instalacion_equivocado_no_deja_nada_guardado() {
    let s = Servidor::default();
    let mut a = Aparato::nuevo();
    let tarea = a.motor().crear(&activacion("otro"), "PC").unwrap();
    let fin = a.correr(&s, tarea);
    assert_eq!(fin.resultado, Resultado::Rechazado(Rechazo::Codigo));
    assert!(a.llaves.0.lock().unwrap().is_none());
}

#[test]
fn crear_vincular_y_recuperar_rechazan_lo_que_no_corresponde() {
    let s = Servidor::default();
    let (mut a, b) = (Aparato::nuevo(), Aparato::nuevo());
    let activar = activacion(INSTALACION);
    assert!(matches!(
        b.motor().vincular(&activar, "x"),
        Err(Error::DatoInvalido("código"))
    ));
    assert!(matches!(
        b.motor().recuperar("hola", "x"),
        Err(Error::DatoInvalido("código"))
    ));
    assert!(matches!(
        b.motor().crear(&activar, ""),
        Err(Error::DatoInvalido("nombre del equipo"))
    ));
    assert!(matches!(
        b.motor().crear(&activar, &"ñ".repeat(61)),
        Err(Error::DatoInvalido("nombre del equipo"))
    ));
    a.crear(&s);
    assert!(matches!(
        a.motor().crear(&activar, "PC"),
        Err(Error::DatoInvalido("sincronización activa"))
    ));
}

#[test]
fn una_invitacion_usada_no_sirve_otra_vez() {
    let s = Servidor::default();
    let mut a = Aparato::nuevo();
    a.crear(&s);
    let codigo = a.invitar(&s);
    let (mut b, mut c) = (Aparato::nuevo(), Aparato::nuevo());
    let tarea = b.motor().vincular(&codigo, "B").unwrap();
    assert_eq!(b.correr(&s, tarea).resultado, Resultado::Sincronizado);
    let tarea = c.motor().vincular(&codigo, "C").unwrap();
    assert_eq!(
        c.correr(&s, tarea).resultado,
        Resultado::Rechazado(Rechazo::Codigo)
    );
}

#[test]
fn listar_revocar_y_el_revocado_conserva_sus_datos() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    anotar(&mut b, "Rosa");
    let Resultado::Equipos(equipos) = a.correr(&s, Tarea::listar_equipos()).resultado else {
        panic!("sin lista");
    };
    let mut nombres: Vec<_> = equipos
        .iter()
        .map(|e| (e.nombre.clone().unwrap(), e.este))
        .collect();
    nombres.sort();
    assert_eq!(
        nombres,
        [
            ("Celular de Rosa".to_owned(), false),
            ("Computador".to_owned(), true)
        ]
    );
    let otro = equipos.iter().find(|e| !e.este).unwrap().id.clone();
    assert_eq!(
        a.correr(&s, Tarea::revocar(otro)).resultado,
        Resultado::Revocado
    );

    let antes = volcado(b.t());
    assert_eq!(b.sincronizar(&s).resultado, Resultado::SinAcceso);
    assert_eq!(volcado(b.t()), antes);
    assert!(b.llaves.0.lock().unwrap().is_none());
    assert_eq!(b.sincronizar(&s).resultado, Resultado::SinConfigurar);
    assert!(b.pendientes() > 0);
}

#[test]
fn un_401_que_no_es_del_servidor_no_borra_las_llaves() {
    struct Portal;
    impl Transporte for Portal {
        fn pedir(
            &self,
            _: Metodo,
            _: &str,
            _: Option<&str>,
            _: Option<&[u8]>,
        ) -> Result<Respuesta, SinRed> {
            Ok(Respuesta {
                estado: 401,
                cuerpo: b"<html>inicia sesion</html>".to_vec(),
            })
        }
    }
    let s = Servidor::default();
    let mut a = Aparato::nuevo();
    a.crear(&s);
    assert_eq!(
        a.sincronizar(&Portal).resultado,
        Resultado::Fallo(Fallo::Servidor)
    );
    assert!(a.llaves.0.lock().unwrap().is_some());
}

#[test]
fn dejar_de_sincronizar_con_red_y_sin_ella() {
    struct Cortada;
    impl Transporte for Cortada {
        fn pedir(
            &self,
            _: Metodo,
            _: &str,
            _: Option<&str>,
            _: Option<&[u8]>,
        ) -> Result<Respuesta, SinRed> {
            Err(SinRed)
        }
    }
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    assert_eq!(
        b.correr(&s, Tarea::dejar()).resultado,
        Resultado::Dejado {
            conviene_revocar: false
        }
    );
    assert!(b.llaves.0.lock().unwrap().is_none());
    assert_eq!(
        a.correr(&Cortada, Tarea::dejar()).resultado,
        Resultado::Dejado {
            conviene_revocar: true
        }
    );
    assert!(a.llaves.0.lock().unwrap().is_none());
    assert_eq!(
        filas(a.t(), "SELECT generacion FROM sincronizacion"),
        ["generacion=1"]
    );
}

#[test]
fn volver_al_mismo_taller_sigue_desde_donde_estaba() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    anotar(&mut a, "Ana");
    a.al_dia(&s);
    b.al_dia(&s);
    b.correr(&s, Tarea::dejar());
    anotar(&mut b, "Rosa");
    let fin = b.vincular(&s, &mut a);
    assert_eq!(fin.resultado, Resultado::Sincronizado);
    assert_eq!(fin.informe.recibidas, 0);
    a.al_dia(&s);
    iguales(&mut [&mut a, &mut b]);
}

#[test]
fn dos_y_tres_equipos_sin_red_terminan_iguales_en_cualquier_orden() {
    let ordenes: [&[usize]; 6] = [
        &[0, 1, 2],
        &[0, 2, 1],
        &[1, 0, 2],
        &[1, 2, 0],
        &[2, 0, 1],
        &[2, 1, 0],
    ];
    for cuantos in [2, 3] {
        for orden in ordenes {
            let s = Servidor::default();
            s.con(|e| e.por_entrega = 4);
            let (a, b) = pareja(&s);
            let mut equipos = vec![a, b];
            if cuantos == 3 {
                let mut c = Aparato::nuevo();
                assert_eq!(
                    c.vincular(&s, &mut equipos[0]).resultado,
                    Resultado::Sincronizado
                );
                equipos.push(c);
            }
            anotar(&mut equipos[0], "compartida");
            for i in [0]
                .iter()
                .chain(orden.iter().filter(|i| **i < cuantos && **i != 0))
            {
                equipos[*i].al_dia(&s);
            }
            // Todos tocan lo mismo y anotan cosas suyas, sin red.
            let ficha = equipos[0].t().clientas("").unwrap()[0].id.clone();
            for (i, e) in equipos.iter_mut().enumerate() {
                let mut c = e.t().clienta(&ficha).unwrap().unwrap();
                c.telefono = format!("tel {i}");
                e.t().guardar_clienta(&c).unwrap();
                anotar(e, &format!("equipo {i}"));
            }
            for _ in 0..2 {
                for &i in orden.iter().filter(|i| **i < cuantos) {
                    equipos[i].al_dia(&s);
                }
            }
            let mut refs: Vec<&mut Aparato> = equipos.iter_mut().collect();
            iguales(&mut refs);
            assert_eq!(refs[0].clientas().len(), 1 + cuantos);
        }
    }
}

#[test]
fn muchas_operaciones_grandes_se_reparten_en_varios_envios() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    let notas = "ñ".repeat(4_000);
    for n in 0..450 {
        let c = nucleo::repos::Clienta {
            id: id(),
            nombre: format!("c{n}"),
            notas: notas.clone(),
            ..Default::default()
        };
        a.t().guardar_clienta(&c).unwrap();
    }
    let fin = a.al_dia(&s);
    assert_eq!(fin.informe.enviadas, 450);
    assert_eq!(b.al_dia(&s).informe.recibidas, 450);
    iguales(&mut [&mut a, &mut b]);
}

#[test]
fn lo_anotado_mientras_se_espera_la_red_tambien_sale() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    anotar(&mut a, "Ana");
    let motor = a.motor();
    let mut tarea = Tarea::sincronizar();
    let mut anotadas = false;
    let fin = loop {
        match motor.preparar(a.t(), &mut tarea).unwrap() {
            Paso::Pedir(p) => {
                let respuesta = p.enviar(&s);
                if !anotadas && s.pedidas().last().unwrap() == "Post /v1/operaciones" {
                    clienta(a.t(), "Entre medio");
                    anotadas = true;
                }
                motor.aplicar(a.t(), &mut tarea, respuesta).unwrap();
            }
            Paso::Listo(fin) => break fin,
        }
    };
    assert_eq!(fin.resultado, Resultado::Sincronizado);
    assert_eq!(a.pendientes(), 0);
    b.al_dia(&s);
    iguales(&mut [&mut a, &mut b]);
}

#[test]
fn una_respuesta_que_llega_despues_de_restaurar_una_copia_no_se_aplica() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    anotar(&mut a, "Ana");
    a.al_dia(&s);
    let carpeta = b.copias();
    b.t().respaldo_diario(&carpeta, dia("2026-03-01")).unwrap();
    let copia = b.copias().join("taller-2026-03-01.db");
    let motor = b.motor();
    let mut tarea = Tarea::sincronizar();
    let Paso::Pedir(p) = motor.preparar(b.t(), &mut tarea).unwrap() else {
        panic!();
    };
    let respuesta = p.enviar(&s);
    b.cerrar();
    assert_eq!(
        restaurar(&copia, &b.base(), &b.copias()).unwrap(),
        ResultadoImportar::Listo
    );
    b.reabrir();
    motor.aplicar(b.t(), &mut tarea, respuesta).unwrap();
    let Paso::Listo(fin) = motor.preparar(b.t(), &mut tarea).unwrap() else {
        panic!();
    };
    assert_eq!(fin.resultado, Resultado::Fallo(Fallo::Interrumpido));
    assert!(b.clientas().is_empty());
    b.al_dia(&s);
    iguales(&mut [&mut a, &mut b]);
}

// ---------- Elegir con qué datos quedarse ----------

/// A con su taller y B con datos propios, recién vinculado.
fn por_decidir(s: &Servidor) -> (Aparato, Aparato) {
    let (mut a, mut b) = (Aparato::nuevo(), Aparato::nuevo());
    anotar(&mut a, "Ana");
    a.crear(s);
    anotar(&mut b, "Rosa");
    let propias = b.pendientes();
    let fin = b.vincular(s, &mut a);
    assert_eq!(fin.resultado, Resultado::HayQueElegir { propias });
    assert_eq!(
        b.motor().estado(b.t()).unwrap().conexion,
        Conexion::PorDecidir
    );
    assert_eq!(b.clientas(), ["Clienta de Rosa"]);
    (a, b)
}

#[test]
fn quedarse_con_los_del_taller_guarda_antes_una_copia() {
    let s = Servidor::default();
    let (mut a, mut b) = por_decidir(&s);
    // Mientras no elige, sincronizar no mezcla nada.
    assert!(matches!(
        b.sincronizar(&s).resultado,
        Resultado::HayQueElegir { .. }
    ));
    let enviadas = s.ids();
    let fin = b.correr(&s, Tarea::usar_los_del_taller());
    assert_eq!(fin.resultado, Resultado::Sincronizado);
    let copia = fin.informe.copias[0].clone();
    assert_eq!(clientas_de(&copia), ["Clienta de Rosa"]);
    assert_eq!(s.ids(), enviadas);
    iguales(&mut [&mut a, &mut b]);
}

#[test]
fn reemplazar_los_de_todos_hace_que_los_demas_cambien_y_guarden_copia() {
    let s = Servidor::default();
    s.con(|e| e.por_entrega = 3);
    let (mut a, mut b) = por_decidir(&s);
    anotar(&mut a, "sin enviar");
    let sin_enviar = a.pendientes();
    let fin = b.correr(&s, Tarea::reemplazar_los_de_todos());
    assert_eq!(fin.resultado, Resultado::Sincronizado);
    assert_eq!(
        fin.informe.reemplazo,
        Some(Reemplazo::Hecho { posteriores: 0 })
    );
    assert_eq!(s.espacio(|e| e.generacion), 2);
    assert_eq!(b.clientas(), ["Clienta de Rosa"]);
    assert_eq!(b.pendientes(), 0);

    let fin = a.al_dia(&s);
    assert_eq!(fin.informe.relevo, Some(Relevo { sin_enviar }));
    assert_eq!(
        clientas_de(&fin.informe.copias[0]),
        ["Clienta de Ana", "Clienta de sin enviar"]
    );
    iguales(&mut [&mut a, &mut b]);
}

#[test]
fn lo_que_otros_anotan_durante_un_reemplazo_se_cuenta() {
    let s = Servidor::default();
    let (mut a, mut b) = por_decidir(&s);
    let motor = b.motor();
    let mut tarea = Tarea::reemplazar_los_de_todos();
    let mut anotado = false;
    let fin = loop {
        match motor.preparar(b.t(), &mut tarea).unwrap() {
            Paso::Pedir(p) => {
                let respuesta = p.enviar(&s);
                motor.aplicar(b.t(), &mut tarea, respuesta).unwrap();
                if !anotado && s.pedidas().last().unwrap() == "Post /v1/generaciones" {
                    clienta(a.t(), "Mientras tanto");
                    a.al_dia(&s);
                    anotado = true;
                }
            }
            Paso::Listo(fin) => break fin,
        }
    };
    assert_eq!(
        fin.informe.reemplazo,
        Some(Reemplazo::Hecho { posteriores: 1 })
    );
    a.al_dia(&s);
    iguales(&mut [&mut a, &mut b]);
}

#[test]
fn si_otro_empieza_su_reemplazo_el_primero_abandona_sin_ensuciar() {
    let s = Servidor::default();
    s.con(|e| e.por_entrega = 2);
    let (mut a, mut b) = pareja(&s);
    anotar(&mut a, "Ana");
    a.al_dia(&s);
    b.al_dia(&s);
    let motor = a.motor();
    let mut tarea = Tarea::reemplazar_los_de_todos();
    let mut adelantado = false;
    let fin = loop {
        match motor.preparar(a.t(), &mut tarea).unwrap() {
            Paso::Pedir(p) => {
                // B reemplaza entero justo antes de que A envíe.
                if !adelantado && s.pedidas().last().unwrap() == "Post /v1/generaciones" {
                    adelantado = true;
                    clienta(b.t(), "De B");
                    let fin = b.correr(&s, Tarea::reemplazar_los_de_todos());
                    assert!(matches!(
                        fin.informe.reemplazo,
                        Some(Reemplazo::Hecho { .. })
                    ));
                }
                let respuesta = p.enviar(&s);
                motor.aplicar(a.t(), &mut tarea, respuesta).unwrap();
            }
            Paso::Listo(fin) => break fin,
        }
    };
    assert_eq!(fin.informe.reemplazo, Some(Reemplazo::Abandonado));
    // Se decide como al vincular: sus datos no se mezclan solos con los del taller.
    assert!(
        matches!(fin.resultado, Resultado::HayQueElegir { .. }),
        "{fin:?}"
    );
    assert_eq!(filas(a.t(), PUNTO), [SIN_SUMAR]);
    a.correr(&s, Tarea::usar_los_del_taller());
    iguales(&mut [&mut a, &mut b]);
    assert!(a.clientas().contains(&"De B".to_owned()));
}

#[test]
fn si_otro_abre_el_suyo_mientras_se_elige_se_vuelve_a_preguntar() {
    let s = Servidor::default();
    let (mut a, mut b) = por_decidir(&s);
    let antes = s.ids();
    let motor = b.motor();
    let mut tarea = Tarea::reemplazar_los_de_todos();
    let mut abierto = false;
    let fin = loop {
        match motor.preparar(b.t(), &mut tarea).unwrap() {
            Paso::Pedir(p) => {
                let respuesta = p.enviar(&s);
                motor.aplicar(b.t(), &mut tarea, respuesta).unwrap();
                if !abierto && s.pedidas().last().unwrap() == "Post /v1/generaciones" {
                    abierto = true;
                    // A abre el suyo y se queda ahí: la vigente sigue siendo la 1.
                    let motor_a = a.motor();
                    let mut otra = Tarea::reemplazar_los_de_todos();
                    for _ in 0..2 {
                        let Paso::Pedir(p) = motor_a.preparar(a.t(), &mut otra).unwrap() else {
                            panic!();
                        };
                        let r = p.enviar(&s);
                        motor_a.aplicar(a.t(), &mut otra, r).unwrap();
                    }
                }
            }
            Paso::Listo(fin) => break fin,
        }
    };
    assert_eq!(fin.informe.reemplazo, Some(Reemplazo::Abandonado));
    assert!(matches!(fin.resultado, Resultado::HayQueElegir { .. }));
    assert_eq!(b.clientas(), ["Clienta de Rosa"]);
    assert_eq!(s.ids(), antes, "nada de B entró al taller");
    // Y A, al volver, termina el suyo.
    let fin = a.al_dia(&s);
    assert!(matches!(
        fin.informe.reemplazo,
        Some(Reemplazo::Hecho { .. })
    ));
}

#[test]
fn nunca_se_reemplaza_el_taller_por_uno_vacio() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    assert_eq!(
        b.correr(&s, Tarea::reemplazar_los_de_todos()).resultado,
        Resultado::NadaQueEnviar
    );
    assert_eq!(s.espacio(|e| e.generacion), 1);
    a.al_dia(&s);
}

#[test]
fn durante_un_reemplazo_no_se_piden_operaciones() {
    let s = Servidor::default();
    s.con(|e| e.por_entrega = 2);
    let (mut a, _b) = pareja(&s);
    anotar(&mut a, "Ana");
    a.al_dia(&s);
    let antes = s.pedidas().len();
    let fin = a.correr(&s, Tarea::reemplazar_los_de_todos());
    assert!(matches!(
        fin.informe.reemplazo,
        Some(Reemplazo::Hecho { .. })
    ));
    let pedidas = s.pedidas()[antes..].to_vec();
    let abre = pedidas
        .iter()
        .position(|p| p == "Post /v1/generaciones")
        .unwrap();
    let confirma = pedidas
        .iter()
        .position(|p| p.ends_with("/confirmar"))
        .unwrap();
    assert!(
        !pedidas[abre..confirma].iter().any(|p| p.starts_with("Get")),
        "{pedidas:?}"
    );
}

// ---------- Copias restauradas y otros talleres ----------

fn copiar(a: &mut Aparato, fecha: &str) -> std::path::PathBuf {
    let carpeta = a.copias();
    a.t().respaldo_diario(&carpeta, dia(fecha)).unwrap();
    a.copias().join(format!("taller-{fecha}.db"))
}

fn volver_a(a: &mut Aparato, copia: &std::path::Path) {
    a.cerrar();
    assert_eq!(
        restaurar(copia, &a.base(), &a.copias()).unwrap(),
        ResultadoImportar::Listo
    );
    a.reabrir();
}

#[test]
fn una_copia_de_la_misma_generacion_vuelve_a_lo_ultimo_del_taller() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    anotar(&mut a, "antes");
    a.al_dia(&s);
    let copia = copiar(&mut a, "2026-03-01");
    anotar(&mut a, "después");
    a.al_dia(&s);
    b.al_dia(&s);
    volver_a(&mut a, &copia);
    assert_eq!(a.clientas(), ["Clienta de antes"]);
    a.al_dia(&s);
    iguales(&mut [&mut a, &mut b]);
    assert_eq!(a.clientas().len(), 2);
}

#[test]
fn una_copia_de_una_generacion_anterior_se_vacia_y_recibe() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    anotar(&mut a, "vieja");
    a.al_dia(&s);
    let copia = copiar(&mut a, "2026-03-01");
    b.al_dia(&s);
    clienta(b.t(), "nueva");
    b.correr(&s, Tarea::reemplazar_los_de_todos());
    a.al_dia(&s);
    volver_a(&mut a, &copia);
    let fin = a.al_dia(&s);
    assert!(fin.informe.relevo.is_some());
    iguales(&mut [&mut a, &mut b]);
}

#[test]
fn volver_todos_a_una_copia_aunque_sea_de_una_generacion_anterior() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    clienta(a.t(), "De la copia");
    a.al_dia(&s);
    let copia = copiar(&mut a, "2026-03-01");
    clienta(a.t(), "Después");
    a.correr(&s, Tarea::reemplazar_los_de_todos());
    volver_a(&mut a, &copia);
    let fin = a.correr(&s, Tarea::reemplazar_los_de_todos());
    assert!(
        matches!(fin.informe.reemplazo, Some(Reemplazo::Hecho { .. })),
        "{fin:?}"
    );
    b.al_dia(&s);
    iguales(&mut [&mut a, &mut b]);
    assert_eq!(b.clientas(), ["De la copia"]);
}

#[test]
fn con_datos_de_otro_taller_tambien_se_pregunta() {
    let (uno, dos) = (Servidor::default(), Servidor::default());
    let (mut a, mut b) = (Aparato::nuevo(), Aparato::nuevo());
    anotar(&mut a, "Ana");
    a.crear(&uno);
    anotar(&mut b, "Rosa");
    b.crear(&dos);
    a.correr(&uno, Tarea::dejar());
    let fin = a.vincular(&dos, &mut b);
    assert!(matches!(fin.resultado, Resultado::HayQueElegir { .. }));
    assert_eq!(a.clientas(), ["Clienta de Ana"]);
}

#[test]
fn en_un_taller_vacio_se_envia_todo_aunque_ya_se_hubiera_enviado_a_otro() {
    let (uno, dos) = (Servidor::default(), Servidor::default());
    let mut a = Aparato::nuevo();
    anotar(&mut a, "Ana");
    a.crear(&uno);
    a.correr(&uno, Tarea::dejar());
    assert_eq!(a.crear(&dos).resultado, Resultado::Sincronizado);
    assert_eq!(dos.ids().len(), uno.ids().len());
}

// ---------- Hora ----------

fn adelantar_reloj(a: &mut Aparato, dias: i64) {
    a.cerrar();
    let conn = Connection::open(a.base()).unwrap();
    let equipo: String = conn
        .query_row("SELECT id FROM equipo", [], |f| f.get(0))
        .unwrap();
    let ms = chrono::Utc::now().timestamp_millis() + dias * 86_400_000;
    conn.execute(
        "UPDATE equipo SET ultimo_reloj = ?1",
        [format!("{ms:013}-0000-{equipo}")],
    )
    .unwrap();
    drop(conn);
    a.reabrir();
}

#[test]
fn lo_anotado_con_hora_futura_no_se_envia_hasta_repararla() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    clienta(a.t(), "Normal");
    adelantar_reloj(&mut a, 3);
    let futura = clienta(a.t(), "Futura");
    let mut ficha = a.t().clienta(&futura).unwrap().unwrap();
    ficha.telefono = "123".into();
    a.t().guardar_clienta(&ficha).unwrap();
    let estado = a.motor().estado(a.t()).unwrap();
    assert_eq!((estado.pendientes, estado.con_hora_futura), (3, 2));
    assert!(estado.hora_adelantada);
    let fin = a.al_dia(&s);
    assert_eq!(fin.informe.enviadas, 1);
    assert_eq!(a.pendientes(), 2);

    let ids = filas(a.t(), "SELECT op_id FROM operacion ORDER BY op_id");
    assert_eq!(a.motor().reparar_hora(a.t()).unwrap(), 2);
    assert_eq!(
        filas(a.t(), "SELECT op_id FROM operacion ORDER BY op_id"),
        ids
    );
    assert!(!a.t().reloj_adelantado());
    assert_eq!(copias_antes(&a).len(), 1);
    assert_eq!(a.clientas(), ["Futura", "Normal"]);
    assert_eq!(a.t().clienta(&futura).unwrap().unwrap().telefono, "123");
    // El reloj guardado quedó bien: lo siguiente tampoco es futuro.
    a.reabrir();
    clienta(a.t(), "Después");
    assert_eq!(a.motor().estado(a.t()).unwrap().con_hora_futura, 0);
    a.al_dia(&s);
    b.al_dia(&s);
    iguales(&mut [&mut a, &mut b]);
}

#[test]
fn si_la_hora_difiere_de_la_del_servidor_no_se_envia_nada() {
    let s = Servidor::default();
    let (mut a, _b) = pareja(&s);
    anotar(&mut a, "Ana");
    let antes = s.ids();
    s.con(|e| e.desfase = 25 * 3_600_000);
    let fin = a.al_dia(&s);
    assert!(fin.informe.hora_dudosa);
    assert_eq!(fin.informe.enviadas, 0);
    assert_eq!(s.ids(), antes);
    let fin = a.correr(&s, Tarea::reemplazar_los_de_todos());
    assert_eq!(fin.resultado, Resultado::HoraDudosa);
    assert_eq!(
        filas(a.t(), "SELECT reemplazo FROM sincronizacion"),
        ["reemplazo=null"]
    );
    assert_eq!(s.espacio(|e| e.generacion), 1);
    s.con(|e| e.desfase = 23 * 3_600_000);
    assert!(a.al_dia(&s).informe.enviadas > 0);
}

// ---------- Lo que no se entiende ----------

#[test]
fn una_operacion_que_no_se_descifra_se_salta_y_se_cuenta() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    clienta(a.t(), "Ana");
    a.al_dia(&s);
    s.espacio(|e| {
        let basura = (
            "019b0000-0000-7000-8000-00000000ffff".to_owned(),
            "AAAA".repeat(20),
        );
        e.vigente.operaciones.insert(0, basura);
    });
    let fin = b.al_dia(&s);
    assert_eq!((fin.informe.recibidas, fin.informe.ilegibles), (1, 1));
    assert_eq!(b.clientas(), ["Ana"]);
    assert_eq!(b.al_dia(&s).informe.ilegibles, 0);
}

#[test]
fn si_nada_del_taller_se_descifra_no_se_vacia_el_equipo() {
    let s = Servidor::default();
    let (mut a, mut b) = por_decidir(&s);
    s.espacio(|e| {
        for (_, c) in &mut e.vigente.operaciones {
            *c = "AAAA".repeat(20);
        }
    });
    let fin = b.correr(&s, Tarea::usar_los_del_taller());
    assert_eq!(fin.resultado, Resultado::NoSeEntiende);
    assert_eq!(b.clientas(), ["Clienta de Rosa"]);
    a.al_dia(&s);
}

#[test]
fn lo_ajeno_que_el_servidor_no_admitiria_no_atasca_la_cola() {
    let s = Servidor::default();
    let mut a = Aparato::nuevo();
    a.t()
        .aplicar(&[op(
            "no-es-uuid",
            EQUIPO_B,
            0,
            "clienta",
            "c1",
            json!({"nombre": "x", "creado_en": 1}),
        )])
        .unwrap();
    let grande = "a".repeat(70_000);
    a.t()
        .aplicar(&[op(
            "019b0000-0000-7000-8000-000000000009",
            EQUIPO_B,
            1,
            "clienta",
            "c2",
            json!({"nombre": grande, "creado_en": 1}),
        )])
        .unwrap();
    clienta(a.t(), "Ana");
    let fin = a.crear(&s);
    assert_eq!(fin.resultado, Resultado::Sincronizado);
    assert_eq!((fin.informe.enviadas, fin.informe.retenidas), (1, 2));
}

#[test]
fn las_esperas_entre_reintentos() {
    let segundos = |n| espera_antes_de_reintentar(n).as_secs();
    assert_eq!(
        [1, 2, 3, 4, 5, 6, 100].map(segundos),
        [30, 60, 120, 300, 900, 900, 900]
    );
    assert_eq!(espera_antes_de_reintentar(0), Duration::from_secs(30));
}

#[test]
fn ni_las_peticiones_ni_las_respuestas_se_imprimen_con_secretos() {
    let s = Servidor::default();
    let mut a = Aparato::nuevo();
    let motor = a.motor();
    let mut tarea = motor
        .crear(&activacion(INSTALACION), "Nombre secreto")
        .unwrap();
    let paso = motor.preparar(a.t(), &mut tarea).unwrap();
    let visto = format!("{paso:?}");
    assert!(
        !visto.contains(INSTALACION) && !visto.contains("Nombre secreto"),
        "{visto}"
    );
    let Paso::Pedir(p) = paso else { panic!() };
    let respuesta = p.enviar(&s).unwrap();
    assert_eq!(format!("{respuesta:?}"), "Respuesta { estado: 201 }");
}

#[test]
fn restaurar_entre_dos_pasos_interrumpe_la_tarea() {
    let (uno, dos) = (Servidor::default(), Servidor::default());
    let (mut a, mut b) = (Aparato::nuevo(), Aparato::nuevo());
    anotar(&mut b, "otro taller");
    b.crear(&dos);
    let copia = copiar(&mut b, "2026-03-01");
    a.crear(&uno);
    clienta(a.t(), "Ana");
    let motor = a.motor();
    let mut tarea = Tarea::sincronizar();
    let Paso::Pedir(p) = motor.preparar(a.t(), &mut tarea).unwrap() else {
        panic!();
    };
    let respuesta = p.enviar(&uno);
    motor.aplicar(a.t(), &mut tarea, respuesta).unwrap();
    volver_a(&mut a, &copia);
    let Paso::Listo(fin) = motor.preparar(a.t(), &mut tarea).unwrap() else {
        panic!("siguió con los datos de otro taller");
    };
    assert_eq!(fin.resultado, Resultado::Fallo(Fallo::Interrumpido));
}

#[test]
fn si_el_taller_quedo_vacio_elegirlo_no_borra_lo_de_aqui() {
    let s = Servidor::default();
    let (mut a, mut b) = por_decidir(&s);
    s.espacio(|e| e.vigente.operaciones.clear());
    let fin = b.correr(&s, Tarea::usar_los_del_taller());
    assert_eq!(fin.resultado, Resultado::Sincronizado);
    assert_eq!(b.clientas(), ["Clienta de Rosa"]);
    a.al_dia(&s);
    assert_eq!(a.clientas(), ["Clienta de Ana", "Clienta de Rosa"]);
}

#[test]
fn un_llavero_danado_no_deja_secretos_en_el_error_y_se_puede_borrar() {
    let s = Servidor::default();
    let mut a = Aparato::nuevo();
    *a.llaves.0.lock().unwrap() = Some(br#"{"generacion":"secreto-muy-secreto"}"#.to_vec());
    assert_eq!(
        a.motor().estado(a.t()).unwrap().conexion,
        Conexion::Ilegible
    );
    let error = a.motor().hoja_de_recuperacion().unwrap_err();
    assert!(
        !format!("{error:?} {error}").contains("secreto-muy"),
        "{error:?}"
    );
    assert_eq!(
        a.correr(&s, Tarea::dejar()).resultado,
        Resultado::Dejado {
            conviene_revocar: true
        }
    );
    assert!(a.llaves.0.lock().unwrap().is_none());
}

#[test]
fn un_413_reparte_en_envios_mas_chicos_tambien_al_reemplazar() {
    let s = Servidor::default();
    s.con(|e| e.por_envio = 3);
    let (mut a, mut b) = pareja(&s);
    anotar(&mut a, "Ana");
    let propias = a.pendientes();
    assert_eq!(a.al_dia(&s).informe.enviadas, propias);
    let fin = a.correr(&s, Tarea::reemplazar_los_de_todos());
    assert!(matches!(
        fin.informe.reemplazo,
        Some(Reemplazo::Hecho { .. })
    ));
    b.al_dia(&s);
    iguales(&mut [&mut a, &mut b]);
}

#[test]
fn si_el_reemplazo_ajeno_aparece_al_enviar_tambien_se_cambia() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    clienta(b.t(), "De B");
    clienta(a.t(), "Sin enviar");
    let motor = a.motor();
    let mut tarea = Tarea::sincronizar();
    let mut reemplazado = false;
    let fin = loop {
        match motor.preparar(a.t(), &mut tarea).unwrap() {
            Paso::Pedir(p) => {
                let respuesta = p.enviar(&s);
                motor.aplicar(a.t(), &mut tarea, respuesta).unwrap();
                // Justo después de que A recibió.
                if !reemplazado {
                    reemplazado = true;
                    b.correr(&s, Tarea::reemplazar_los_de_todos());
                }
            }
            Paso::Listo(fin) => break fin,
        }
    };
    assert_eq!(fin.informe.relevo, Some(Relevo { sin_enviar: 1 }));
    assert_eq!(clientas_de(&fin.informe.copias[0]), ["Sin enviar"]);
    iguales(&mut [&mut a, &mut b]);
}

#[test]
fn los_resultados_no_muestran_claves_ni_nombres_al_imprimirlos() {
    let s = Servidor::default();
    let (mut a, _b) = pareja(&s);
    let fin = a.correr(&s, Tarea::invitar());
    let visto = format!("{fin:?}");
    let Resultado::Invitacion { codigo, .. } = &fin.resultado else {
        panic!();
    };
    let Codigo::Vincular {
        clave, invitacion, ..
    } = codigo
    else {
        panic!();
    };
    assert!(!visto.contains(clave.as_str()) && !visto.contains(invitacion.as_str()));
    assert!(!visto.contains(&*codigo.escribir()), "{visto}");
    let visto = format!("{:?}", a.correr(&s, Tarea::listar_equipos()));
    assert!(
        !visto.contains("Rosa") && !visto.contains("Computador"),
        "{visto}"
    );
}

// ---------- El servidor vuelve atrás (§7) ----------

/// Los dos en la generación 2, con el servidor devuelto a la 1 y sus datos de entonces.
fn servidor_atras(s: &Servidor) -> (Aparato, Aparato) {
    let (mut a, mut b) = pareja(s);
    clienta(a.t(), "De antes");
    a.al_dia(s);
    let antes = s.espacio(|e| e.vigente.clone());
    b.al_dia(s);
    clienta(b.t(), "De después");
    b.correr(s, Tarea::reemplazar_los_de_todos());
    a.al_dia(s);
    s.espacio(|e| {
        e.generacion = 1;
        e.vigente = antes;
    });
    (a, b)
}

#[test]
fn si_el_servidor_vuelve_atras_no_se_vacia_nada_y_se_pregunta() {
    let s = Servidor::default();
    let (mut a, _b) = servidor_atras(&s);
    let antes = volcado(a.t());
    let fin = a.sincronizar(&s);
    assert!(
        matches!(fin.resultado, Resultado::HayQueElegir { .. }),
        "{fin:?}"
    );
    assert!(fin.informe.servidor_atras);
    assert_eq!(volcado(a.t()), antes);
    assert!(fin.informe.copias.is_empty() && fin.informe.relevo.is_none());
    // Se recuerda: tras cerrar la app sigue por decidir y no envía ni mezcla nada.
    a.reabrir();
    let motor = a.motor();
    assert_eq!(motor.estado(a.t()).unwrap().conexion, Conexion::PorDecidir);
    let enviadas = s.ids();
    assert!(matches!(
        a.sincronizar(&s).resultado,
        Resultado::HayQueElegir { .. }
    ));
    assert_eq!(s.ids(), enviadas);
}

#[test]
fn tras_volver_atras_sirven_las_dos_opciones() {
    let s = Servidor::default();
    let (mut a, _b) = servidor_atras(&s);
    a.sincronizar(&s);
    let fin = a.correr(&s, Tarea::usar_los_del_taller());
    assert_eq!(fin.resultado, Resultado::Sincronizado);
    assert_eq!(
        clientas_de(&fin.informe.copias[0]),
        ["De antes", "De después"]
    );
    assert_eq!(a.clientas(), ["De antes"]);

    let s = Servidor::default();
    let (mut a, mut b) = servidor_atras(&s);
    a.sincronizar(&s);
    let fin = a.correr(&s, Tarea::reemplazar_los_de_todos());
    assert!(
        matches!(fin.informe.reemplazo, Some(Reemplazo::Hecho { .. })),
        "{fin:?}"
    );
    assert_eq!(s.espacio(|e| e.generacion), 2);
    b.sincronizar(&s);
    assert_eq!(a.clientas(), ["De antes", "De después"]);
}

#[test]
fn si_vuelve_atras_hasta_quedar_vacio_se_envia_lo_de_aqui() {
    let s = Servidor::default();
    let (mut a, _b) = servidor_atras(&s);
    s.espacio(|e| e.vigente = Default::default());
    let fin = a.al_dia(&s);
    assert!(fin.informe.servidor_atras);
    assert_eq!(fin.informe.enviadas, s.ids().len());
    assert_eq!(a.clientas(), ["De antes", "De después"]);
}

// ---------- Reparar la hora (§8) ----------

#[test]
fn el_reloj_reparado_no_sale_de_lo_que_no_se_aplico() {
    let mut a = Aparato::nuevo();
    // De otro equipo, tres días adelante: se guarda sin aplicar.
    let ahora = chrono::Utc::now().timestamp_millis();
    let mut ajena = op("o-futura", EQUIPO_B, 0, "clienta", "c9", json!({}));
    ajena.reloj = comun::reloj(ahora + 3 * 86_400_000, EQUIPO_B);
    a.t().aplicar(std::slice::from_ref(&ajena)).unwrap();
    adelantar_reloj(&mut a, 2);
    clienta(a.t(), "Futura");
    assert_eq!(a.motor().reparar_hora(a.t()).unwrap(), 1);
    assert!(!a.t().reloj_adelantado());
    let reloj = filas(a.t(), "SELECT ultimo_reloj FROM equipo").remove(0);
    assert!(reloj < format!("ultimo_reloj={}", comun::reloj(ahora + 3_600_000, "")));
}

// ---------- Reemplazos a medias (§7) ----------

/// Avanza un reemplazo hasta que el servidor reciba su primer envío y lo deja ahí.
fn reemplazo_a_medias(a: &mut Aparato, s: &Servidor) {
    let motor = a.motor();
    let mut tarea = Tarea::reemplazar_los_de_todos();
    loop {
        let Paso::Pedir(p) = motor.preparar(a.t(), &mut tarea).unwrap() else {
            panic!("terminó antes de tiempo");
        };
        let respuesta = p.enviar(s);
        motor.aplicar(a.t(), &mut tarea, respuesta).unwrap();
        if s.pedidas().last().unwrap() == "Post /v1/operaciones" {
            return;
        }
    }
}

const SIN_SUMAR: &str = "espacio=null|generacion=0|desde=0|reemplazo=null";
const PUNTO: &str = "SELECT espacio, generacion, desde, reemplazo FROM sincronizacion";

#[test]
fn un_reemplazo_nuevo_no_hereda_lo_que_subio_uno_sin_terminar() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    clienta(a.t(), "Vieja");
    a.al_dia(&s);
    let copia = copiar(&mut a, "2026-03-01");
    clienta(a.t(), "Solo del primer intento");
    reemplazo_a_medias(&mut a, &s);
    volver_a(&mut a, &copia);
    let fin = a.correr(&s, Tarea::reemplazar_los_de_todos());
    assert!(
        matches!(fin.informe.reemplazo, Some(Reemplazo::Hecho { .. })),
        "{fin:?}"
    );
    b.al_dia(&s);
    iguales(&mut [&mut a, &mut b]);
    assert_eq!(b.clientas(), ["Vieja"]);
}

#[test]
fn dejar_con_un_reemplazo_a_medias_borra_el_punto_y_al_volver_se_pregunta() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    clienta(b.t(), "De B");
    b.al_dia(&s);
    clienta(a.t(), "De A");
    reemplazo_a_medias(&mut a, &s);
    a.correr(&s, Tarea::dejar());
    assert_eq!(filas(a.t(), PUNTO), [SIN_SUMAR]);
    let fin = a.vincular(&s, &mut b);
    assert!(
        matches!(fin.resultado, Resultado::HayQueElegir { .. }),
        "{fin:?}"
    );
}

#[test]
fn si_le_quitan_el_acceso_con_un_reemplazo_a_medias_se_borra_el_punto() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    clienta(a.t(), "De A");
    reemplazo_a_medias(&mut a, &s);
    let Resultado::Equipos(equipos) = b.correr(&s, Tarea::listar_equipos()).resultado else {
        panic!();
    };
    let id = equipos.iter().find(|e| !e.este).unwrap().id.clone();
    b.correr(&s, Tarea::revocar(id));
    assert_eq!(a.sincronizar(&s).resultado, Resultado::SinAcceso);
    assert_eq!(filas(a.t(), PUNTO), [SIN_SUMAR]);
}

#[test]
fn restaurar_con_un_reemplazo_a_medias_borra_el_punto() {
    let s = Servidor::default();
    let (mut a, _b) = pareja(&s);
    clienta(a.t(), "De A");
    a.al_dia(&s);
    let copia = copiar(&mut a, "2026-03-01");
    clienta(a.t(), "Más");
    reemplazo_a_medias(&mut a, &s);
    // La copia es de antes: no trae el reemplazo, pero restaurarla lo abandona.
    volver_a(&mut a, &copia);
    assert_eq!(filas(a.t(), PUNTO), [SIN_SUMAR]);
    assert!(matches!(
        a.sincronizar(&s).resultado,
        Resultado::HayQueElegir { .. }
    ));
}

#[test]
fn comprobar_la_conexion_no_cambia_nada() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    clienta(a.t(), "Sin enviar");
    clienta(b.t(), "De B");
    b.al_dia(&s);
    let antes = volcado(a.t());
    let fin = a.correr(&s, Tarea::comprobar_conexion());
    assert_eq!(fin.resultado, Resultado::Sincronizado);
    assert_eq!(volcado(a.t()), antes);
    assert_eq!(a.pendientes(), 1);
}

// ---------- Avisos, hora y entregas raras ----------

#[test]
fn las_copias_previas_no_las_borra_la_limpieza_diaria() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    clienta(b.t(), "De B");
    clienta(a.t(), "Sin enviar");
    b.correr(&s, Tarea::reemplazar_los_de_todos());
    let copia = a.al_dia(&s).informe.copias.remove(0);
    let rara = |fecha: &str| {
        let ruta = a
            .copias()
            .join(format!("antes-de-importar-{fecha}-000000000.db"));
        std::fs::copy(&copia, &ruta).unwrap();
        ruta
    };
    let (vieja, futura) = (rara("1999-01-01"), rara("2099-01-01"));
    let carpeta = a.copias();
    for n in 1..=30 {
        a.t()
            .respaldo_diario(&carpeta, dia(&format!("2027-01-{n:02}")))
            .unwrap();
    }
    assert!(copia.exists() && vieja.exists() && futura.exists());
}

#[test]
fn un_segundo_reemplazo_ajeno_no_pisa_el_aviso_del_primero() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    clienta(b.t(), "Primero");
    clienta(a.t(), "Sin enviar");
    b.correr(&s, Tarea::reemplazar_los_de_todos());
    let motor = a.motor();
    let mut tarea = Tarea::sincronizar();
    let mut segundo = false;
    let fin = loop {
        match motor.preparar(a.t(), &mut tarea).unwrap() {
            Paso::Pedir(p) => {
                let respuesta = p.enviar(&s);
                motor.aplicar(a.t(), &mut tarea, respuesta).unwrap();
                if !segundo && tarea.informe().relevo.is_some() {
                    segundo = true;
                    clienta(b.t(), "Segundo");
                    b.correr(&s, Tarea::reemplazar_los_de_todos());
                }
            }
            Paso::Listo(fin) => break fin,
        }
    };
    assert_eq!(fin.informe.relevo, Some(Relevo { sin_enviar: 1 }));
    assert_eq!(fin.informe.copias.len(), 2);
    assert!(clientas_de(&fin.informe.copias[0]).contains(&"Sin enviar".to_owned()));
}

#[test]
fn reparar_la_hora_solo_se_ofrece_si_se_comprobo_en_esta_ejecucion() {
    let s = Servidor::default();
    let (mut a, _b) = pareja(&s);
    adelantar_reloj(&mut a, 3);
    clienta(a.t(), "Futura");
    let motor = a.motor();
    let ofrece = |m: &Motor, a: &mut Aparato| m.estado(a.t()).unwrap().puede_reparar_hora;
    assert!(
        !ofrece(&motor, &mut a),
        "todavía no se ha visto la hora de afuera"
    );
    s.con(|e| e.desfase = 30 * 3_600_000);
    motor.ejecutar(a.t(), Tarea::sincronizar(), &s).unwrap();
    assert!(!ofrece(&motor, &mut a), "la hora de aquí está mal");
    s.con(|e| e.desfase = 0);
    motor.ejecutar(a.t(), Tarea::sincronizar(), &s).unwrap();
    assert!(ofrece(&motor, &mut a));
}

/// Contesta a cada `GET` una entrega que dice que hay más y no avanza.
struct NoAvanza {
    cuerpo: fn(i64) -> String,
    pedidas: std::cell::Cell<usize>,
}

impl Transporte for NoAvanza {
    fn pedir(
        &self,
        _: Metodo,
        url: &str,
        _: Option<&str>,
        _: Option<&[u8]>,
    ) -> Result<Respuesta, SinRed> {
        self.pedidas.set(self.pedidas.get() + 1);
        assert!(self.pedidas.get() < 10, "sigue pidiendo sin fin");
        let desde = url
            .split("desde=")
            .nth(1)
            .and_then(|d| d.parse().ok())
            .unwrap_or(0);
        Ok(Respuesta {
            estado: 200,
            cuerpo: (self.cuerpo)(desde).into_bytes(),
        })
    }
}

#[test]
fn una_entrega_que_dice_que_hay_mas_y_no_avanza_corta_el_ciclo() {
    let hora = || chrono::Utc::now().timestamp_millis();
    let vacia_que_avanza: fn(i64) -> String = |desde| {
        format!(
            r#"{{"generacion":1,"hora":{},"operaciones":[],"hasta":{},"mas":true}}"#,
            chrono::Utc::now().timestamp_millis(),
            desde + 1
        )
    };
    let quieta: fn(i64) -> String = |desde| {
        format!(
            r#"{{"generacion":1,"hora":{},"operaciones":[{{"id":"x","c":"AAAA"}}],"hasta":{desde},"mas":true}}"#,
            chrono::Utc::now().timestamp_millis()
        )
    };
    let _ = hora;
    for cuerpo in [vacia_que_avanza, quieta] {
        let s = Servidor::default();
        // Al sincronizar, al explorar y al bajar todo el taller.
        let (mut a, _b) = pareja(&s);
        let red = NoAvanza {
            cuerpo,
            pedidas: Default::default(),
        };
        assert_eq!(
            a.sincronizar(&red).resultado,
            Resultado::Fallo(Fallo::Servidor)
        );
        let (_a, mut d) = por_decidir(&s);
        for tarea in [Tarea::sincronizar(), Tarea::usar_los_del_taller()] {
            let red = NoAvanza {
                cuerpo,
                pedidas: Default::default(),
            };
            assert_eq!(
                d.correr(&red, tarea).resultado,
                Resultado::Fallo(Fallo::Servidor)
            );
        }
        assert_eq!(d.clientas(), ["Clienta de Rosa"]);
    }
}

// ---------- Hora mal puesta y copias viejas ----------

#[test]
fn con_la_hora_mal_no_se_entra_al_taller_ni_se_envia() {
    // Taller vacío y taller con datos.
    for con_datos in [false, true] {
        let s = Servidor::default();
        let mut a = Aparato::nuevo();
        if con_datos {
            anotar(&mut a, "Ana");
        }
        a.crear(&s);
        let mut b = Aparato::nuevo();
        anotar(&mut b, "Rosa");
        let codigo = a.invitar(&s);
        let tarea = b.motor().vincular(&codigo, "B").unwrap();
        // Hacia atrás: adelantarla vencería la invitación del servidor falso.
        s.con(|e| e.desfase = -30 * 3_600_000);
        let antes = s.ids();
        let fin = b.correr(&s, tarea);
        assert_eq!(
            fin.resultado,
            Resultado::HoraDudosa,
            "con datos: {con_datos}"
        );
        assert_eq!(filas(b.t(), PUNTO), [SIN_SUMAR]);
        assert_eq!(s.ids(), antes);
        assert_eq!(
            b.motor().estado(b.t()).unwrap().conexion,
            Conexion::PorDecidir
        );
    }
}

#[test]
fn una_copia_anterior_a_reparar_la_hora_toma_lo_que_se_envio_despues() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    adelantar_reloj(&mut a, 3);
    clienta(a.t(), "Futura");
    let copia = copiar(&mut a, "2026-03-01");
    assert_eq!(a.motor().reparar_hora(a.t()).unwrap(), 1);
    a.al_dia(&s);
    volver_a(&mut a, &copia);
    assert!(a.t().reloj_adelantado());
    a.al_dia(&s);
    assert!(!a.t().reloj_adelantado(), "sigue con el reloj en el futuro");
    assert_eq!(a.motor().estado(a.t()).unwrap().con_hora_futura, 0);
    clienta(a.t(), "Después");
    assert_eq!(a.al_dia(&s).informe.enviadas, 1);
    b.al_dia(&s);
    iguales(&mut [&mut a, &mut b]);
    assert_eq!(b.clientas(), ["Después", "Futura"]);
}

#[test]
fn un_reemplazo_retomado_con_la_hora_mal_no_se_confirma() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    for n in 0..5 {
        clienta(a.t(), &format!("c{n}"));
    }
    reemplazo_a_medias(&mut a, &s);
    s.con(|e| e.desfase = -30 * 3_600_000);
    s.con(|e| e.por_envio = 1);
    let antes = s.pedidas().len();
    let fin = a.sincronizar(&s);
    assert_eq!(fin.resultado, Resultado::HoraDudosa, "{fin:?}");
    assert!(
        !s.pedidas()[antes..]
            .iter()
            .any(|p| p.ends_with("/confirmar"))
    );
    assert_eq!(s.espacio(|e| e.generacion), 1);
    assert_eq!(filas(a.t(), PUNTO), [SIN_SUMAR]);
    b.al_dia(&s);
}

#[test]
fn un_409_al_comprobar_un_reemplazo_no_adopta_lo_ajeno_sin_preguntar() {
    let s = Servidor::default();
    let (mut a, mut b) = pareja(&s);
    clienta(a.t(), "De A");
    a.al_dia(&s);
    b.al_dia(&s);
    clienta(b.t(), "De B");
    b.correr(&s, Tarea::reemplazar_los_de_todos());
    // A no se ha enterado y quiere llevar lo suyo a todos.
    clienta(a.t(), "Solo en A");
    let antes = volcado(a.t());
    let fin = a.correr(&s, Tarea::reemplazar_los_de_todos());
    assert!(
        matches!(fin.resultado, Resultado::HayQueElegir { .. }),
        "{fin:?}"
    );
    assert_eq!(volcado(a.t()), antes);
    assert!(fin.informe.copias.is_empty() && fin.informe.relevo.is_none());
}

#[test]
fn los_pasos_largos_de_un_reemplazo_grande_se_reconocen() {
    let s = Servidor::default();
    let mut a = Aparato::nuevo();
    let muchas = (0..2_100)
        .map(|n| nucleo::Cambio {
            tabla: "clienta",
            id: id(),
            campos: vec![("nombre", json!(format!("c{n}"))), ("creado_en", json!(1))],
        })
        .collect();
    a.t().registrar(muchas).unwrap();
    a.crear(&s);
    let motor = a.motor();
    let mut tarea = Tarea::reemplazar_los_de_todos();
    let mut largos = Vec::new();
    loop {
        let Paso::Pedir(p) = motor.preparar(a.t(), &mut tarea).unwrap() else {
            break;
        };
        let respuesta = p.enviar(&s);
        if tarea.aplicar_demora(a.t(), &respuesta) {
            largos.push(s.pedidas().last().unwrap().clone());
        }
        motor.aplicar(a.t(), &mut tarea, respuesta).unwrap();
    }
    // La copia del comienzo y marcar todo al confirmar.
    assert_eq!(
        largos,
        ["Get /v1/operaciones", "Post /v1/generaciones/2/confirmar"]
    );
    assert_eq!(a.pendientes(), 0);
}
