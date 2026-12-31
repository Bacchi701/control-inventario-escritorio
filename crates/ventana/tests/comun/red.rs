//! El servidor falso detrás de una red que se puede cortar o demorar.

#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

use nucleo::sincronizacion::{Metodo, Respuesta, SinRed, Transporte};

use super::servidor::Servidor;

#[derive(Default)]
pub struct RedFalsa {
    pub servidor: Servidor,
    cortada: AtomicBool,
    /// Cuántas peticiones más pasan antes de cortarse; 0 es sin límite.
    quedan: AtomicUsize,
    /// Con `true`, las peticiones esperan.
    detenida: Mutex<bool>,
    /// Cuántas peticiones más pasan antes de detenerse; 0 es sin límite.
    antes_de_detener: AtomicUsize,
    soltar: Condvar,
}

impl RedFalsa {
    pub fn cortar(&self, cortada: bool) {
        self.quedan.store(0, Ordering::SeqCst);
        self.cortada.store(cortada, Ordering::SeqCst);
    }

    /// Deja pasar `n` peticiones y corta.
    pub fn cortar_tras(&self, n: usize) {
        self.cortada.store(false, Ordering::SeqCst);
        self.quedan.store(n + 1, Ordering::SeqCst);
    }

    /// Deja pasar `n` peticiones y detiene las siguientes.
    pub fn detener_tras(&self, n: usize) {
        self.antes_de_detener.store(n + 1, Ordering::SeqCst);
    }

    pub fn detener(&self, detenida: bool) {
        self.antes_de_detener.store(0, Ordering::SeqCst);
        *self.detenida.lock().unwrap() = detenida;
        self.soltar.notify_all();
    }
}

impl Transporte for RedFalsa {
    fn pedir(
        &self,
        metodo: Metodo,
        url: &str,
        autorizacion: Option<&str>,
        cuerpo: Option<&[u8]>,
    ) -> Result<Respuesta, SinRed> {
        let mut detenida = self.detenida.lock().unwrap();
        let faltan = self.antes_de_detener.load(Ordering::SeqCst);
        if faltan == 1 {
            *detenida = true;
        } else if faltan > 1 {
            self.antes_de_detener.store(faltan - 1, Ordering::SeqCst);
        }
        while *detenida {
            detenida = self.soltar.wait(detenida).unwrap();
        }
        drop(detenida);
        let quedan = self.quedan.load(Ordering::SeqCst);
        if quedan == 1 {
            self.cortada.store(true, Ordering::SeqCst);
        } else if quedan > 1 {
            self.quedan.store(quedan - 1, Ordering::SeqCst);
        }
        if self.cortada.load(Ordering::SeqCst) {
            return Err(SinRed);
        }
        self.servidor.pedir(metodo, url, autorizacion, cuerpo)
    }
}
