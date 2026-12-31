//! Qué hacer con los datos al abrir la app, sin ventanas: las preguntas llegan de fuera.

use std::path::Path;

use chrono::NaiveDate;
use nucleo::respaldo::{self, ResultadoImportar};
use nucleo::{Error, Taller};

use crate::app::textos;

/// Un archivo que acompaña a la base: `taller.db` + `sufijo`.
pub fn junto_a(base: &Path, sufijo: &str) -> std::path::PathBuf {
    let mut nombre = base.as_os_str().to_owned();
    nombre.push(sufijo);
    nombre.into()
}

/// Lo que se le dice y se le pregunta antes de que exista la ventana.
pub trait Mensajes {
    fn avisar(&self, texto: &str);
    /// Sí o no.
    fn preguntar(&self, texto: &str) -> bool;
}

/// Abre la base. `None` si hay que cerrar la app.
///
/// Si la base está dañada o no está, ofrece las copias diarias; nunca la reemplaza sin
/// preguntar. Un fallo de este computador no descarta una copia: se avisa y se cierra, y al
/// volver a abrir se ofrece la misma.
pub fn abrir(base: &Path, copias: &Path, hoy: NaiveDate, m: &dyn Mensajes) -> Option<Taller> {
    let diarias = respaldo::copias(copias);
    // Sin archivo se crearía una base vacía aunque haya copias: parecería que se perdió todo.
    let falta = !base.exists() && !diarias.is_empty();
    if !falta {
        match Taller::abrir(base) {
            Ok(t) => return Some(t),
            Err(Error::BaseDanada) => {}
            Err(e) => return no_se_pudo(&e, m),
        }
    }
    let que_paso = if falta {
        "No se encuentra el archivo de datos."
    } else {
        "El archivo de datos está dañado."
    };
    let despues = if falta {
        "Si respondes que no, Taller empieza vacío."
    } else {
        "El archivo dañado se guarda aparte."
    };
    for (fecha, copia) in diarias {
        if !m.preguntar(&format!(
            "{que_paso}\n\n¿Recuperar la copia del {}? Esa copia se hizo al empezar el día: lo que anotaste ese mismo día y los siguientes no estará. {despues}",
            textos::dia_largo(fecha, hoy).to_lowercase()
        )) {
            return if falta { vacia(base, copias, hoy, m) } else { None };
        }
        // Si la app sincroniza, al abrirse preguntará qué hacer con los otros equipos.
        let marca = junto_a(base, crate::app::RESTAURADA);
        if let Err(e) = std::fs::write(&marca, "") {
            return no_se_pudo(&Error::Archivo(e), m);
        }
        let restaurada = respaldo::restaurar(&copia, base, copias);
        if !matches!(restaurada, Ok(ResultadoImportar::Listo)) {
            let _ = std::fs::remove_file(&marca);
        }
        match restaurada {
            Ok(ResultadoImportar::Listo) => {
                return Taller::abrir(base).map_or_else(|e| no_se_pudo(&e, m), Some);
            }
            // La copia no sirve.
            Ok(_) => m.avisar("Esa copia tampoco se pudo abrir. Probaremos con la anterior."),
            Err(e) => return no_se_pudo(&e, m),
        }
    }
    if falta {
        m.avisar("Ninguna copia automática se pudo abrir. Taller empieza vacío.");
        return vacia(base, copias, hoy, m);
    }
    m.avisar(
        "El archivo de datos está dañado y no queda ninguna copia automática para recuperar. No se borró nada: el archivo sigue en su carpeta.",
    );
    None
}

/// Empieza de cero. Las copias que había se apartan: si no, las diarias de la base vacía las
/// irían borrando en catorce días.
fn vacia(base: &Path, copias: &Path, hoy: NaiveDate, m: &dyn Mensajes) -> Option<Taller> {
    let apartada = (1..100)
        .map(|n| copias.with_file_name(format!("copias anteriores {hoy} {n}")))
        .find(|c| !c.exists());
    if let Some(Err(e)) = apartada.map(|c| std::fs::rename(copias, c)) {
        return no_se_pudo(&Error::Archivo(e), m);
    }
    Taller::abrir(base).map_or_else(|e| no_se_pudo(&e, m), Some)
}

fn no_se_pudo(e: &Error, m: &dyn Mensajes) -> Option<Taller> {
    m.avisar(textos::error_al_abrir(e));
    None
}
