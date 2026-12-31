//! Un equipo completo para las pruebas: base en disco, llavero en memoria y motor.

#![allow(dead_code)]

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use nucleo::Taller;
use nucleo::sincronizacion::{Codigo, Fin, Llavero, Motor, Resultado, Tarea, Transporte};
use zeroize::Zeroizing;

use super::servidor::{DIRECCION, INSTALACION, Servidor};

#[derive(Clone, Default)]
pub struct Llaves(pub Arc<Mutex<Option<Vec<u8>>>>);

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

pub struct Aparato {
    pub carpeta: tempfile::TempDir,
    pub llaves: Llaves,
    taller: Option<Taller>,
}

impl Aparato {
    pub fn nuevo() -> Aparato {
        let carpeta = tempfile::tempdir().unwrap();
        let taller = Some(Taller::abrir(&carpeta.path().join("taller.db")).unwrap());
        Aparato {
            carpeta,
            llaves: Llaves::default(),
            taller,
        }
    }

    pub fn t(&mut self) -> &mut Taller {
        self.taller.as_mut().unwrap()
    }

    pub fn base(&self) -> PathBuf {
        self.carpeta.path().join("taller.db")
    }

    pub fn copias(&self) -> PathBuf {
        self.carpeta.path().join("copias")
    }

    pub fn motor(&self) -> Motor {
        Motor::new(Box::new(self.llaves.clone()), &self.copias())
    }

    pub fn cerrar(&mut self) {
        self.taller = None;
    }

    /// Como al volver a abrir la app.
    pub fn reabrir(&mut self) {
        self.cerrar();
        self.taller = Some(Taller::abrir(&self.base()).unwrap());
    }

    pub fn correr(&mut self, red: &dyn Transporte, tarea: Tarea) -> Fin {
        let motor = self.motor();
        motor.ejecutar(self.t(), tarea, red).unwrap()
    }

    pub fn sincronizar(&mut self, red: &dyn Transporte) -> Fin {
        self.correr(red, Tarea::sincronizar())
    }

    /// Sincroniza y exige que termine bien.
    pub fn al_dia(&mut self, red: &dyn Transporte) -> Fin {
        let fin = self.sincronizar(red);
        assert_eq!(fin.resultado, Resultado::Sincronizado, "{fin:?}");
        fin
    }

    pub fn crear(&mut self, red: &dyn Transporte) -> Fin {
        let codigo = activacion(INSTALACION);
        let tarea = self.motor().crear(&codigo, "Computador").unwrap();
        self.correr(red, tarea)
    }

    pub fn invitar(&mut self, red: &dyn Transporte) -> String {
        match self.correr(red, Tarea::invitar()).resultado {
            Resultado::Invitacion { codigo, .. } => codigo.escribir().to_string(),
            otro => panic!("{otro:?}"),
        }
    }

    /// Lee el código que muestra `otro` y sincroniza.
    pub fn vincular(&mut self, red: &dyn Transporte, otro: &mut Aparato) -> Fin {
        let codigo = otro.invitar(red);
        let tarea = self.motor().vincular(&codigo, "Celular de Rosa").unwrap();
        self.correr(red, tarea)
    }

    pub fn clientas(&mut self) -> Vec<String> {
        let mut nombres: Vec<String> = self
            .t()
            .clientas("")
            .unwrap()
            .into_iter()
            .map(|c| c.nombre)
            .collect();
        nombres.sort();
        nombres
    }

    pub fn pendientes(&mut self) -> usize {
        let motor = self.motor();
        motor.estado(self.t()).unwrap().pendientes
    }
}

pub fn activacion(instalacion: &str) -> String {
    Codigo::Activar {
        direccion: DIRECCION.into(),
        instalacion: instalacion.into(),
    }
    .escribir()
    .to_string()
}

/// Dos equipos en el mismo taller y al día.
pub fn pareja(servidor: &Servidor) -> (Aparato, Aparato) {
    let (mut a, mut b) = (Aparato::nuevo(), Aparato::nuevo());
    assert_eq!(a.crear(servidor).resultado, Resultado::Sincronizado);
    assert_eq!(
        b.vincular(servidor, &mut a).resultado,
        Resultado::Sincronizado
    );
    (a, b)
}
