//! Copias de los datos: diarias, a un archivo con contraseña y a CSV.

mod cifrado;
mod csv;
mod diario;
mod reemplazo;

pub use cifrado::{exportar, importar};
pub use csv::TablaCsv;
pub(crate) use diario::copiar_antes;
pub use diario::{CopiaLocal, copias, copias_locales, ultima_copia};
pub use reemplazo::{ResultadoImportar, restaurar};

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

/// La ruta con `sufijo` pegado al nombre: `taller.db` + `-wal`.
pub(crate) fn con_sufijo(ruta: &Path, sufijo: &str) -> PathBuf {
    let mut nombre = ruta.as_os_str().to_owned();
    nombre.push(sufijo);
    nombre.into()
}

/// Borra las copias sin cifrar que un cierre a mitad de exportar o importar pudo dejar
/// junto a la base. Se llama al abrir la app, cuando nadie las usa.
pub fn limpiar_temporales(base: &Path) {
    for sufijo in [".exportar", ".importar"] {
        // Crear el temporal y soltarlo lo borra, con sus auxiliares.
        drop(Temporal::nuevo(con_sufijo(base, sufijo)));
    }
}

/// Un archivo de SQLite y los que lo acompañan, con el principal al final.
const CON_AUXILIARES: [&str; 4] = ["-journal", "-wal", "-shm", ""];

/// Un archivo de trabajo que se borra, con los de SQLite, al soltarlo.
pub(crate) struct Temporal(pub PathBuf);

impl Temporal {
    /// Vacía el lugar: quedaría algo de una vez que se cortó.
    pub(crate) fn nuevo(ruta: PathBuf) -> Result<Temporal> {
        // Los auxiliares primero: SQLite aplicaría un `-journal` viejo al archivo nuevo.
        for sufijo in CON_AUXILIARES {
            match fs::remove_file(con_sufijo(&ruta, sufijo)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(Temporal(ruta))
    }
}

impl Drop for Temporal {
    fn drop(&mut self) {
        for sufijo in CON_AUXILIARES {
            // Si ya se renombró no hay nada que borrar.
            let _ = fs::remove_file(con_sufijo(&self.0, sufijo));
        }
    }
}

/// SQLite recibe las rutas como texto.
pub(crate) fn como_texto(ruta: &Path) -> Result<&str> {
    ruta.to_str().ok_or(Error::DatoInvalido("ruta"))
}

/// Escribe completo en un temporal de la misma carpeta y después renombra.
pub(crate) fn escribir(destino: &Path, partes: &[&[u8]]) -> Result<()> {
    use std::io::Write;
    let temporal = Temporal::nuevo(con_sufijo(destino, ".tmp"))?;
    let mut archivo = fs::File::create(&temporal.0)?;
    for parte in partes {
        archivo.write_all(parte)?;
    }
    archivo.sync_all()?;
    drop(archivo);
    fs::rename(&temporal.0, destino)?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_temporal_nuevo_no_hereda_los_auxiliares_de_un_intento_cortado() {
        let carpeta = tempfile::tempdir().unwrap();
        let ruta = carpeta.path().join("taller.db.importar");
        for sufijo in ["", "-wal", "-shm", "-journal"] {
            fs::write(con_sufijo(&ruta, sufijo), "resto").unwrap();
        }
        let temporal = Temporal::nuevo(ruta).unwrap();
        assert_eq!(fs::read_dir(carpeta.path()).unwrap().count(), 0);
        drop(temporal);
    }
}
