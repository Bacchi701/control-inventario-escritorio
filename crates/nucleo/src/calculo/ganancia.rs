use super::{dividir_redondeando, saturar};

/// Sumas de un período, en pesos. Todas son positivas salvo `ajustes`, que lleva su signo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DatosGanancia {
    pub pedidos_entregados: i64,
    pub retenido_cancelados: i64,
    pub ventas: i64,
    pub costo_pedidos: i64,
    pub costo_ventas: i64,
    pub gastos: i64,
    pub mermas: i64,
    pub ajustes: i64,
}

pub fn ganancia(d: &DatosGanancia) -> i64 {
    let n = i128::from;
    saturar(
        n(d.pedidos_entregados) + n(d.retenido_cancelados) + n(d.ventas)
            - n(d.costo_pedidos)
            - n(d.costo_ventas)
            - n(d.gastos)
            - n(d.mermas)
            + n(d.ajustes),
    )
}

/// Ganancia de un pedido por hora de trabajo; `None` sin minutos anotados.
pub fn ganancia_por_hora(ganancia: i64, minutos: i64) -> Option<i64> {
    (minutos > 0).then(|| dividir_redondeando(i128::from(ganancia) * 60, minutos.into()))
}
