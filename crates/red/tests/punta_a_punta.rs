//! El recorrido completo contra un servidor de verdad. Se corre a mano:
//!
//! ```text
//! TALLER_SERVIDOR=http://127.0.0.1:PUERTO TALLER_CODIGO=codigo \
//!     cargo test -p red --test punta_a_punta -- --ignored
//! ```
//!
//! Crea un espacio nuevo al azar. Hace tres registros sin llave (crear, vincular y
//! recuperar), bajo el límite de 10 por minuto, y no reintenta ninguno.

use std::io;
use std::sync::{Arc, Mutex};

use nucleo::Taller;
use nucleo::repos::Clienta;
use nucleo::sincronizacion::{Codigo, Fallo, Fin, Llavero, Motor, Reemplazo, Resultado, Tarea};
use red::Red;
use zeroize::Zeroizing;

#[derive(Clone, Default)]
struct Llaves(Arc<Mutex<Option<Vec<u8>>>>);

impl Llavero for Llaves {
    fn leer(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        Ok(self.0.lock().unwrap().clone().map(Zeroizing::new))
    }
    fn guardar(&self, datos: &[u8]) -> io::Result<()> {
        *self.0.lock().unwrap() = Some(datos.to_vec());
        Ok(())
    }
    fn borrar(&self) -> io::Result<()> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

struct Aparato {
    _carpeta: tempfile::TempDir,
    taller: Taller,
    motor: Motor,
}

impl Aparato {
    fn nuevo() -> Aparato {
        let carpeta = tempfile::tempdir().unwrap();
        Aparato {
            taller: Taller::abrir(&carpeta.path().join("taller.db")).unwrap(),
            motor: Motor::new(Box::new(Llaves::default()), &carpeta.path().join("copias")),
            _carpeta: carpeta,
        }
    }

    fn correr(&mut self, tarea: Tarea) -> Fin {
        let fin = self
            .motor
            .ejecutar(&mut self.taller, tarea, &Red::new())
            .unwrap();
        assert_ne!(
            fin.resultado,
            Resultado::Fallo(Fallo::Espera),
            "el servidor contestó 429 (demasiadas peticiones): espera un minuto y vuelve a correr la prueba"
        );
        fin
    }

    fn al_dia(&mut self, tarea: Tarea) -> Fin {
        let fin = self.correr(tarea);
        assert_eq!(fin.resultado, Resultado::Sincronizado, "{fin:?}");
        fin
    }

    fn anotar(&mut self, nombre: &str) {
        let clienta = Clienta {
            id: nucleo::identificadores::nuevo(),
            nombre: nombre.into(),
            ..Clienta::default()
        };
        self.taller.guardar_clienta(&clienta).unwrap();
    }

    fn clientas(&self) -> Vec<String> {
        let mut nombres: Vec<String> = self
            .taller
            .clientas("")
            .unwrap()
            .into_iter()
            .map(|c| c.nombre)
            .collect();
        nombres.sort();
        nombres
    }
}

fn variable(nombre: &str) -> String {
    std::env::var(nombre).unwrap_or_else(|_| panic!("falta la variable {nombre}"))
}

#[test]
#[ignore = "necesita un servidor: ver el comienzo del archivo"]
fn crear_vincular_enviar_recibir_reemplazar_recuperar_y_revocar() {
    let activar = Codigo::Activar {
        direccion: variable("TALLER_SERVIDOR"),
        instalacion: variable("TALLER_CODIGO"),
    }
    .escribir();
    let (mut a, mut b, mut c) = (Aparato::nuevo(), Aparato::nuevo(), Aparato::nuevo());

    // Crear.
    a.anotar("Ana");
    let tarea = a.motor.crear(&activar, "Computador de prueba").unwrap();
    a.al_dia(tarea);
    let hoja = a.motor.hoja_de_recuperacion().unwrap().unwrap();

    // Vincular.
    let codigo = match a.correr(Tarea::invitar()).resultado {
        Resultado::Invitacion { codigo, .. } => codigo.escribir(),
        otro => panic!("{otro:?}"),
    };
    let tarea = b.motor.vincular(&codigo, "Celular de prueba").unwrap();
    b.al_dia(tarea);
    assert_eq!(b.clientas(), ["Ana"]);

    // Enviar y recibir, con más de una entrega.
    for n in 0..250 {
        b.anotar(&format!("Rosa {n:03}"));
    }
    assert_eq!(b.al_dia(Tarea::sincronizar()).informe.enviadas, 250);
    assert_eq!(a.al_dia(Tarea::sincronizar()).informe.recibidas, 250);
    assert_eq!(a.clientas(), b.clientas());

    // Reemplazar los de todos.
    a.anotar("Solo en A");
    let fin = a.al_dia(Tarea::reemplazar_los_de_todos());
    assert!(
        matches!(fin.informe.reemplazo, Some(Reemplazo::Hecho { .. })),
        "{fin:?}"
    );
    b.anotar("Sin enviar en B");
    let fin = b.al_dia(Tarea::sincronizar());
    assert_eq!(fin.informe.relevo.map(|r| r.sin_enviar), Some(1));
    assert_eq!(a.clientas(), b.clientas());

    // Recuperar con la hoja.
    let tarea = c.motor.recuperar(&hoja, "Recuperado de prueba").unwrap();
    c.al_dia(tarea);
    assert_eq!(c.clientas(), a.clientas());

    // Listar y revocar.
    let equipos = match a.correr(Tarea::listar_equipos()).resultado {
        Resultado::Equipos(equipos) => equipos,
        otro => panic!("{otro:?}"),
    };
    assert_eq!(equipos.len(), 3);
    let recuperado = equipos
        .iter()
        .find(|e| e.nombre.as_deref() == Some("Recuperado de prueba"))
        .unwrap();
    assert_eq!(
        a.correr(Tarea::revocar(recuperado.id.clone())).resultado,
        Resultado::Revocado
    );
    assert_eq!(
        c.correr(Tarea::sincronizar()).resultado,
        Resultado::SinAcceso
    );

    // Los que quedan se retiran.
    for equipo in [&mut b, &mut a] {
        assert_eq!(
            equipo.correr(Tarea::dejar()).resultado,
            Resultado::Dejado {
                conviene_revocar: false
            }
        );
    }
}
