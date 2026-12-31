//! Cuándo un pedido está en "Revisar" y cuándo dos versiones de un movimiento se contradicen.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::Estado;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MotivoRevisar {
    /// Hay algo descontado y el estado dice que no debería.
    ConsumoSobra,
    /// El estado dice que ya se trabajó y falta anotar el material usado.
    FaltaConsumo,
    Conflicto,
    ConsumoDeQuitado,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemRevisar {
    pub id: String,
    pub prenda_id: Option<String>,
    pub quitado: bool,
}

/// Una fila de `pedido_material`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialRevisar {
    pub item_id: String,
    pub articulo_id: String,
    pub aporta_clienta: bool,
    pub quitado: bool,
}

/// Un `consumo` vigente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumoRevisar {
    pub item_id: String,
    pub articulo_id: String,
}

/// `conflicto`: algún movimiento vigente del pedido llegó con datos distintos.
pub fn motivos_revisar(
    estado: Estado,
    conserva_consumo: bool,
    items: &[ItemRevisar],
    materiales: &[MaterialRevisar],
    consumos: &[ConsumoRevisar],
    conflicto: bool,
) -> Vec<MotivoRevisar> {
    use Estado::*;
    let por_id: HashMap<&str, &ItemRevisar> = items.iter().map(|i| (i.id.as_str(), i)).collect();
    // El de una prenda ya hecha descuenta el artículo del propio ítem; los demás son de material.
    let hay_material_consumido = consumos.iter().any(|c| {
        por_id
            .get(c.item_id.as_str())
            .and_then(|i| i.prenda_id.as_deref())
            != Some(c.articulo_id.as_str())
    });

    let mut motivos = Vec::new();
    if matches!(estado, Presupuesto | Confirmado | Cancelado)
        && !consumos.is_empty()
        && !conserva_consumo
    {
        motivos.push(MotivoRevisar::ConsumoSobra);
    }
    if matches!(estado, EnConfeccion | Listo | Entregado)
        && !hay_material_consumido
        && materiales.iter().any(|m| !m.quitado && !m.aporta_clienta)
    {
        motivos.push(MotivoRevisar::FaltaConsumo);
    }
    if conflicto {
        motivos.push(MotivoRevisar::Conflicto);
    }
    let de_quitado = consumos.iter().any(|c| {
        let mut filas = materiales
            .iter()
            .filter(|m| m.item_id == c.item_id && m.articulo_id == c.articulo_id)
            .peekable();
        por_id.get(c.item_id.as_str()).is_some_and(|i| i.quitado)
            || (filas.peek().is_some() && filas.all(|m| m.quitado))
    });
    if de_quitado {
        motivos.push(MotivoRevisar::ConsumoDeQuitado);
    }
    motivos
}

/// Si la versión descartada de un movimiento contradice a la que quedó (`primero`).
/// Solo cuenta lo que ella decidió, no la hora, el grupo ni los costos calculados.
pub fn hay_conflicto(
    tabla: &str,
    primero: &Map<String, Value>,
    segundo: &Map<String, Value>,
) -> bool {
    let columnas: &[&str] = match tabla {
        "mov_stock" => &[
            "articulo_id",
            "tipo",
            "cantidad",
            "pedido_id",
            "pedido_item_id",
        ],
        "mov_dinero" => &["tipo", "importe", "pedido_id"],
        // Dos anulaciones del mismo movimiento dicen lo mismo.
        _ => return false,
    };
    // En estos dos tipos el costo lo escribe ella; en los demás lo calcula la app.
    let costo_anotado = tabla == "mov_stock"
        && matches!(
            primero.get("tipo").and_then(Value::as_str),
            Some("inicial" | "compra")
        );
    let distinto = |columna: &&str| primero.get(*columna) != segundo.get(*columna);
    columnas.iter().any(distinto) || (costo_anotado && distinto(&"costo"))
}
