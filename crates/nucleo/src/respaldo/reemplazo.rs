//! Cambiar la base por otra ya comprobada sin perder la actual.

use std::fs;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension};

use super::diario::{ANTES, MOMENTO};
use super::{Temporal, con_sufijo, escribir};
use crate::base;
use crate::error::{Error, Result};
use crate::operaciones::{identificadores, utilizable};
use crate::taller::Taller;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoImportar {
    Listo,
    /// La contraseña no abre el archivo, o el archivo cambió o está cortado: el cifrado
    /// no permite distinguirlo, y el texto para ella debe decir ambas cosas.
    ContrasenaIncorrecta,
    ArchivoDanado,
    /// Es de una versión más nueva de Taller: hay que actualizar la app.
    VersionNueva,
    /// Un respaldo de otra app, por ejemplo el del celular.
    DeOtraApp,
}

/// Pone una copia diaria como base actual. Nadie puede tener la base abierta.
pub fn restaurar(copia: &Path, base: &Path, carpeta_copias: &Path) -> Result<ResultadoImportar> {
    reemplazar(&fs::read(copia)?, base, carpeta_copias)
}

/// Los nombres de tablas, vistas, índices y columnas.
fn forma(conn: &Connection) -> Result<Vec<String>> {
    // Con la definición completa: una vista o una clave cambiadas no se ven en los nombres.
    let mut consulta = conn.prepare(
        "SELECT m.type || ' ' || m.name || ' ' || coalesce(c.name, '') || ' ' ||
                coalesce(m.sql, '')
         FROM sqlite_master m LEFT JOIN pragma_table_info(m.name) c ON m.type = 'table'
         ORDER BY 1",
    )?;
    // Sin espacios, para que la sangría del esquema no cuente.
    let filas = consulta.query_map([], |f| {
        let fila: String = f.get(0)?;
        Ok(fila.split_whitespace().collect())
    })?;
    Ok(filas.collect::<rusqlite::Result<_>>()?)
}

fn comprobar(ruta: &Path) -> Result<ResultadoImportar> {
    let conn = Connection::open_with_flags(ruta, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.pragma_update(None, "trusted_schema", false)?;
    let sana: String = conn.query_row("PRAGMA integrity_check(1)", [], |f| f.get(0))?;
    if sana != "ok" {
        return Ok(ResultadoImportar::ArchivoDanado);
    }
    let de_room = conn
        .prepare("SELECT 1 FROM sqlite_master WHERE name = 'room_master_table'")?
        .exists([])?;
    if de_room {
        return Ok(ResultadoImportar::DeOtraApp);
    }
    let version: i64 = conn.query_row("PRAGMA user_version", [], |f| f.get(0))?;
    if version > base::VERSION {
        return Ok(ResultadoImportar::VersionNueva);
    }
    if version < 1 || forma(&conn)? != forma(&base::molde(version)?)? {
        return Ok(ResultadoImportar::DeOtraApp);
    }
    let reloj: Option<String> =
        conn.query_row("SELECT ultimo_reloj FROM equipo", [], |f| f.get(0))?;
    if reloj.is_some_and(|r| !utilizable(&r)) {
        return Ok(ResultadoImportar::ArchivoDanado);
    }
    Ok(ResultadoImportar::Listo)
}

/// Un fallo de este equipo, no del archivo que se revisa.
fn es_del_entorno(error: &rusqlite::Error) -> bool {
    use ErrorCode::*;
    matches!(
        error.sqlite_error_code(),
        Some(
            CannotOpen
                | SystemIoFailure
                | DatabaseBusy
                | DatabaseLocked
                | DiskFull
                | PermissionDenied
                | ReadOnly
                | OutOfMemory
        )
    )
}

/// Lo último antes de poner la base nueva en su lugar: que la app la abra.
fn se_abre(ruta: &Path) -> Result<bool> {
    match Taller::abrir(ruta).map(drop) {
        Ok(()) => {
            let conn = Connection::open(ruta)?;
            conn.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))?;
            Ok(true)
        }
        Err(Error::Sqlite(e)) if es_del_entorno(&e) => Err(e.into()),
        Err(Error::Archivo(e)) => Err(e.into()),
        Err(_) => Ok(false),
    }
}

fn ultimo_reloj(ruta: &Path) -> Option<String> {
    let conn = Connection::open_with_flags(ruta, OpenFlags::SQLITE_OPEN_READ_WRITE).ok()?;
    conn.query_row("SELECT ultimo_reloj FROM equipo", [], |f| f.get(0))
        .optional()
        .ok()
        .flatten()
        .flatten()
}

/// Si los datos de ahora tienen un reemplazo sin confirmar.
fn reemplazo_a_medias(ruta: &Path) -> bool {
    Connection::open_with_flags(ruta, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .and_then(|conn| {
            conn.query_row(
                "SELECT reemplazo IS NOT NULL FROM sincronizacion",
                [],
                |f| f.get(0),
            )
        })
        // Sin base, o de la versión 1, no hay ninguno.
        .unwrap_or(false)
}

/// Equipo nuevo, para no repetir relojes ya emitidos, y nunca un reloj anterior al que
/// había aquí. Queda en un solo archivo, sin `-wal`.
fn preparar(ruta: &Path, reloj_actual: Option<String>, abandonado: bool) -> Result<()> {
    let mut conn = Connection::open(ruta)?;
    base::migrar(&mut conn)?;
    // Una copia nunca retoma sola un reemplazo viejo, y restaurar abandona el que hubiera:
    // en los dos casos se borra la fila entera, para que ella elija (§7).
    conn.execute(
        "UPDATE sincronizacion SET espacio = NULL, generacion = 0, desde = 0, reemplazo = NULL
         WHERE reemplazo IS NOT NULL OR ?1",
        [abandonado],
    )?;
    conn.execute(
        "UPDATE equipo SET id = ?1,
             ultimo_reloj = CASE
                 WHEN ?2 IS NULL OR ultimo_reloj >= ?2 THEN ultimo_reloj ELSE ?2 END",
        (identificadores::nuevo(), reloj_actual),
    )?;
    conn.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))?;
    conn.close().map_err(|(_, e)| e)?;
    Ok(())
}

/// Mete el `-wal` en el archivo principal y lo quita, lo que solo se puede si nadie más
/// tiene la base abierta. Una base dañada se deja como está. `false`: no se puede leer.
fn juntar(base: &Path) -> Result<bool> {
    let juntado =
        Connection::open_with_flags(base, OpenFlags::SQLITE_OPEN_READ_WRITE).and_then(|conn| {
            conn.busy_timeout(Duration::from_millis(200))?;
            conn.query_row("PRAGMA journal_mode = DELETE", [], |f| {
                f.get::<_, String>(0)
            })
        });
    match juntado {
        Ok(modo) if modo == "delete" => Ok(true),
        Ok(_) => Err(Error::BaseEnUso),
        Err(e) => match e.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Err(Error::BaseEnUso),
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => Ok(true),
            // El disco no la deja leer: se aparta sin leerla.
            Some(ErrorCode::SystemIoFailure) => Ok(false),
            _ => Err(e.into()),
        },
    }
}

/// Copia lo actual con un nombre que la limpieza de las diarias no borra. `false` si el
/// disco no deja leerlo; un fallo al escribir la copia es un error.
fn guardar_actual(base: &Path, carpeta: &Path, leer: Lector) -> Result<bool> {
    fs::create_dir_all(carpeta)?;
    let destino = carpeta.join(format!("{ANTES}{}.db", momento()));
    // Si la base está dañada puede quedar un `-wal` con datos.
    for sufijo in ["-wal", ""] {
        let origen = con_sufijo(base, sufijo);
        if !origen.exists() {
            continue;
        }
        match leer(&origen) {
            Ok(datos) => escribir(&con_sufijo(&destino, sufijo), &[&datos])?,
            // Otro programa la tiene tomada (32 y 33 en Windows): no es el disco.
            Err(e)
                if e.kind() == std::io::ErrorKind::PermissionDenied
                    || matches!(e.raw_os_error(), Some(32 | 33)) =>
            {
                return Err(e.into());
            }
            Err(_) => return Ok(false),
        }
    }
    Ok(true)
}

fn momento() -> String {
    chrono::Local::now().format(MOMENTO).to_string()
}

/// Cómo se leen los archivos de la base actual; las pruebas simulan un disco que falla.
type Lector<'a> = &'a dyn Fn(&Path) -> std::io::Result<Vec<u8>>;

/// `datos` es el SQLite que se quiere dejar como base.
pub(super) fn reemplazar(
    datos: &[u8],
    base: &Path,
    carpeta_copias: &Path,
) -> Result<ResultadoImportar> {
    reemplazar_leyendo(datos, base, carpeta_copias, &|ruta| fs::read(ruta))
}

fn reemplazar_leyendo(
    datos: &[u8],
    base: &Path,
    carpeta_copias: &Path,
    leer: Lector,
) -> Result<ResultadoImportar> {
    let nueva = Temporal::nuevo(con_sufijo(base, ".importar"))?;
    fs::write(&nueva.0, datos)?;
    let resultado = match comprobar(&nueva.0) {
        Ok(resultado) => resultado,
        // Ni siquiera se puede leer como base.
        Err(Error::Sqlite(e)) if !es_del_entorno(&e) => ResultadoImportar::ArchivoDanado,
        Err(otro) => return Err(otro),
    };
    if resultado != ResultadoImportar::Listo {
        return Ok(resultado);
    }

    let mut legible = true;
    let mut reloj = None;
    let mut abandonado = false;
    // Con 0 bytes, abrirla haría que SQLite borrara un `-wal` que todavía tiene datos.
    let vacia = fs::metadata(base).is_ok_and(|m| m.len() == 0);
    if base.exists() && !vacia {
        legible = juntar(base)?;
        reloj = ultimo_reloj(base).filter(|r| utilizable(r));
        abandonado = legible && reemplazo_a_medias(base);
    }
    preparar(&nueva.0, reloj, abandonado)?;
    if !se_abre(&nueva.0)? {
        return Ok(ResultadoImportar::ArchivoDanado);
    }
    if legible && base.exists() {
        legible = guardar_actual(base, carpeta_copias, leer)?;
    }

    // Un `-wal` viejo junto a la base nueva la estropearía: se apartan antes, y vuelven
    // si algo falla. Lo que no se pudo copiar se aparta entero y se conserva.
    let apartar: &[&str] = if legible {
        &["-wal", "-shm"]
    } else {
        &["", "-wal", "-shm", "-journal"]
    };
    let danada = con_sufijo(base, &format!(".danada-{}", momento()));
    let mut apartados = Vec::new();
    let mut cambiar = || -> Result<()> {
        for sufijo in apartar {
            let de_antes = con_sufijo(base, sufijo);
            if de_antes.exists() {
                let aparte = if legible {
                    con_sufijo(&de_antes, ".anterior")
                } else {
                    con_sufijo(&danada, sufijo)
                };
                fs::rename(&de_antes, &aparte)?;
                apartados.push((aparte, de_antes));
            }
        }
        // El renombrado reemplaza de una vez.
        fs::rename(&nueva.0, base)?;
        Ok(())
    };
    let cambiado = cambiar();
    for (aparte, de_antes) in apartados {
        match cambiado {
            Ok(()) if legible => {
                let _ = fs::remove_file(aparte);
            }
            Ok(()) => {}
            Err(_) => fs::rename(aparte, de_antes)?,
        }
    }
    cambiado.map(|()| ResultadoImportar::Listo)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_fallo_de_este_equipo_no_es_un_respaldo_danado() {
        use rusqlite::ffi;
        let de = |codigo| rusqlite::Error::SqliteFailure(ffi::Error::new(codigo), None);
        for codigo in [
            ffi::SQLITE_CANTOPEN,
            ffi::SQLITE_IOERR,
            ffi::SQLITE_BUSY,
            ffi::SQLITE_LOCKED,
            ffi::SQLITE_FULL,
            ffi::SQLITE_PERM,
            ffi::SQLITE_READONLY,
            ffi::SQLITE_NOMEM,
        ] {
            assert!(es_del_entorno(&de(codigo)), "{codigo}");
        }
        for codigo in [ffi::SQLITE_CORRUPT, ffi::SQLITE_NOTADB, ffi::SQLITE_ERROR] {
            assert!(!es_del_entorno(&de(codigo)), "{codigo}");
        }
    }

    #[test]
    fn una_base_que_el_disco_no_deja_leer_se_aparta_sin_leerla() {
        let carpeta = tempfile::tempdir().unwrap();
        let base = carpeta.path().join("taller.db");
        let copia = carpeta.path().join("copia.db");
        Taller::abrir(&copia).unwrap();
        fs::write(&base, "sector malo").unwrap();
        let datos = fs::read(&copia).unwrap();
        let falla = |_: &Path| Err(std::io::Error::other("error de lectura"));

        let copias = carpeta.path().join("copias");
        let resultado = reemplazar_leyendo(&datos, &base, &copias, &falla).unwrap();
        assert_eq!(resultado, ResultadoImportar::Listo);
        Taller::abrir(&base).unwrap();
        let apartada = fs::read_dir(carpeta.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.to_string_lossy().contains("taller.db.danada-"))
            .unwrap();
        assert_eq!(fs::read_to_string(apartada).unwrap(), "sector malo");
    }
}
