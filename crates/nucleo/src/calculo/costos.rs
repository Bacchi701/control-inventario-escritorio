use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;

use super::dividir_redondeando;

/// Entrada vigente de stock (inicial, compra o producción).
/// `cantidad` en milésimas, `costo` total en pesos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entrada {
    pub id: String,
    pub fecha: NaiveDate,
    pub cantidad: i64,
    pub costo: i64,
}

/// Costo en pesos de `cantidad` milésimas de un artículo, según las entradas
/// más recientes que cubren la existencia. Sin entradas es 0.
pub fn costo_actual(entradas: &[Entrada], existencia: i64, cantidad: i64) -> i64 {
    let mut recientes: Vec<&Entrada> = entradas.iter().filter(|e| e.cantidad > 0).collect();
    recientes.sort_by(|a, b| (b.fecha, &b.id).cmp(&(a.fecha, &a.id)));
    let Some(ultima) = recientes.first() else {
        return 0;
    };
    let pedida = i128::from(cantidad);
    if existencia <= 0 {
        return dividir_redondeando(i128::from(ultima.costo) * pedida, ultima.cantidad.into());
    }

    let mut falta = existencia;
    // Con 128 bits la suma no se recorta antes de volver a dividir.
    let mut valor = 0_i128;
    for entrada in &recientes {
        if falta == 0 {
            break;
        }
        let parte = falta.min(entrada.cantidad);
        let valor_parte = dividir_redondeando(
            i128::from(entrada.costo) * i128::from(parte),
            entrada.cantidad.into(),
        );
        valor = valor.saturating_add(valor_parte.into());
        falta -= parte;
    }
    let cubierto = existencia - falta;
    dividir_redondeando(valor.saturating_mul(pedida), cubierto.into())
}

/// Costos de los movimientos que una misma acción crea para un artículo: todos usan las
/// entradas y la existencia que había antes de la acción.
pub fn costos_fijados(entradas: &[Entrada], existencia: i64, cantidades: &[i64]) -> Vec<i64> {
    cantidades
        .iter()
        .map(|&c| costo_actual(entradas, existencia, c))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CantidadArticulo {
    pub articulo_id: String,
    pub cantidad: i64,
}

/// Entradas vigentes y existencia de un artículo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StockArticulo {
    pub entradas: Vec<Entrada>,
    pub existencia: i64,
}

/// Costo de los materiales previstos: primero se suma por artículo y después se costea
/// cada suma. Un artículo sin datos cuesta 0.
pub fn costo_materiales(
    lineas: &[CantidadArticulo],
    articulos: &HashMap<String, StockArticulo>,
) -> i64 {
    let mut sumas: BTreeMap<&str, i64> = BTreeMap::new();
    for linea in lineas {
        let suma = sumas.entry(&linea.articulo_id).or_default();
        *suma = suma.saturating_add(linea.cantidad);
    }
    sumas.iter().fold(0, |total, (articulo, &cantidad)| {
        articulos.get(*articulo).map_or(total, |stock| {
            total.saturating_add(costo_actual(&stock.entradas, stock.existencia, cantidad))
        })
    })
}

/// Costo de un `recuperado`, en proporción a lo consumido y sin pasar de lo que queda por
/// recuperar. Sin consumo no se usa: vale el costo actual.
pub fn costo_recuperado(
    costo_consumido: i64,
    cantidad_consumida: i64,
    cantidad: i64,
    ya_recuperado: i64,
) -> i64 {
    let proporcional = dividir_redondeando(
        i128::from(costo_consumido) * i128::from(cantidad),
        cantidad_consumida.into(),
    );
    proporcional.min(costo_consumido.saturating_sub(ya_recuperado).max(0))
}
