//! Una copia verificada por día; se conservan las 14 más nuevas.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use rusqlite::{Connection, OpenFlags};

use super::{Temporal, como_texto, con_sufijo};
use crate::error::{Error, Result};
use crate::taller::Taller;

const CONSERVADAS: usize = 14;
/// El principio y la hora del nombre de la copia que se guarda antes de importar.
pub(super) const ANTES: &str = "antes-de-importar-";
pub(super) const MOMENTO: &str = "%Y-%m-%d-%H%M%S%3f";

fn nombre(dia: NaiveDate) -> String {
    format!("taller-{}.db", dia.format("%Y-%m-%d"))
}

/// Las copias diarias de la carpeta, de la más nueva a la más vieja.
pub fn copias(carpeta: &Path) -> Vec<(NaiveDate, PathBuf)> {
    let Ok(entradas) = fs::read_dir(carpeta) else {
        return Vec::new();
    };
    let mut lista: Vec<(NaiveDate, PathBuf)> = entradas
        .filter_map(|entrada| {
            let ruta = entrada.ok()?.path();
            let texto = ruta.file_name()?.to_str()?;
            let dia = texto.strip_prefix("taller-")?.strip_suffix(".db")?;
            let dia = dia.parse().ok()?;
            (nombre(dia) == texto).then_some((dia, ruta))
        })
        .collect();
    lista.sort_by(|a, b| b.cmp(a));
    lista
}

/// Una copia de la carpeta, para ofrecer recuperarla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiaLocal {
    pub ruta: PathBuf,
    /// Hora local. Una copia diaria solo dice el día: va a las 00:00.
    pub cuando: NaiveDateTime,
    /// Lo que había antes de un cambio grande: importar, recuperar, actualizar la app o
    /// quedarse con los datos de otro equipo.
    pub antes_de_importar: bool,
}

/// Cuándo se hizo la copia `antes-de-importar-…` de ese nombre.
fn de_antes_de_importar(nombre: &str) -> Option<NaiveDateTime> {
    let momento = nombre.strip_prefix(ANTES)?.strip_suffix(".db")?;
    NaiveDateTime::parse_from_str(momento, MOMENTO).ok()
}

/// Las diarias y las de antes de importar, de la más nueva a la más vieja.
pub fn copias_locales(carpeta: &Path) -> Vec<CopiaLocal> {
    let diarias = copias(carpeta).into_iter().map(|(dia, ruta)| CopiaLocal {
        ruta,
        cuando: dia.and_time(NaiveTime::MIN),
        antes_de_importar: false,
    });
    let anteriores = fs::read_dir(carpeta)
        .into_iter()
        .flatten()
        .filter_map(|entrada| {
            let ruta = entrada.ok()?.path();
            let cuando = de_antes_de_importar(ruta.file_name()?.to_str()?)?;
            Some(CopiaLocal {
                ruta,
                cuando,
                antes_de_importar: true,
            })
        });
    let mut lista: Vec<CopiaLocal> = diarias.chain(anteriores).collect();
    lista.sort_by(|a, b| (b.cuando, &b.ruta).cmp(&(a.cuando, &a.ruta)));
    lista
}

pub fn ultima_copia(carpeta: &Path) -> Option<NaiveDate> {
    copias(carpeta).first().map(|(dia, _)| *dia)
}

/// Copia la base abierta en `conn` a un archivo nuevo y comprueba que quedó sana.
pub(super) fn copiar_y_comprobar(conn: &Connection, destino: &Path) -> Result<()> {
    conn.execute("VACUUM INTO ?1", [como_texto(destino)?])?;
    let copia = Connection::open_with_flags(destino, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let resultado: String = copia.query_row("PRAGMA integrity_check(1)", [], |f| f.get(0))?;
    if resultado == "ok" {
        Ok(())
    } else {
        Err(Error::BaseDanada)
    }
}

/// Guarda lo que hay ahora, comprobado, con un nombre que la limpieza de las diarias no
/// borra. Nunca pisa una copia anterior.
pub(crate) fn copiar_antes(conn: &Connection, carpeta: &Path) -> Result<PathBuf> {
    fs::create_dir_all(carpeta)?;
    let mut momento = chrono::Local::now();
    let mut destino;
    loop {
        destino = carpeta.join(format!("{ANTES}{}.db", momento.format(MOMENTO)));
        if !destino.exists() {
            break;
        }
        momento += chrono::Duration::milliseconds(1);
    }
    let temporal = Temporal::nuevo(con_sufijo(&destino, ".tmp"))?;
    copiar_y_comprobar(conn, &temporal.0)?;
    fs::rename(&temporal.0, &destino)?;
    Ok(destino)
}

impl Taller {
    /// `true` si hizo la copia de `hoy`; `false` si ya estaba. Las anteriores solo se
    /// limpian después de que la nueva quedó completa.
    pub fn respaldo_diario(&self, carpeta: &Path, hoy: NaiveDate) -> Result<bool> {
        fs::create_dir_all(carpeta)?;
        let destino = carpeta.join(nombre(hoy));
        if destino.exists() {
            return Ok(false);
        }
        let temporal = Temporal::nuevo(con_sufijo(&destino, ".tmp"))?;
        copiar_y_comprobar(&self.conn, &temporal.0)?;
        fs::rename(&temporal.0, &destino)?;
        let otras = copias(carpeta).into_iter().filter(|(dia, _)| *dia != hoy);
        for (_, vieja) in otras.skip(CONSERVADAS - 1) {
            // La copia de hoy ya está: no poder limpiar una vieja no la invalida.
            let _ = fs::remove_file(vieja);
        }
        Ok(true)
    }
}
