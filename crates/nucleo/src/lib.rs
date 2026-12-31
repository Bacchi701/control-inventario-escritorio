//! Lógica, datos y sincronización de Taller. No conoce la ventana.

mod base;
pub mod calculo;
pub mod error;
pub mod formato;
pub mod operaciones;
pub mod repos;
pub mod respaldo;
pub mod sincronizacion;
mod taller;

pub use error::{Error, Result};
pub use operaciones::{Cambio, Operacion, identificadores};
/// Para reconocer errores de SQLite, como el disco lleno, en `Error::Sqlite`.
pub use rusqlite::ErrorCode as CodigoSqlite;
pub use taller::{Conflicto, Taller};
