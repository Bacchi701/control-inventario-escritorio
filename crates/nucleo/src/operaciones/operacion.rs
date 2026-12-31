use std::collections::BTreeMap;

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};

/// Un cambio de una fila, tal como se guarda y viaja entre equipos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Operacion {
    pub v: u32,
    pub op_id: String,
    pub equipo: String,
    pub reloj: String,
    pub tabla: String,
    pub id: String,
    #[serde(serialize_with = "en_orden")]
    pub campos: Map<String, Value>,
}

/// El contrato exige las claves en orden alfabético, aunque otro crate
/// active `preserve_order` en `serde_json`.
fn en_orden<S: Serializer>(campos: &Map<String, Value>, s: S) -> Result<S::Ok, S::Error> {
    campos.iter().collect::<BTreeMap<_, _>>().serialize(s)
}

/// Lo que la app quiere escribir; `Taller` lo convierte en una `Operacion`.
#[derive(Debug, Clone, PartialEq)]
pub struct Cambio {
    pub tabla: &'static str,
    pub id: String,
    pub campos: Vec<(&'static str, Value)>,
}
