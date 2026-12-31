//! La puerta de entrada a los datos: toda escritura pasa por aquí.

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::value::RawValue;
use serde_json::{Map, Value};

use crate::base;
use crate::calculo::hay_conflicto;
use crate::error::{Error, Result};
use crate::formato::LARGOS;
use crate::operaciones::aplicador::Guardada;
use crate::operaciones::{Cambio, Operacion, Reloj, aplicador, es_de, identificadores};

/// Un movimiento que llegó con datos distintos desde dos equipos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflicto {
    pub tabla: String,
    pub id: String,
}

pub struct Taller {
    pub(crate) conn: Connection,
    pub(crate) equipo: String,
    pub(crate) reloj: Reloj,
}

impl Taller {
    pub fn abrir(ruta: &Path) -> Result<Taller> {
        Taller::desde(base::abrir(ruta)?)
    }

    pub fn en_memoria() -> Result<Taller> {
        Taller::desde(base::en_memoria()?)
    }

    fn desde(conn: Connection) -> Result<Taller> {
        let (equipo, ultimo): (String, Option<String>) =
            conn.query_row("SELECT id, ultimo_reloj FROM equipo", [], |f| {
                Ok((f.get(0)?, f.get(1)?))
            })?;
        let reloj = Reloj::new(equipo.clone(), ultimo);
        let mut taller = Taller {
            conn,
            equipo,
            reloj,
        };
        // Lo que quedó sin aplicar puede servir ahora: pasó el tiempo o se actualizó la app.
        taller.recibir_en(&[] as &[&str], ahora_ms())?;
        Ok(taller)
    }

    /// Para las pruebas del contrato: un equipo y un último reloj dados.
    #[doc(hidden)]
    pub fn en_memoria_como(equipo: &str, ultimo: Option<&str>) -> Result<Taller> {
        let conn = base::en_memoria()?;
        conn.execute(
            "UPDATE equipo SET id = ?1, ultimo_reloj = ?2",
            [Some(equipo), ultimo],
        )?;
        Taller::desde(conn)
    }

    /// Para avisar, sin bloquear, que la hora de este equipo estuvo adelantada.
    pub fn reloj_adelantado(&self) -> bool {
        self.reloj.adelantado(ahora_ms())
    }

    /// Guarda y aplica los cambios en una sola transacción: todos o ninguno.
    pub fn registrar(&mut self, cambios: Vec<Cambio>) -> Result<()> {
        self.registrar_con(|_| Ok((cambios, ())))
    }

    /// Como `registrar`, leyendo antes dentro de la misma transacción.
    pub fn registrar_con<T>(
        &mut self,
        f: impl FnOnce(&Transaction) -> Result<(Vec<Cambio>, T)>,
    ) -> Result<T> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (cambios, salida) = f(&tx)?;
        let mut reloj = self.reloj.clone();
        for cambio in cambios {
            escribir(&tx, &self.equipo, &mut reloj, cambio)?;
        }
        confirmar(tx, &mut self.reloj, reloj)?;
        Ok(salida)
    }

    /// Mezcla operaciones de otro equipo. El resultado no depende del orden ni de las
    /// repeticiones. Lo que no se puede aplicar queda guardado con `aplicada = 0` y se
    /// vuelve a comprobar después de cada recepción y al abrir.
    pub fn aplicar(&mut self, ops: &[Operacion]) -> Result<()> {
        let textos = ops
            .iter()
            .map(serde_json::to_string)
            .collect::<serde_json::Result<Vec<_>>>()?;
        self.recibir(&textos).map(|_| ())
    }

    /// Como `aplicar`, con los textos tal como llegaron, que se guardan sin recodificar.
    /// Devuelve las posiciones de los que no tienen una envoltura legible y no se guardaron.
    pub fn recibir(&mut self, textos: &[impl AsRef<str>]) -> Result<Vec<usize>> {
        self.recibir_en(textos, ahora_ms())
    }

    /// `recibir` con la hora dada, para las pruebas.
    #[doc(hidden)]
    pub fn recibir_en(&mut self, textos: &[impl AsRef<str>], ahora: i64) -> Result<Vec<usize>> {
        self.recibir_con(textos, ahora, |_| Ok(()))
    }

    /// Como `recibir`, haciendo `antes` dentro de la misma transacción: la sincronización
    /// guarda ahí hasta dónde llegó, o vacía lo que se reemplaza.
    pub(crate) fn recibir_con(
        &mut self,
        textos: &[impl AsRef<str>],
        ahora: i64,
        antes: impl FnOnce(&Transaction) -> Result<()>,
    ) -> Result<Vec<usize>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        antes(&tx)?;
        let mut reloj = self.reloj.clone();
        let mut ilegibles = Vec::new();
        for (posicion, texto) in textos.iter().enumerate() {
            let texto = texto.as_ref();
            let Some(recibida) = leer(texto) else {
                ilegibles.push(posicion);
                continue;
            };
            let op = &recibida.op;
            if aplicador::ya_guardada(&tx, &op.op_id)? {
                continue;
            }
            let aplicada = intentar(&tx, &recibida, &mut reloj, ahora)?;
            let guardada = Guardada {
                op_id: &op.op_id,
                tabla: &op.tabla,
                id_fila: &op.id,
                reloj: &op.reloj,
                contenido: texto,
                aplicada,
                enviada: true,
                ahora_ms: ahora,
            };
            aplicador::guardar(&tx, guardada)?;
        }
        volver_a_comprobar(&tx, &mut reloj, ahora)?;
        confirmar(tx, &mut self.reloj, reloj)?;
        Ok(ilegibles)
    }

    /// Los movimientos cuyas versiones se contradicen, ordenados por tabla e `id`.
    pub fn conflictos(&self) -> Result<Vec<Conflicto>> {
        conflictos(&self.conn)
    }
}

/// Cada versión descartada se compara con la que quedó: la de menor reloj.
pub(crate) fn conflictos(conn: &Connection) -> Result<Vec<Conflicto>> {
    let mut consulta = conn.prepare_cached(
        "SELECT o.tabla, o.id_fila, o.contenido
         FROM movimiento_repetido r
         JOIN operacion o ON o.tabla = r.tabla AND o.id_fila = r.id AND o.aplicada = 1
         ORDER BY o.tabla, o.id_fila, o.reloj, o.op_id",
    )?;
    let mut filas = consulta.query([])?;
    let mut lista: Vec<Conflicto> = Vec::new();
    let mut quedo: Option<(String, String, Operacion)> = None;
    while let Some(fila) = filas.next()? {
        let tabla: String = fila.get(0)?;
        let id: String = fila.get(1)?;
        let Some(op) = operacion_de(&fila.get::<_, String>(2)?) else {
            continue;
        };
        match &quedo {
            Some((t, i, primera)) if *t == tabla && *i == id => {
                let repetido = lista.last().is_some_and(|c| c.tabla == tabla && c.id == id);
                if !repetido && hay_conflicto(&tabla, &primera.campos, &op.campos) {
                    lista.push(Conflicto { tabla, id });
                }
            }
            _ => quedo = Some((tabla, id, op)),
        }
    }
    Ok(lista)
}

/// La envoltura de una operación recibida. Si es `inaplicable` (una versión futura, o
/// campos con un número que no se puede leer), de `op` solo es seguro el `op_id`.
struct Recibida {
    op: Operacion,
    inaplicable: bool,
}

/// `None` si no se puede leer la envoltura. Las claves desconocidas se ignoran y, si una
/// se repite, vale la última.
fn leer(texto: &str) -> Option<Recibida> {
    // Los valores quedan sin interpretar: uno que desborda no vuelve ilegible el resto.
    let mut claves: BTreeMap<String, Box<RawValue>> = serde_json::from_str(texto).ok()?;
    let valor =
        |clave: &str| -> Option<Value> { serde_json::from_str(claves.get(clave)?.get()).ok() };
    let v = valor("v")?;
    let v = v.as_i64().map(i128::from).or(v.as_u64().map(i128::from))?;
    let futura = v > 1;
    let cadena = |v: Option<Value>| match v {
        Some(Value::String(s)) => Some(s),
        _ => None,
    };
    let op_id = cadena(valor("op_id"))?;
    let [equipo, reloj, tabla, id] =
        ["equipo", "reloj", "tabla", "id"].map(|clave| cadena(valor(clave)));
    let campos = claves.remove("campos");
    let es_objeto = campos.as_ref().is_some_and(|c| c.get().starts_with('{'));
    let completa = [&equipo, &reloj, &tabla, &id].iter().all(|c| c.is_some()) && es_objeto;
    if !futura && !completa {
        return None;
    }
    let campos: Option<Map<String, Value>> =
        campos.and_then(|c| serde_json::from_str(c.get()).ok());
    Some(Recibida {
        inaplicable: futura || campos.is_none(),
        op: Operacion {
            v: u32::try_from(v).unwrap_or(0),
            op_id,
            equipo: equipo.unwrap_or_default(),
            reloj: reloj.unwrap_or_default(),
            tabla: tabla.unwrap_or_default(),
            id: id.unwrap_or_default(),
            campos: campos.unwrap_or_default(),
        },
    })
}

/// El `op_id` de la envoltura de un texto, si se puede leer.
pub(crate) fn op_id_de(texto: &str) -> Option<String> {
    leer(texto).map(|r| r.op.op_id)
}

/// La operación de un texto guardado, leída como cuando se recibió.
pub(crate) fn operacion_de(texto: &str) -> Option<Operacion> {
    leer(texto).filter(|r| !r.inaplicable).map(|r| r.op)
}

/// Versión, contenido y, al final, reloj: solo lo que se aplica adelanta el propio.
fn intentar(tx: &Transaction, r: &Recibida, reloj: &mut Reloj, ahora: i64) -> Result<bool> {
    let op = &r.op;
    if r.inaplicable || op.v != 1 || !es_de(&op.reloj, &op.equipo) {
        return Ok(false);
    }
    let Some(tabla) = aplicador::tabla(&op.tabla) else {
        return Ok(false);
    };
    let Ok(valores) = aplicador::validar(tabla, &op.id, &op.campos) else {
        return Ok(false);
    };
    if !reloj.recibir(&op.reloj, ahora) {
        return Ok(false);
    }
    aplicador::aplicar(tx, tabla, op, valores)?;
    Ok(true)
}

/// Basta una pasada: aplicar una operación no habilita a otra con un reloj posterior.
pub(crate) fn volver_a_comprobar(tx: &Transaction, reloj: &mut Reloj, ahora: i64) -> Result<()> {
    let pendientes: Vec<String> = tx
        .prepare_cached("SELECT contenido FROM operacion WHERE aplicada = 0 ORDER BY op_id")?
        .query_map([], |f| f.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for recibida in pendientes.iter().filter_map(|texto| leer(texto)) {
        if intentar(tx, &recibida, reloj, ahora)? {
            tx.prepare_cached("UPDATE operacion SET aplicada = 1 WHERE op_id = ?1")?
                .execute([&recibida.op.op_id])?;
        }
    }
    Ok(())
}

/// Si repetir un movimiento que ya existe no agrega nada: es un doble envío. Con datos
/// distintos se guarda, y queda como conflicto.
fn es_repeticion(
    tx: &Transaction,
    tabla: &str,
    id: &str,
    campos: &Map<String, Value>,
) -> Result<bool> {
    let existe = format!("SELECT 1 FROM {tabla} WHERE id = ?1");
    if !tx.prepare_cached(&existe)?.exists([id])? {
        return Ok(false);
    }
    let quedo: Option<String> = tx
        .prepare_cached(
            "SELECT contenido FROM operacion
             WHERE tabla = ?1 AND id_fila = ?2 AND aplicada = 1 ORDER BY reloj, op_id LIMIT 1",
        )?
        .query_row([tabla, id], |f| f.get(0))
        .optional()?;
    Ok(match quedo.as_deref().and_then(operacion_de) {
        Some(op) => !hay_conflicto(tabla, &op.campos, campos),
        None => true,
    })
}

/// Convierte un cambio propio en operación. No pasa por el límite de 24 horas:
/// si la hora del equipo retrocede, lo que ella anota se aplica igual.
fn escribir(tx: &Transaction, equipo: &str, reloj: &mut Reloj, cambio: Cambio) -> Result<()> {
    let tabla = aplicador::tabla(cambio.tabla)
        .ok_or_else(|| Error::CambioInvalido(format!("tabla {}", cambio.tabla)))?;
    let campos: Map<String, Value> = cambio
        .campos
        .into_iter()
        .map(|(nombre, valor)| (nombre.to_owned(), valor))
        .collect();
    let valores = aplicador::validar(tabla, &cambio.id, &campos)
        .map_err(|campo| Error::CambioInvalido(format!("campo {}.{campo}", tabla.nombre)))?;
    if tabla.movimiento && es_repeticion(tx, tabla.nombre, &cambio.id, &campos)? {
        return Ok(());
    }
    if let Some(campo) = demasiado_largo(&campos) {
        return Err(Error::DatoLargo(campo));
    }
    let ahora = ahora_ms();
    let op = Operacion {
        v: 1,
        op_id: identificadores::nuevo(),
        equipo: equipo.to_owned(),
        reloj: reloj.siguiente(ahora),
        tabla: tabla.nombre.to_owned(),
        id: cambio.id,
        campos,
    };
    aplicador::aplicar(tx, tabla, &op, valores)?;
    let contenido = serde_json::to_string(&op)?;
    // Más grande no cabría cifrada en el tope del servidor y atascaría la cola.
    if contenido.len() > MAXIMO_OPERACION {
        return Err(Error::DatoLargo("operación"));
    }
    let guardada = Guardada {
        op_id: &op.op_id,
        tabla: &op.tabla,
        id_fila: &op.id,
        reloj: &op.reloj,
        contenido: &contenido,
        aplicada: true,
        enviada: false,
        ahora_ms: ahora,
    };
    aplicador::guardar(tx, guardada)
}

/// En bytes de UTF-8.
const MAXIMO_OPERACION: usize = 48_000;

/// El primer campo que se pasa de su largo. Solo se mira lo propio: lo recibido nunca se
/// rechaza ni se recorta por el largo.
fn demasiado_largo(campos: &Map<String, Value>) -> Option<&'static str> {
    LARGOS.iter().find_map(|&(campo, tope)| {
        let texto = campos.get(campo)?.as_str()?;
        texto.chars().nth(tope).is_some().then_some(campo)
    })
}

/// Guarda el reloj junto con los datos; en memoria solo avanza si la transacción quedó.
fn confirmar(tx: Transaction, actual: &mut Reloj, nuevo: Reloj) -> Result<()> {
    if nuevo.actual() != actual.actual() {
        tx.execute("UPDATE equipo SET ultimo_reloj = ?1", [nuevo.actual()])?;
    }
    tx.commit()?;
    *actual = nuevo;
    Ok(())
}

fn ahora_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
