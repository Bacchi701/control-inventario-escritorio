//! La app se cae, o se va la red, en cada petición: antes de que el servidor la procese y
//! después, sin que llegue la respuesta. Al reintentar no se pierde ni se duplica nada y
//! ningún equipo ve el taller vacío.

#[path = "comun/taller.rs"]
mod ayudas;
mod comun;
#[path = "comun/equipo.rs"]
mod equipo;
#[path = "comun/servidor.rs"]
mod servidor;

use std::collections::BTreeSet;

use ayudas::{clienta, comprar, material};
use comun::{filas, volcado};
use equipo::*;
use nucleo::sincronizacion::*;
use servidor::*;

/// Generador de números con semilla fija (SplitMix64).
struct Azar(u64);

impl Azar {
    fn hasta(&mut self, n: u64) -> i64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n) as i64
    }
}

fn anotar(a: &mut Aparato, quien: &str, azar: &mut Azar) {
    for n in 0..3 {
        clienta(a.t(), &format!("{quien} {n}"));
    }
    let tela = material(a.t(), &format!("Tela {quien}"));
    for _ in 0..2 {
        let cantidad = 1_000 * (1 + azar.hasta(20));
        comprar(
            a.t(),
            &tela,
            cantidad,
            1_000 + azar.hasta(9_000),
            "2026-03-02",
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Corte {
    /// La app se cae antes de que la petición salga.
    CaidaAntes,
    /// La app se cae con el servidor ya enterado.
    CaidaDespues,
    SinRedAntes,
    SinRedDespues,
}

const CORTES: [Corte; 4] = [
    Corte::CaidaAntes,
    Corte::CaidaDespues,
    Corte::SinRedAntes,
    Corte::SinRedDespues,
];

#[derive(Clone, Copy)]
enum Eleccion {
    Taller,
    Reemplazar,
}

/// Corre la tarea cortando en la petición `en`. `false` si no llegó a tantas.
fn con_corte(a: &mut Aparato, s: &Servidor, mut tarea: Tarea, en: usize, corte: Corte) -> bool {
    let motor = a.motor();
    let mut n = 0;
    loop {
        let peticion = match motor.preparar(a.t(), &mut tarea).unwrap() {
            Paso::Pedir(p) => p,
            Paso::Listo(_) => return false,
        };
        let respuesta = if n != en {
            peticion.enviar(s)
        } else {
            if matches!(corte, Corte::CaidaDespues | Corte::SinRedDespues) {
                let _ = peticion.enviar(s);
            }
            match corte {
                Corte::CaidaAntes | Corte::CaidaDespues => {
                    a.reabrir();
                    return true;
                }
                Corte::SinRedAntes | Corte::SinRedDespues => {
                    motor.aplicar(a.t(), &mut tarea, Err(SinRed)).unwrap();
                    return true;
                }
            }
        };
        motor.aplicar(a.t(), &mut tarea, respuesta).unwrap();
        n += 1;
        assert!(n < 500, "no termina");
    }
}

/// Lo que hace la app después: sincronizar, y repetir la elección si vuelve a preguntar.
fn retomar(a: &mut Aparato, s: &Servidor, eleccion: Option<Eleccion>) {
    let fin = a.sincronizar(s);
    match (fin.resultado, eleccion) {
        (Resultado::Sincronizado, _) => {}
        (Resultado::HayQueElegir { .. }, Some(e)) => {
            let tarea = match e {
                Eleccion::Taller => Tarea::usar_los_del_taller(),
                Eleccion::Reemplazar => Tarea::reemplazar_los_de_todos(),
            };
            assert_eq!(a.correr(s, tarea).resultado, Resultado::Sincronizado);
        }
        otro => panic!("{}", format_args!("{:?}", otro.0)),
    }
}

struct Mundo {
    s: Servidor,
    /// El que sufre el corte.
    x: Aparato,
    otros: Vec<Aparato>,
}

/// Monta el escenario, corta en cada petición de cada manera y comprueba el final.
fn en_cada_peticion(
    nombre: &str,
    montar: impl Fn(&mut Azar) -> (Mundo, Tarea),
    eleccion: Option<Eleccion>,
    clientas: &[&str],
) {
    let esperadas: BTreeSet<String> = clientas
        .iter()
        .flat_map(|q| (0..3).map(move |n| format!("{q} {n}")))
        .collect();
    let mut cortadas = 0;
    for corte in CORTES {
        for en in 0.. {
            let donde = format!("{nombre}: {corte:?} en la petición {en}");
            let (mut m, tarea) = montar(&mut Azar(7));
            // Los que tenían datos nunca deben quedar sin ellos.
            let con_datos: Vec<bool> = std::iter::once(&mut m.x)
                .chain(&mut m.otros)
                .map(|a| !a.clientas().is_empty())
                .collect();
            let en_el_taller = !m.s.con(|e| e.espacios.is_empty()) && !m.s.ids().is_empty();
            if !con_corte(&mut m.x, &m.s, tarea, en, corte) {
                break;
            }
            cortadas += 1;
            assert!(
                !en_el_taller || !m.s.ids().is_empty(),
                "{donde}: servidor vacío"
            );
            for (a, tenia) in std::iter::once(&mut m.x)
                .chain(&mut m.otros)
                .zip(&con_datos)
            {
                assert!(!tenia || !a.clientas().is_empty(), "{donde}: taller vacío");
            }
            retomar(&mut m.x, &m.s, eleccion);
            for otro in &mut m.otros {
                otro.al_dia(&m.s);
            }
            m.x.al_dia(&m.s);
            let primero = volcado(m.x.t());
            for otro in &mut m.otros {
                assert_eq!(volcado(otro.t()), primero, "{donde}");
            }
            let nombres = m.x.clientas();
            assert_eq!(nombres.len(), esperadas.len(), "{donde}: {nombres:?}");
            assert_eq!(
                nombres.into_iter().collect::<BTreeSet<_>>(),
                esperadas,
                "{donde}"
            );
            assert_eq!(m.x.pendientes(), 0, "{donde}");
            // El servidor tiene exactamente las operaciones del equipo, cada una una vez.
            let mut del_servidor = m.s.ids();
            del_servidor.sort();
            let locales: Vec<String> = filas(m.x.t(), "SELECT op_id FROM operacion ORDER BY op_id")
                .iter()
                .map(|f| f.trim_start_matches("op_id=").to_owned())
                .collect();
            assert_eq!(del_servidor, locales, "{donde}");
            assert_eq!(
                filas(m.x.t(), "SELECT reemplazo FROM sincronizacion"),
                ["reemplazo=null"]
            );
        }
    }
    assert!(cortadas > 0, "{nombre} no hizo ninguna petición");
}

fn servidor() -> Servidor {
    let s = Servidor::default();
    // Varias entregas en cada recepción.
    s.con(|e| e.por_entrega = 3);
    s
}

#[test]
fn al_crear_el_espacio() {
    en_cada_peticion(
        "crear",
        |azar| {
            let s = servidor();
            let mut x = Aparato::nuevo();
            anotar(&mut x, "Ana", azar);
            let tarea = x.motor().crear(&activacion(INSTALACION), "PC").unwrap();
            (
                Mundo {
                    s,
                    x,
                    otros: vec![],
                },
                tarea,
            )
        },
        None,
        &["Ana"],
    );
}

#[test]
fn la_hoja_sobrevive_a_un_corte_al_crear() {
    let s = servidor();
    let mut x = Aparato::nuevo();
    let tarea = x.motor().crear(&activacion(INSTALACION), "PC").unwrap();
    assert!(con_corte(&mut x, &s, tarea, 0, Corte::CaidaDespues));
    assert_eq!(
        x.motor().estado(x.t()).unwrap().conexion,
        Conexion::Registrando
    );
    // Volver a leer el mismo código no crea otro espacio.
    let tarea = x.motor().crear(&activacion(INSTALACION), "PC").unwrap();
    assert_eq!(x.correr(&s, tarea).resultado, Resultado::Sincronizado);
    assert_eq!(s.con(|e| e.espacios.len()), 1);
    assert!(x.motor().hoja_de_recuperacion().unwrap().is_some());
}

/// Un taller con datos y un equipo que lee su invitación, con o sin datos propios.
fn para_vincular(azar: &mut Azar, propios: bool) -> (Mundo, Tarea) {
    let s = servidor();
    let (mut a, mut x) = (Aparato::nuevo(), Aparato::nuevo());
    anotar(&mut a, "Ana", azar);
    a.crear(&s);
    if propios {
        anotar(&mut x, "Rosa", azar);
    }
    let codigo = a.invitar(&s);
    let tarea = x.motor().vincular(&codigo, "Celular").unwrap();
    (
        Mundo {
            s,
            x,
            otros: vec![a],
        },
        tarea,
    )
}

#[test]
fn al_vincular_un_equipo_vacio() {
    en_cada_peticion(
        "vincular",
        |azar| para_vincular(azar, false),
        None,
        &["Ana"],
    );
}

#[test]
fn al_vincular_y_quedarse_con_los_del_taller() {
    let montar = |azar: &mut Azar| {
        let (mut m, tarea) = para_vincular(azar, true);
        let fin = m.x.correr(&m.s, tarea);
        assert!(matches!(fin.resultado, Resultado::HayQueElegir { .. }));
        (m, Tarea::usar_los_del_taller())
    };
    en_cada_peticion("los del taller", montar, Some(Eleccion::Taller), &["Ana"]);
}

#[test]
fn en_cada_paso_de_un_reemplazo() {
    let montar = |azar: &mut Azar| {
        let (mut m, tarea) = para_vincular(azar, true);
        m.x.correr(&m.s, tarea);
        (m, Tarea::reemplazar_los_de_todos())
    };
    en_cada_peticion("reemplazar", montar, Some(Eleccion::Reemplazar), &["Rosa"]);
}

#[test]
fn al_recuperar_con_la_hoja() {
    en_cada_peticion(
        "recuperar",
        |azar| {
            let s = servidor();
            let (mut a, x) = (Aparato::nuevo(), Aparato::nuevo());
            anotar(&mut a, "Ana", azar);
            a.crear(&s);
            let hoja = a.motor().hoja_de_recuperacion().unwrap().unwrap();
            let tarea = x.motor().recuperar(&hoja, "Nuevo").unwrap();
            (
                Mundo {
                    s,
                    x,
                    otros: vec![a],
                },
                tarea,
            )
        },
        None,
        &["Ana"],
    );
}

#[test]
fn al_enviar_y_recibir() {
    en_cada_peticion(
        "enviar y recibir",
        |azar| {
            let s = servidor();
            let (mut x, mut b) = pareja(&s);
            anotar(&mut b, "Rosa", azar);
            b.al_dia(&s);
            anotar(&mut x, "Ana", azar);
            (
                Mundo {
                    s,
                    x,
                    otros: vec![b],
                },
                Tarea::sincronizar(),
            )
        },
        None,
        &["Ana", "Rosa"],
    );
}

#[test]
fn al_recibir_un_reemplazo_ajeno() {
    en_cada_peticion(
        "reemplazo ajeno",
        |azar| {
            let s = servidor();
            let (mut x, mut b) = pareja(&s);
            anotar(&mut x, "Ana", azar);
            x.al_dia(&s);
            anotar(&mut b, "Rosa", azar);
            b.correr(&s, Tarea::reemplazar_los_de_todos());
            (
                Mundo {
                    s,
                    x,
                    otros: vec![b],
                },
                Tarea::sincronizar(),
            )
        },
        None,
        &["Rosa"],
    );
}

#[test]
fn la_red_que_no_vuelve_deja_todo_como_estaba() {
    let s = servidor();
    let (mut a, _b) = pareja(&s);
    anotar(&mut a, "Ana", &mut Azar(3));
    let antes = volcado(a.t());
    let motor = a.motor();
    let mut tarea = Tarea::sincronizar();
    let Paso::Pedir(_) = motor.preparar(a.t(), &mut tarea).unwrap() else {
        panic!();
    };
    motor.aplicar(a.t(), &mut tarea, Err(SinRed)).unwrap();
    let Paso::Listo(fin) = motor.preparar(a.t(), &mut tarea).unwrap() else {
        panic!();
    };
    assert_eq!(fin.resultado, Resultado::Fallo(Fallo::SinRed));
    assert_eq!(volcado(a.t()), antes);
}
