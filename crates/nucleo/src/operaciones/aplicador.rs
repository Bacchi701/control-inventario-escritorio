//! Las tablas del contrato y la mezcla de operaciones sobre ellas.
//! A SQL solo llegan los nombres escritos aquí; los de una operación se comparan con ellos.

use rusqlite::types::Value as Sql;
use rusqlite::{OptionalExtension, Transaction, params, params_from_iter};
use serde_json::{Map, Value};

use super::Operacion;
use crate::error::Result;

#[derive(Clone, Copy)]
pub(crate) enum Tipo {
    Texto,
    /// Texto de una lista cerrada.
    Lista(&'static [&'static str]),
    /// `AAAA-MM-DD` de un día que existe.
    Fecha,
    FechaNula,
    EnteroPositivo,
    EnteroNoNegativo,
    TextoNulo,
    /// Entero obligatorio, con su valor por defecto.
    Entero(i64),
    EnteroNulo,
    Logico,
}

pub(crate) struct Tabla {
    pub nombre: &'static str,
    /// Los movimientos se insertan una vez; las fichas se mezclan campo por campo.
    pub movimiento: bool,
    pub campos: &'static [(&'static str, Tipo)],
}

use Tipo::{
    Entero, EnteroNoNegativo, EnteroNulo, EnteroPositivo, Fecha, FechaNula, Lista, Logico, Texto,
    TextoNulo,
};

pub(crate) const UNIDADES: [&str; 7] = ["m", "cm", "unidad", "kg", "g", "rollo", "cono"];
const ESTADOS: [&str; 6] = [
    "presupuesto",
    "confirmado",
    "en_confeccion",
    "listo",
    "entregado",
    "cancelado",
];
const TIPOS_STOCK: [&str; 8] = [
    "inicial",
    "compra",
    "consumo",
    "produccion",
    "venta",
    "ajuste",
    "recuperado",
    "merma",
];
const TIPOS_DINERO: [&str; 6] = [
    "pago_pedido",
    "pago_previo",
    "venta",
    "compra",
    "gasto",
    "devolucion",
];

const fn ficha(nombre: &'static str, campos: &'static [(&'static str, Tipo)]) -> Tabla {
    Tabla {
        nombre,
        movimiento: false,
        campos,
    }
}

const fn movimiento(nombre: &'static str, campos: &'static [(&'static str, Tipo)]) -> Tabla {
    Tabla {
        nombre,
        movimiento: true,
        campos,
    }
}

pub(crate) const TABLAS: [Tabla; 11] = [
    ficha(
        "clienta",
        &[
            ("nombre", Texto),
            ("telefono", Texto),
            ("medidas", Texto),
            ("notas", Texto),
            ("archivada", Logico),
            ("creado_en", EnteroNulo),
        ],
    ),
    ficha(
        "articulo",
        &[
            ("nombre", Texto),
            ("tipo", Lista(&["material", "prenda"])),
            ("unidad", Lista(&UNIDADES)),
            ("minimo", Entero(0)),
            ("precio_venta", Entero(0)),
            ("archivado", Logico),
            ("creado_en", EnteroNulo),
        ],
    ),
    ficha(
        "modelo",
        &[
            ("nombre", Texto),
            ("minutos", Entero(0)),
            ("precio", Entero(0)),
            ("archivado", Logico),
            ("creado_en", EnteroNulo),
        ],
    ),
    ficha(
        "modelo_material",
        &[
            ("modelo_id", Texto),
            ("articulo_id", Texto),
            ("cantidad", Entero(0)),
            ("quitado", Logico),
            ("creado_en", EnteroNulo),
        ],
    ),
    ficha(
        "pedido",
        &[
            ("clienta_id", Texto),
            ("estado", Lista(&ESTADOS)),
            ("anticipo", Entero(0)),
            ("entrega_prometida", FechaNula),
            ("fecha_cierre", FechaNula),
            ("notas", Texto),
            ("ciclo", Entero(0)),
            ("conserva_consumo", Logico),
            ("creado_en", EnteroNulo),
        ],
    ),
    ficha(
        "pedido_item",
        &[
            ("pedido_id", Texto),
            ("descripcion", Texto),
            ("modelo_id", TextoNulo),
            ("prenda_id", TextoNulo),
            ("cantidad", Entero(0)),
            ("precio_unitario", Entero(0)),
            ("minutos", Entero(0)),
            ("orden", Entero(0)),
            ("quitado", Logico),
            ("creado_en", EnteroNulo),
        ],
    ),
    ficha(
        "pedido_material",
        &[
            ("pedido_id", Texto),
            ("pedido_item_id", Texto),
            ("articulo_id", Texto),
            ("cantidad", Entero(0)),
            ("aporta_clienta", Logico),
            ("quitado", Logico),
            ("creado_en", EnteroNulo),
        ],
    ),
    ficha(
        "ajustes",
        &[
            ("valor_hora", Entero(0)),
            ("margen", Entero(30)),
            ("anticipo_pct", Entero(50)),
            ("dias_aviso", Entero(3)),
            ("creado_en", EnteroNulo),
        ],
    ),
    movimiento(
        "mov_stock",
        &[
            ("articulo_id", Texto),
            ("tipo", Lista(&TIPOS_STOCK)),
            ("cantidad", Entero(0)),
            ("costo", EnteroNoNegativo),
            ("fecha", Fecha),
            ("pedido_id", TextoNulo),
            ("pedido_item_id", TextoNulo),
            ("grupo_id", Texto),
            ("nota", Texto),
            ("creado_en", Entero(0)),
        ],
    ),
    movimiento(
        "mov_dinero",
        &[
            ("tipo", Lista(&TIPOS_DINERO)),
            ("importe", EnteroPositivo),
            ("fecha", Fecha),
            ("pedido_id", TextoNulo),
            ("grupo_id", Texto),
            ("nota", Texto),
            ("creado_en", Entero(0)),
        ],
    ),
    movimiento(
        "anulacion",
        &[
            ("tabla", Lista(&["mov_stock", "mov_dinero"])),
            ("movimiento_id", Texto),
            ("creado_en", Entero(0)),
        ],
    ),
];

pub(crate) fn tabla(nombre: &str) -> Option<&'static Tabla> {
    TABLAS.iter().find(|t| t.nombre == nombre)
}

/// Columnas y valores listos para SQL.
pub(crate) type Valores = Vec<(&'static str, Sql)>;

/// Diez caracteres `AAAA-MM-DD` de un día que existe.
fn es_fecha(texto: &str) -> bool {
    let forma = texto.len() == 10
        && texto.bytes().enumerate().all(|(i, c)| match i {
            4 | 7 => c == b'-',
            _ => c.is_ascii_digit(),
        });
    forma && chrono::NaiveDate::parse_from_str(texto, "%Y-%m-%d").is_ok()
}

/// El valor listo para SQL, si cumple el tipo y la lista de la columna. Nada se convierte:
/// `as_i64` rechaza decimales, exponentes, `-0` y lo que no cabe en 64 bits.
fn valor_sql(tipo: Tipo, valor: &Value) -> Option<Sql> {
    let texto = |s: &String, vale: bool| vale.then(|| Sql::Text(s.clone()));
    let entero = |minimo: i64| valor.as_i64().filter(|n| *n >= minimo).map(Sql::Integer);
    match (tipo, valor) {
        (TextoNulo | EnteroNulo | FechaNula, Value::Null) => Some(Sql::Null),
        (Texto | TextoNulo, Value::String(s)) => texto(s, true),
        (Lista(lista), Value::String(s)) => texto(s, lista.contains(&s.as_str())),
        (Fecha | FechaNula, Value::String(s)) => texto(s, es_fecha(s)),
        (Entero(_) | EnteroNulo, _) => entero(i64::MIN),
        (EnteroPositivo, _) => entero(1),
        (EnteroNoNegativo, _) => entero(0),
        (Logico, _) => entero(0).filter(|n| matches!(n, Sql::Integer(0 | 1))),
        _ => None,
    }
}

/// Falla con el nombre del primer campo desconocido, con un valor que no sirve o, en un
/// movimiento, que falta. `ajustes` solo tiene la fila `ajustes`.
pub(crate) fn validar<'a>(
    tabla: &Tabla,
    id: &str,
    campos: &'a Map<String, Value>,
) -> std::result::Result<Valores, &'a str> {
    if tabla.nombre == "ajustes" && id != "ajustes" {
        return Err("id");
    }
    if tabla.movimiento
        && let Some((falta, _)) = tabla.campos.iter().find(|(c, _)| !campos.contains_key(*c))
    {
        return Err(falta);
    }
    campos
        .iter()
        .map(|(nombre, valor)| {
            let &(columna, tipo) = tabla
                .campos
                .iter()
                .find(|(columna, _)| columna == nombre)
                .ok_or(nombre.as_str())?;
            Ok((columna, valor_sql(tipo, valor).ok_or(nombre.as_str())?))
        })
        .collect()
}

/// Un `op_id` ya guardado no debe hacer nada.
pub(crate) fn ya_guardada(tx: &Transaction, op_id: &str) -> Result<bool> {
    Ok(tx
        .prepare_cached("SELECT 1 FROM operacion WHERE op_id = ?1")?
        .exists([op_id])?)
}

/// Lleva a las tablas una operación ya comprobada.
pub(crate) fn aplicar(
    tx: &Transaction,
    tabla: &Tabla,
    op: &Operacion,
    valores: Valores,
) -> Result<()> {
    if tabla.movimiento {
        aplicar_movimiento(tx, tabla, op, valores)
    } else {
        aplicar_ficha(tx, tabla, op, valores)
    }
}

/// Lo que se anota en `operacion`. `contenido` es el texto tal como se creó o llegó.
pub(crate) struct Guardada<'a> {
    pub op_id: &'a str,
    pub tabla: &'a str,
    pub id_fila: &'a str,
    pub reloj: &'a str,
    pub contenido: &'a str,
    pub aplicada: bool,
    pub enviada: bool,
    pub ahora_ms: i64,
}

pub(crate) fn guardar(tx: &Transaction, g: Guardada) -> Result<()> {
    tx.prepare_cached(
        "INSERT INTO operacion (op_id, tabla, id_fila, reloj, contenido, aplicada, enviada, recibida_en)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![
        g.op_id,
        g.tabla,
        g.id_fila,
        g.reloj,
        g.contenido,
        g.aplicada,
        g.enviada,
        g.ahora_ms,
    ])?;
    Ok(())
}

/// Con `id` repetido queda la operación de menor par (reloj, `op_id`).
fn aplicar_movimiento(
    tx: &Transaction,
    tabla: &Tabla,
    op: &Operacion,
    valores: Valores,
) -> Result<()> {
    let vigente: Option<(String, String)> = tx
        .prepare_cached(
            "SELECT reloj, op_id FROM operacion
             WHERE tabla = ?1 AND id_fila = ?2 AND aplicada = 1
             ORDER BY reloj, op_id LIMIT 1",
        )?
        .query_row([tabla.nombre, &op.id], |f| Ok((f.get(0)?, f.get(1)?)))
        .optional()?;
    if vigente.is_some_and(|(reloj, op_id)| (&reloj, &op_id) < (&op.reloj, &op.op_id)) {
        return Ok(());
    }
    let mut columnas = vec!["id"];
    let mut datos = vec![Sql::Text(op.id.clone())];
    for (columna, valor) in valores {
        columnas.push(columna);
        datos.push(valor);
    }
    let sql = format!(
        "INSERT OR REPLACE INTO {} ({}) VALUES ({})",
        tabla.nombre,
        columnas.join(", "),
        vec!["?"; columnas.len()].join(", "),
    );
    tx.prepare_cached(&sql)?.execute(params_from_iter(datos))?;
    Ok(())
}

/// Por cada campo gana el mayor par (reloj, `op_id`), anotado en `campo_version`.
fn aplicar_ficha(tx: &Transaction, tabla: &Tabla, op: &Operacion, valores: Valores) -> Result<()> {
    let crear = format!("INSERT OR IGNORE INTO {} (id) VALUES (?1)", tabla.nombre);
    tx.prepare_cached(&crear)?.execute([&op.id])?;
    for (columna, valor) in valores {
        let es_mas_nuevo = tx
            .prepare_cached(
                "INSERT INTO campo_version (tabla, id, campo, reloj, op_id)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (tabla, id, campo)
                 DO UPDATE SET reloj = excluded.reloj, op_id = excluded.op_id
                 WHERE (excluded.reloj, excluded.op_id) > (campo_version.reloj, campo_version.op_id)",
            )?
            .execute([tabla.nombre, &op.id, columna, &op.reloj, &op.op_id])?
            > 0;
        if es_mas_nuevo {
            let sql = format!("UPDATE {} SET {columna} = ?1 WHERE id = ?2", tabla.nombre);
            tx.prepare_cached(&sql)?.execute(params![valor, op.id])?;
        }
    }
    Ok(())
}
