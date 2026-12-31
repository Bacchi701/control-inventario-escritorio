//! Clientas, con lo que tienen pendiente.

use std::collections::HashMap;

use rusqlite::{Connection, params_from_iter};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::carga::cargar;
use super::{ficha, para_buscar, para_ordenar};
use crate::calculo::{Estado, MarcaAnticipo};
use crate::error::Result;
use crate::taller::Taller;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Medida {
    pub nombre: String,
    pub valor: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Clienta {
    pub id: String,
    pub nombre: String,
    pub telefono: String,
    pub medidas: Vec<Medida>,
    pub notas: String,
    pub archivada: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClientaResumen {
    pub id: String,
    pub nombre: String,
    pub telefono: String,
    pub archivada: bool,
    /// De presupuesto a listo.
    pub pedidos_abiertos: i64,
    /// Lo que debe de pedidos aceptados y sin cancelar; negativo es a su favor.
    pub saldo: i64,
    /// Lo que falta de los anticipos de pedidos confirmados, en confección o listos.
    pub anticipo_pendiente: i64,
}

fn digitos(texto: &str) -> String {
    texto.chars().filter(char::is_ascii_digit).collect()
}

/// Por nombre, o por teléfono si se escribieron al menos tres dígitos y ninguna letra.
fn coincide(c: &Clienta, buscado: &str) -> bool {
    let numero = digitos(buscado);
    para_buscar(&c.nombre).contains(buscado)
        || (numero.len() >= 3
            && !buscado.chars().any(char::is_alphabetic)
            && digitos(&c.telefono).contains(&numero))
}

fn leer(conn: &Connection, id: Option<&str>) -> Result<Vec<Clienta>> {
    let filtro = if id.is_some() { "AND id = ?1" } else { "" };
    let mut consulta = conn.prepare(&format!(
        "SELECT id, nombre, telefono, medidas, notas, archivada FROM clienta
         WHERE creado_en IS NOT NULL {filtro}"
    ))?;
    let filas = consulta.query_map(params_from_iter(id), |f| {
        Ok(Clienta {
            id: f.get(0)?,
            nombre: f.get(1)?,
            telefono: f.get(2)?,
            // Unas medidas ilegibles se muestran vacías.
            medidas: serde_json::from_str(&f.get::<_, String>(3)?).unwrap_or_default(),
            notas: f.get(4)?,
            archivada: f.get(5)?,
        })
    })?;
    Ok(filas.collect::<rusqlite::Result<_>>()?)
}

impl Taller {
    pub(crate) fn fichas_de_clientas(&self) -> Result<HashMap<String, Clienta>> {
        let fichas = leer(&self.conn, None)?;
        Ok(fichas.into_iter().map(|c| (c.id.clone(), c)).collect())
    }

    /// Todas, también las archivadas, ordenadas por nombre. `buscar` mira el nombre y, si
    /// son números, el teléfono.
    pub fn clientas(&self, buscar: &str) -> Result<Vec<ClientaResumen>> {
        let buscado = para_buscar(buscar.trim());
        let mut lista: Vec<ClientaResumen> = leer(&self.conn, None)?
            .into_iter()
            .filter(|c| coincide(c, &buscado))
            .map(|c| ClientaResumen {
                id: c.id,
                nombre: c.nombre,
                telefono: c.telefono,
                archivada: c.archivada,
                pedidos_abiertos: 0,
                saldo: 0,
                anticipo_pendiente: 0,
            })
            .collect();
        lista.sort_by_cached_key(|c| (para_ordenar(&c.nombre), c.id.clone()));
        let indice: HashMap<String, usize> = lista
            .iter()
            .enumerate()
            .map(|(n, c)| (c.id.clone(), n))
            .collect();
        for p in cargar(&self.conn, "p.estado <> 'cancelado'", [])? {
            let Some(&n) = indice.get(&p.clienta_id) else {
                continue;
            };
            let clienta = &mut lista[n];
            if p.estado != Estado::Entregado {
                clienta.pedidos_abiertos += 1;
            }
            if p.estado == Estado::Presupuesto {
                continue;
            }
            let marcas = p.marcas();
            clienta.saldo = clienta.saldo.saturating_add(marcas.saldo);
            if p.estado != Estado::Entregado && marcas.anticipo == MarcaAnticipo::Pendiente {
                let falta = p.anticipo.saturating_sub(p.pagado());
                clienta.anticipo_pendiente = clienta.anticipo_pendiente.saturating_add(falta);
            }
        }
        Ok(lista)
    }

    pub fn clienta(&self, id: &str) -> Result<Option<Clienta>> {
        Ok(leer(&self.conn, Some(id))?.pop())
    }

    pub fn guardar_clienta(&mut self, c: &Clienta) -> Result<()> {
        self.registrar_con(|tx| {
            let campos = vec![
                ("nombre", json!(c.nombre)),
                ("telefono", json!(c.telefono)),
                ("medidas", json!(serde_json::to_string(&c.medidas)?)),
                ("notas", json!(c.notas)),
                ("archivada", json!(i64::from(c.archivada))),
            ];
            let cambio = ficha(tx, "clienta", &c.id, campos)?;
            Ok((cambio.into_iter().collect(), ()))
        })
    }
}
