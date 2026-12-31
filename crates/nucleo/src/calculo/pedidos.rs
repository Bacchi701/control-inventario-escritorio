use super::{dividir_hacia_arriba, dividir_redondeando, saturar};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Estado {
    Presupuesto,
    Confirmado,
    EnConfeccion,
    Listo,
    Entregado,
    Cancelado,
}

impl Estado {
    const TODOS: [Estado; 6] = [
        Estado::Presupuesto,
        Estado::Confirmado,
        Estado::EnConfeccion,
        Estado::Listo,
        Estado::Entregado,
        Estado::Cancelado,
    ];

    /// Texto con que se guarda y se sincroniza.
    pub fn clave(self) -> &'static str {
        match self {
            Estado::Presupuesto => "presupuesto",
            Estado::Confirmado => "confirmado",
            Estado::EnConfeccion => "en_confeccion",
            Estado::Listo => "listo",
            Estado::Entregado => "entregado",
            Estado::Cancelado => "cancelado",
        }
    }

    pub fn desde_clave(clave: &str) -> Option<Estado> {
        Estado::TODOS.into_iter().find(|e| e.clave() == clave)
    }
}

/// `cantidad` en unidades enteras; `precio_unitario` en pesos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineaPrecio {
    pub cantidad: i64,
    pub precio_unitario: i64,
    pub es_prenda_hecha: bool,
}

fn sumar<'a>(lineas: impl Iterator<Item = &'a LineaPrecio>) -> i128 {
    lineas.fold(0, |suma, l| {
        suma.saturating_add(i128::from(l.cantidad) * i128::from(l.precio_unitario))
    })
}

pub fn precio_total(lineas: &[LineaPrecio]) -> i64 {
    saturar(sumar(lineas.iter()))
}

/// Porcentaje de lo que hay que confeccionar, redondeado hacia arriba una sola vez.
pub fn anticipo_sugerido(lineas: &[LineaPrecio], porcentaje: i64) -> i64 {
    let por_confeccionar = sumar(lineas.iter().filter(|l| !l.es_prenda_hecha));
    dividir_hacia_arriba(por_confeccionar.saturating_mul(porcentaje.into()), 100)
}

/// (materiales + minutos × valor hora / 60) × (1 + margen %), con un solo redondeo.
pub fn precio_sugerido(costo_materiales: i64, minutos: i64, valor_hora: i64, margen: i64) -> i64 {
    let base = (i128::from(costo_materiales) * 60)
        .saturating_add(i128::from(minutos) * i128::from(valor_hora));
    dividir_redondeando(base.saturating_mul(100 + i128::from(margen)), 6000)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarcaAnticipo {
    NoCorresponde,
    Pendiente,
    Recibido,
}

/// `saldo` negativo es saldo a favor de la clienta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marcas {
    pub anticipo: MarcaAnticipo,
    pub pago_completo: bool,
    pub prenda_lista: bool,
    pub saldo: i64,
}

pub fn marcas(estado: Estado, total: i64, anticipo: i64, pagado: i64) -> Marcas {
    Marcas {
        anticipo: if anticipo <= 0 {
            MarcaAnticipo::NoCorresponde
        } else if pagado >= anticipo {
            MarcaAnticipo::Recibido
        } else {
            MarcaAnticipo::Pendiente
        },
        pago_completo: pagado >= total,
        prenda_lista: matches!(estado, Estado::Listo | Estado::Entregado),
        saldo: if estado == Estado::Cancelado {
            0
        } else {
            total.saturating_sub(pagado)
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirmacion {
    SinAnticipo,
    SinPagoCompleto,
    RegistrarConsumo,
    ConsumoSigueValido,
}

pub fn destinos_posibles(actual: Estado, solo_prendas_hechas: bool) -> Vec<Estado> {
    use Estado::*;
    // Un pedido solo de prendas ya hechas no pasa por confección.
    let intermedio = if solo_prendas_hechas {
        Listo
    } else {
        EnConfeccion
    };
    match actual {
        Presupuesto => vec![Confirmado, Cancelado],
        Confirmado => vec![Presupuesto, intermedio, Entregado, Cancelado],
        EnConfeccion => vec![Confirmado, Listo, Entregado, Cancelado],
        Listo => {
            let atras = if solo_prendas_hechas {
                Confirmado
            } else {
                EnConfeccion
            };
            vec![atras, Entregado, Cancelado]
        }
        Entregado => vec![Listo],
        Cancelado => vec![Confirmado],
    }
}

/// Lo que hay que preguntarle antes de pasar de `actual` a `destino`. Nunca impide el cambio.
pub fn confirmaciones(
    actual: Estado,
    destino: Estado,
    m: &Marcas,
    solo_prendas_hechas: bool,
    tiene_consumo: bool,
) -> Vec<Confirmacion> {
    use Estado::*;
    let mut lista = Vec::new();
    if actual == Confirmado && destino == EnConfeccion && m.anticipo == MarcaAnticipo::Pendiente {
        lista.push(Confirmacion::SinAnticipo);
    }
    if destino == Entregado && !m.pago_completo {
        lista.push(Confirmacion::SinPagoCompleto);
    }
    let avanza = (Confirmado..=Listo).contains(&actual) && destino > actual && destino <= Entregado;
    if avanza && !solo_prendas_hechas && !tiene_consumo {
        lista.push(Confirmacion::RegistrarConsumo);
    }
    if actual == Cancelado && destino == Confirmado && tiene_consumo {
        lista.push(Confirmacion::ConsumoSigueValido);
    }
    lista
}
