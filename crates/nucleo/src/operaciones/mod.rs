//! Lo que se guarda y se sincroniza: reloj, identificadores y operaciones.

pub(crate) mod aplicador;
pub mod identificadores;
mod operacion;
mod reloj;

pub use operacion::{Cambio, Operacion};
pub use reloj::Reloj;
pub(crate) use reloj::{es_de, utilizable};

#[cfg(test)]
mod pruebas;
