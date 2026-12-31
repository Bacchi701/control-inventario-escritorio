//! Cálculos puros: dinero en pesos y cantidades en milésimas, siempre `i64`.
//! Las reglas están en `contrato/FORMATO.md`. Lo que no cabe se satura.

mod costos;
mod ganancia;
mod pedidos;
mod redondeo;
mod revisar;

pub use costos::{
    CantidadArticulo, Entrada, StockArticulo, costo_actual, costo_materiales, costo_recuperado,
    costos_fijados,
};
pub use ganancia::{DatosGanancia, ganancia, ganancia_por_hora};
pub use pedidos::{
    Confirmacion, Estado, LineaPrecio, MarcaAnticipo, Marcas, anticipo_sugerido, confirmaciones,
    destinos_posibles, marcas, precio_sugerido, precio_total,
};
pub use redondeo::{dividir_hacia_arriba, dividir_redondeando};
pub use revisar::{
    ConsumoRevisar, ItemRevisar, MaterialRevisar, MotivoRevisar, hay_conflicto, motivos_revisar,
};

pub(crate) use redondeo::saturar;

#[cfg(test)]
mod pruebas;
