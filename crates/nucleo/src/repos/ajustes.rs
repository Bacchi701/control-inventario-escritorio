//! La ficha única de ajustes.

use rusqlite::OptionalExtension;
use serde_json::json;

use super::{exigir, ficha};
use crate::error::Result;
use crate::taller::Taller;

#[derive(Debug, Clone, PartialEq)]
pub struct Ajustes {
    pub valor_hora: i64,
    /// En porcentaje.
    pub margen: i64,
    /// En porcentaje.
    pub anticipo_pct: i64,
    pub dias_aviso: i64,
}

impl Default for Ajustes {
    fn default() -> Self {
        Ajustes {
            valor_hora: 0,
            margen: 30,
            anticipo_pct: 50,
            dias_aviso: 3,
        }
    }
}

impl Taller {
    pub fn ajustes(&self) -> Result<Ajustes> {
        let guardados = self
            .conn
            .query_row(
                "SELECT valor_hora, margen, anticipo_pct, dias_aviso FROM ajustes
                 WHERE id = 'ajustes' AND creado_en IS NOT NULL",
                [],
                |f| {
                    Ok(Ajustes {
                        valor_hora: f.get(0)?,
                        margen: f.get(1)?,
                        anticipo_pct: f.get(2)?,
                        dias_aviso: f.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(guardados.unwrap_or_default())
    }

    pub fn guardar_ajustes(&mut self, a: &Ajustes) -> Result<()> {
        exigir(a.valor_hora >= 0, "valor de la hora")?;
        exigir(a.anticipo_pct >= 0, "anticipo")?;
        exigir(a.dias_aviso >= 0, "días de aviso")?;
        self.registrar_con(|tx| {
            let campos = vec![
                ("valor_hora", json!(a.valor_hora)),
                ("margen", json!(a.margen)),
                ("anticipo_pct", json!(a.anticipo_pct)),
                ("dias_aviso", json!(a.dias_aviso)),
            ];
            let cambio = ficha(tx, "ajustes", "ajustes", campos)?;
            Ok((cambio.into_iter().collect(), ()))
        })
    }
}
