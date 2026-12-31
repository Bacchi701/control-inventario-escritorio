//! Lo que la sincronización lee y cambia en la base.

use std::collections::{HashSet, VecDeque};
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::error::Result;
use crate::operaciones::aplicador::{self, TABLAS};
use crate::operaciones::{Reloj, es_de};
use crate::respaldo::copiar_antes;
use crate::taller::{Taller, operacion_de, volver_a_comprobar};

pub(super) const DIA: i64 = 24 * 60 * 60 * 1000;

/// La fila de `sincronizacion`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Punto {
    pub espacio: Option<String>,
    pub generacion: i64,
    pub desde: i64,
    /// La generación que este equipo está preparando.
    pub reemplazo: Option<i64>,
}

pub(super) fn punto(conn: &Connection) -> Result<Punto> {
    Ok(conn.query_row(
        "SELECT espacio, generacion, desde, reemplazo FROM sincronizacion",
        [],
        |f| {
            Ok(Punto {
                espacio: f.get(0)?,
                generacion: f.get(1)?,
                desde: f.get(2)?,
                reemplazo: f.get(3)?,
            })
        },
    )?)
}

pub(super) fn guardar_punto(conn: &Connection, p: &Punto) -> Result<()> {
    conn.execute(
        "UPDATE sincronizacion SET espacio = ?1, generacion = ?2, desde = ?3, reemplazo = ?4",
        params![p.espacio, p.generacion, p.desde, p.reemplazo],
    )?;
    Ok(())
}

/// Un reemplazo que se deja sin confirmar borra la fila entera (§7): así, al volver, ella
/// elige, y los dos conjuntos de datos no se mezclan solos. Sin reemplazo no hace nada.
pub(super) fn olvidar_reemplazo(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE sincronizacion SET espacio = NULL, generacion = 0, desde = 0, reemplazo = NULL
         WHERE reemplazo IS NOT NULL",
        [],
    )?;
    Ok(())
}

/// El equipo queda como sin sumar al taller: se decide como al vincular.
pub(super) fn salir_del_taller(conn: &Connection, generacion: i64) -> Result<()> {
    let fuera = Punto {
        espacio: None,
        generacion,
        desde: 0,
        reemplazo: None,
    };
    guardar_punto(conn, &fuera)
}

fn contar(conn: &Connection, sql: &str, parametros: impl rusqlite::Params) -> Result<usize> {
    let n: i64 = conn.query_row(sql, parametros, |f| f.get(0))?;
    Ok(usize::try_from(n).unwrap_or(0))
}

pub(super) fn operaciones(conn: &Connection) -> Result<usize> {
    contar(conn, "SELECT count(*) FROM operacion", [])
}

pub(super) fn pendientes(conn: &Connection) -> Result<usize> {
    contar(conn, "SELECT count(*) FROM operacion WHERE enviada = 0", [])
}

/// El primer texto de reloj que va más de 24 horas por delante de `ahora`.
fn limite_futuro(ahora: i64) -> String {
    format!("{:013}", ahora.saturating_add(DIA + 1).max(0))
}

pub(super) fn con_hora_futura(conn: &Connection, ahora: i64) -> Result<usize> {
    contar(
        conn,
        "SELECT count(*) FROM operacion WHERE enviada = 0 AND reloj >= ?1",
        [limite_futuro(ahora)],
    )
}

/// Los `op_id` que se pueden enviar, en orden de reloj: los pendientes, o todos para
/// reemplazar los datos del taller. Los pendientes con hora futura no salen.
pub(super) fn enviables(conn: &Connection, ahora: i64, todas: bool) -> Result<VecDeque<String>> {
    let sql = if todas {
        "SELECT op_id FROM operacion WHERE enviada = 1 OR reloj < ?1 ORDER BY reloj, op_id"
    } else {
        "SELECT op_id FROM operacion WHERE enviada = 0 AND reloj < ?1 ORDER BY reloj, op_id"
    };
    let mut consulta = conn.prepare(sql)?;
    let filas = consulta.query_map([limite_futuro(ahora)], |f| f.get(0))?;
    Ok(filas.collect::<rusqlite::Result<_>>()?)
}

pub(super) fn contenido(conn: &Connection, op_id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT contenido FROM operacion WHERE op_id = ?1")?
        .query_row([op_id], |f| f.get(0))
        .optional()?)
}

pub(super) fn marcar_enviadas<'a>(
    conn: &Connection,
    ids: impl IntoIterator<Item = &'a String>,
) -> Result<()> {
    let mut marcar = conn.prepare_cached("UPDATE operacion SET enviada = 1 WHERE op_id = ?1")?;
    for id in ids {
        marcar.execute([id])?;
    }
    Ok(())
}

pub(super) fn marcar_sin_enviar(conn: &Connection) -> Result<()> {
    conn.execute("UPDATE operacion SET enviada = 0", [])?;
    Ok(())
}

/// Enviadas las que fueron en el reemplazo y el resto no. Casi siempre fueron casi todas,
/// así que se marcan todas de una vez y se desmarcan las pocas que no.
pub(super) fn marcar_tras_reemplazo(conn: &Connection, mandadas: &HashSet<String>) -> Result<()> {
    let fuera: Vec<String> = conn
        .prepare("SELECT op_id FROM operacion")?
        .query_map([], |f| f.get(0))?
        .filter(|id| !matches!(id, Ok(id) if mandadas.contains(id)))
        .collect::<rusqlite::Result<_>>()?;
    if fuera.len() > mandadas.len() {
        marcar_sin_enviar(conn)?;
        return marcar_enviadas(conn, mandadas);
    }
    conn.execute("UPDATE operacion SET enviada = 1", [])?;
    let mut desmarcar = conn.prepare("UPDATE operacion SET enviada = 0 WHERE op_id = ?1")?;
    for id in &fuera {
        desmarcar.execute([id])?;
    }
    Ok(())
}

/// Las tablas de datos y las versiones por campo.
fn vaciar_tablas(tx: &Transaction) -> Result<()> {
    for tabla in &TABLAS {
        tx.execute(&format!("DELETE FROM {}", tabla.nombre), [])?;
    }
    tx.execute("DELETE FROM campo_version", [])?;
    Ok(())
}

/// Vaciar (§7): los datos y las operaciones; el equipo, su reloj y el punto quedan.
pub(super) fn vaciar(tx: &Transaction) -> Result<()> {
    vaciar_tablas(tx)?;
    tx.execute("DELETE FROM operacion", [])?;
    Ok(())
}

/// §8: da un reloj nuevo a lo propio que quedó en el futuro y vuelve a armar los datos.
/// Devuelve cuántas operaciones cambió.
pub(super) fn reparar_hora(taller: &mut Taller, copias: &Path, ahora: i64) -> Result<usize> {
    if con_hora_futura(&taller.conn, ahora)? == 0 && !taller.reloj.adelantado(ahora) {
        return Ok(0);
    }
    copiar_antes(&taller.conn, copias)?;
    let tx = taller
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let limite = limite_futuro(ahora);
    let futuras: Vec<(String, String)> = tx
        .prepare(
            "SELECT op_id, contenido FROM operacion
             WHERE enviada = 0 AND aplicada = 1 AND reloj >= ?1 ORDER BY reloj, op_id",
        )?
        .query_map([&limite], |f| Ok((f.get(0)?, f.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // Solo lo aplicado adelanta el reloj, como al recibir.
    let ultimo: Option<String> = tx.query_row(
        "SELECT max(reloj) FROM operacion
         WHERE aplicada = 1 AND NOT (enviada = 0 AND reloj >= ?1)",
        [&limite],
        |f| f.get(0),
    )?;
    let mut reloj = Reloj::new(taller.equipo.clone(), ultimo);
    for (op_id, texto) in &futuras {
        let Some(mut op) = operacion_de(texto) else {
            continue;
        };
        op.equipo.clone_from(&taller.equipo);
        op.reloj = reloj.siguiente(ahora);
        tx.execute(
            "UPDATE operacion SET reloj = ?1, contenido = ?2 WHERE op_id = ?3",
            params![op.reloj, serde_json::to_string(&op)?, op_id],
        )?;
    }

    rearmar(&tx, &mut reloj, ahora)?;
    tx.execute("UPDATE equipo SET ultimo_reloj = ?1", [reloj.actual()])?;
    tx.commit()?;
    taller.reloj = reloj;
    Ok(futuras.len())
}

/// Una copia anterior a una reparación trae, sin enviar, operaciones que ya se enviaron con
/// otro reloj. Vale la del servidor: se guarda, se rearman los datos y el reloj vuelve a
/// salir de lo aplicado. Sin esto quedaría en el futuro y nada nuevo se enviaría.
pub(super) fn adoptar_reparadas(
    taller: &mut Taller,
    recibidas: &[impl AsRef<str>],
    ahora: i64,
) -> Result<()> {
    let tx = taller
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut cambiadas = 0;
    {
        let mut reemplazar = tx.prepare_cached(
            "UPDATE operacion SET reloj = ?1, contenido = ?2, enviada = 1
             WHERE op_id = ?3 AND enviada = 0 AND reloj <> ?1",
        )?;
        for texto in recibidas {
            if let Some(op) = operacion_de(texto.as_ref()) {
                cambiadas += reemplazar.execute(params![op.reloj, texto.as_ref(), op.op_id])?;
            }
        }
    }
    if cambiadas == 0 {
        return Ok(());
    }
    let ultimo: Option<String> = tx.query_row(
        "SELECT max(reloj) FROM operacion WHERE aplicada = 1",
        [],
        |f| f.get(0),
    )?;
    let mut reloj = Reloj::new(taller.equipo.clone(), ultimo);
    rearmar(&tx, &mut reloj, ahora)?;
    tx.execute("UPDATE equipo SET ultimo_reloj = ?1", [reloj.actual()])?;
    tx.commit()?;
    taller.reloj = reloj;
    Ok(())
}

/// Vacía las tablas de datos y vuelve a aplicar todas las operaciones.
fn rearmar(tx: &Transaction, reloj: &mut Reloj, ahora: i64) -> Result<()> {
    vaciar_tablas(tx)?;
    let aplicadas: Vec<String> = tx
        .prepare("SELECT contenido FROM operacion WHERE aplicada = 1 ORDER BY reloj, op_id")?
        .query_map([], |f| f.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    // Ya se aceptaron una vez: no se vuelve a mirar la hora.
    for op in aplicadas.iter().filter_map(|texto| operacion_de(texto)) {
        if !es_de(&op.reloj, &op.equipo) {
            continue;
        }
        if let Some(tabla) = aplicador::tabla(&op.tabla)
            && let Ok(valores) = aplicador::validar(tabla, &op.id, &op.campos)
        {
            aplicador::aplicar(tx, tabla, &op, valores)?;
        }
    }
    volver_a_comprobar(tx, reloj, ahora)
}
