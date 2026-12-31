//! Errores del núcleo. Sus textos nunca llevan nombres, teléfonos ni importes.

use crate::calculo::Estado;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("el archivo de datos está dañado")]
    BaseDanada,
    #[error("los datos son de una versión más nueva de Taller: hay que actualizar la app")]
    VersionNueva,
    /// Un cambio propio que no cumple el contrato. Lleva solo nombres de tabla y de campo.
    #[error("cambio no válido: {0}")]
    CambioInvalido(String),
    /// Lo pedido no está en los datos. Lleva solo el nombre de lo que se buscaba.
    #[error("no se encontró: {0}")]
    NoExiste(&'static str),
    /// Un dato de un formulario que no sirve. Lleva solo el nombre del dato.
    #[error("dato no válido: {0}")]
    DatoInvalido(&'static str),
    /// Un texto más largo que lo que admite el contrato. Lleva solo el nombre del campo,
    /// o `operación` si lo que no cabe es el conjunto.
    #[error("dato demasiado largo: {0}")]
    DatoLargo(&'static str),
    #[error("un pedido {} no puede pasar a {}", .actual.clave(), .destino.clave())]
    DestinoNoPosible { actual: Estado, destino: Estado },
    #[error("no se pudo leer o escribir un archivo: {0}")]
    Archivo(#[from] std::io::Error),
    /// Alguien tiene abiertos los datos que se quieren reemplazar.
    #[error("los datos están abiertos en otra parte")]
    BaseEnUso,
    #[error("no se pudo cifrar")]
    Cifrado,
    #[error("error de la base de datos: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("error al convertir los datos: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
