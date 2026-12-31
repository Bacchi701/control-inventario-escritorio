//! Abrir el archivo, comprobar que está sano y crear el esquema (`PRAGMA user_version`).

use std::fmt::Write;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior};

use crate::error::{Error, Result};
use crate::operaciones::aplicador::{TABLAS, Tipo};
use crate::operaciones::identificadores;
use crate::respaldo::{Temporal, con_sufijo, copiar_antes};

pub(crate) const VERSION: i64 = 2;

/// Lo que la versión 2 agrega: el punto de sincronización, en una sola fila. `espacio` es
/// nulo, y `generacion` 0, mientras el equipo no se haya sumado a ningún taller.
const SINCRONIZACION: &str = "CREATE TABLE sincronizacion (
        unico INTEGER PRIMARY KEY CHECK (unico = 1),
        espacio TEXT,
        generacion INTEGER NOT NULL DEFAULT 0,
        desde INTEGER NOT NULL DEFAULT 0,
        reemplazo INTEGER
    );
    INSERT INTO sincronizacion (unico) VALUES (1);";

pub(crate) fn abrir(ruta: &Path) -> Result<Connection> {
    // Primero en solo lectura: una base dañada o más nueva no se modifica.
    if ruta.exists() {
        // SQLite daría por buena una base vacía: es una copia a medias, no una nueva.
        if std::fs::metadata(ruta).is_ok_and(|m| m.len() == 0) {
            return Err(Error::BaseDanada);
        }
        revisar(ruta)?;
    } else {
        crear(ruta)?;
    }
    let conn = Connection::open(ruta)?;
    // Antes de cambiar el esquema, una copia de lo que hay: sin ella no se migra.
    if version(&conn).map_err(reconocer_dano)? == 1 {
        let carpeta = ruta.parent().unwrap_or(Path::new("")).join("copias");
        copiar_antes(&conn, &carpeta).map_err(reconocer_dano)?;
    }
    preparar(conn).map_err(reconocer_dano)
}

/// Un corte o el disco lleno a medias no dejan un archivo vacío en el lugar de los datos.
fn crear(ruta: &Path) -> Result<()> {
    let nueva = Temporal::nuevo(con_sufijo(ruta, ".nueva"))?;
    let conn = preparar(Connection::open(&nueva.0)?)?;
    // Al cerrar, el `-wal` pasa al archivo y desaparece.
    conn.close().map_err(|(_, e)| e)?;
    std::fs::rename(&nueva.0, ruta)?;
    Ok(())
}

pub(crate) fn en_memoria() -> Result<Connection> {
    preparar(Connection::open_in_memory()?)
}

/// La forma que debe tener la base de una versión, para comprobar las que llegan de fuera.
pub(crate) fn molde(version: i64) -> Result<Connection> {
    if version == VERSION {
        return en_memoria();
    }
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(&esquema())?;
    Ok(conn)
}

fn revisar(ruta: &Path) -> Result<()> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let comprobado = Connection::open_with_flags(ruta, flags)
        .map_err(Error::from)
        .and_then(|conn| comprobar(&conn));
    match comprobado.map_err(reconocer_dano) {
        // Quedó un cierre a medias que solo se puede recuperar escribiendo.
        Err(Error::Sqlite(e)) if e.sqlite_error_code() == Some(ErrorCode::ReadOnly) => Ok(()),
        otro => otro,
    }
}

fn comprobar(conn: &Connection) -> Result<()> {
    if version(conn)? > VERSION {
        return Err(Error::VersionNueva);
    }
    let resultado: String = conn.query_row("PRAGMA quick_check(1)", [], |f| f.get(0))?;
    if resultado == "ok" {
        Ok(())
    } else {
        Err(Error::BaseDanada)
    }
}

fn version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |f| f.get(0))?)
}

fn reconocer_dano(error: Error) -> Error {
    match &error {
        Error::Sqlite(e)
            if matches!(
                e.sqlite_error_code(),
                Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
            ) =>
        {
            Error::BaseDanada
        }
        _ => error,
    }
}

fn preparar(mut conn: Connection) -> Result<Connection> {
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", false)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "FULL")?;

    migrar(&mut conn)?;
    Ok(conn)
}

/// Crea el esquema o lo pone al día, todo en una transacción.
pub(crate) fn migrar(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match version(&tx)? {
        0 => {
            tx.execute_batch(&esquema())?;
            tx.execute_batch(SINCRONIZACION)?;
            tx.execute(
                "INSERT INTO equipo (unico, id) VALUES (1, ?1)",
                [identificadores::nuevo()],
            )?;
            tx.pragma_update(None, "user_version", VERSION)?;
        }
        1 => {
            tx.execute_batch(SINCRONIZACION)?;
            tx.pragma_update(None, "user_version", VERSION)?;
        }
        VERSION => {}
        _ => return Err(Error::VersionNueva),
    }
    tx.commit()?;
    Ok(())
}

/// Sin llaves foráneas: las operaciones pueden llegar en cualquier orden.
fn esquema() -> String {
    let mut sql = String::from(
        "CREATE TABLE operacion (
            op_id TEXT NOT NULL PRIMARY KEY,
            tabla TEXT NOT NULL,
            id_fila TEXT NOT NULL,
            reloj TEXT NOT NULL,
            contenido TEXT NOT NULL,
            aplicada INTEGER NOT NULL,
            enviada INTEGER NOT NULL DEFAULT 0,
            recibida_en INTEGER NOT NULL
        );
        CREATE TABLE campo_version (
            tabla TEXT NOT NULL,
            id TEXT NOT NULL,
            campo TEXT NOT NULL,
            reloj TEXT NOT NULL,
            op_id TEXT NOT NULL,
            PRIMARY KEY (tabla, id, campo)
        );
        CREATE TABLE equipo (
            unico INTEGER PRIMARY KEY CHECK (unico = 1),
            id TEXT NOT NULL,
            ultimo_reloj TEXT
        );",
    );
    for tabla in &TABLAS {
        let _ = write!(
            sql,
            "CREATE TABLE {} (id TEXT NOT NULL PRIMARY KEY",
            tabla.nombre
        );
        for (columna, tipo) in tabla.campos {
            let _ = match tipo {
                Tipo::Texto | Tipo::Lista(_) | Tipo::Fecha => {
                    write!(sql, ", {columna} TEXT NOT NULL DEFAULT ''")
                }
                Tipo::TextoNulo | Tipo::FechaNula => write!(sql, ", {columna} TEXT"),
                Tipo::Entero(n) => write!(sql, ", {columna} INTEGER NOT NULL DEFAULT {n}"),
                Tipo::EnteroPositivo | Tipo::EnteroNoNegativo => {
                    write!(sql, ", {columna} INTEGER NOT NULL DEFAULT 0")
                }
                Tipo::EnteroNulo => write!(sql, ", {columna} INTEGER"),
                Tipo::Logico => write!(sql, ", {columna} INTEGER NOT NULL DEFAULT 0"),
            };
        }
        sql.push_str(");");
    }
    for (vista, tabla) in [
        ("stock_vigente", "mov_stock"),
        ("dinero_vigente", "mov_dinero"),
    ] {
        let _ = write!(
            sql,
            "CREATE VIEW {vista} AS SELECT m.* FROM {tabla} m WHERE NOT EXISTS
             (SELECT 1 FROM anulacion a WHERE a.movimiento_id = m.id AND a.tabla = '{tabla}');"
        );
    }
    // Candidatos a conflicto: movimientos que llegaron más de una vez. Cuál lo es se decide
    // en Rust (`calculo::hay_conflicto`) con las operaciones guardadas, así no depende del orden.
    sql.push_str(
        "CREATE VIEW movimiento_repetido AS
         SELECT tabla, id_fila AS id FROM operacion
         WHERE aplicada = 1 AND tabla IN ('mov_stock', 'mov_dinero')
         GROUP BY tabla, id_fila
         HAVING count(*) > 1;",
    );
    for (tabla, columna) in [
        ("modelo_material", "articulo_id"),
        ("pedido", "estado"),
        ("pedido_item", "pedido_id"),
        ("pedido_material", "pedido_id"),
        ("pedido_material", "articulo_id"),
        ("mov_stock", "pedido_id"),
        ("mov_stock", "articulo_id"),
        ("mov_stock", "fecha"),
        ("mov_stock", "grupo_id"),
        ("mov_dinero", "pedido_id"),
        ("mov_dinero", "fecha"),
        ("mov_dinero", "grupo_id"),
        ("anulacion", "movimiento_id"),
    ] {
        let _ = write!(
            sql,
            "CREATE INDEX {tabla}_{columna} ON {tabla} ({columna});"
        );
    }
    sql.push_str("CREATE INDEX operacion_pendiente ON operacion (op_id) WHERE aplicada = 0;");
    sql.push_str(
        "CREATE INDEX operacion_fila ON operacion (tabla, id_fila, reloj, op_id, aplicada);",
    );
    sql
}
