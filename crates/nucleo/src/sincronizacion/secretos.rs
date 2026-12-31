//! Lo que va fuera de la base (§5), guardado en el llavero del sistema.

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use super::Llavero;
use crate::error::Result;

#[derive(Serialize, Deserialize)]
pub(super) struct Secretos {
    pub direccion: String,
    pub espacio: String,
    pub clave: String,
    pub credencial: String,
    pub secreto: String,
    /// La última generación que este equipo conoció.
    pub generacion: i64,
    /// La huella del código leído, para no empezar de nuevo si se lee otra vez.
    pub origen: String,
    /// Crear, vincular o recuperar sin respuesta todavía.
    pub registro: Option<Registro>,
    /// El código de la hoja, hasta que ella confirma que la guardó.
    pub recuperacion: Option<String>,
}

/// La petición tal cual, para repetirla igual tras un corte.
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Registro {
    pub ruta: String,
    pub cuerpo: String,
}

impl Drop for Secretos {
    fn drop(&mut self) {
        self.clave.zeroize();
        self.secreto.zeroize();
        self.recuperacion.zeroize();
    }
}

impl Drop for Registro {
    fn drop(&mut self) {
        self.cuerpo.zeroize();
    }
}

pub(super) fn leer(llavero: &dyn Llavero) -> Result<Option<Secretos>> {
    match llavero.leer()? {
        // Sin el detalle de `serde_json`, que puede citar lo que encontró.
        Some(datos) => serde_json::from_slice(&datos)
            .map(Some)
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData).into()),
        None => Ok(None),
    }
}

pub(super) fn guardar(llavero: &dyn Llavero, secretos: &Secretos) -> Result<()> {
    let datos = Zeroizing::new(serde_json::to_vec(secretos)?);
    Ok(llavero.guardar(&datos)?)
}
