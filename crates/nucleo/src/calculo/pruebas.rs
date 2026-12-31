use super::*;
use chrono::NaiveDate;

#[test]
fn redondeo_de_mitades_y_hacia_arriba() {
    assert_eq!(dividir_redondeando(5, 2), 3);
    assert_eq!(dividir_redondeando(-5, 2), -3);
    assert_eq!(dividir_redondeando(5, -2), -3);
    assert_eq!(dividir_redondeando(-5, -2), 3);
    assert_eq!(dividir_redondeando(7, 3), 2);
    assert_eq!(dividir_hacia_arriba(7, 3), 3);
    assert_eq!(dividir_hacia_arriba(-7, 3), -2);
    assert_eq!(dividir_hacia_arriba(7, -3), -2);
}

#[test]
fn lo_que_no_cabe_se_satura_sin_panico() {
    assert_eq!(dividir_redondeando(i128::MAX, 1), i64::MAX);
    assert_eq!(dividir_redondeando(i128::MIN, 1), i64::MIN);
    assert_eq!(dividir_redondeando(i128::MIN, -1), i64::MAX);
    assert_eq!(dividir_hacia_arriba(i128::MIN, -1), i64::MAX);
    assert_eq!(dividir_redondeando(i128::MAX, i128::MIN), -1);
    assert_eq!(dividir_redondeando(1, 0), 0);
    assert_eq!(dividir_hacia_arriba(1, 0), 0);

    let enorme = LineaPrecio {
        cantidad: i64::MAX,
        precio_unitario: i64::MAX,
        es_prenda_hecha: false,
    };
    assert_eq!(precio_total(&[enorme, enorme, enorme]), i64::MAX);
    assert_eq!(
        anticipo_sugerido(&[enorme, enorme, enorme], i64::MAX),
        i64::MAX
    );
    assert_eq!(
        precio_sugerido(i64::MAX, i64::MAX, i64::MAX, i64::MAX),
        i64::MAX
    );
    assert_eq!(marcas(Estado::Listo, i64::MAX, 0, i64::MIN).saldo, i64::MAX);

    let fecha = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let entrada = Entrada {
        id: "a".into(),
        fecha,
        cantidad: 1,
        costo: i64::MAX,
    };
    let dos = [
        entrada.clone(),
        Entrada {
            id: "b".into(),
            ..entrada
        },
    ];
    assert_eq!(costo_actual(&dos, 2, 2), i64::MAX);
    // La suma intermedia no cabe en 64 bits, pero el resultado sí.
    assert_eq!(costo_actual(&dos, 2, 1), i64::MAX);

    let datos = DatosGanancia {
        pedidos_entregados: i64::MAX,
        retenido_cancelados: i64::MAX,
        ventas: i64::MAX,
        costo_pedidos: 0,
        costo_ventas: 0,
        gastos: 0,
        mermas: 0,
        ajustes: 0,
    };
    assert_eq!(ganancia(&datos), i64::MAX);
}

#[test]
fn una_entrada_sin_cantidad_positiva_no_cuenta() {
    let fecha = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let entradas = [
        Entrada {
            id: "a".into(),
            fecha,
            cantidad: 0,
            costo: 500,
        },
        Entrada {
            id: "b".into(),
            fecha,
            cantidad: -1000,
            costo: 500,
        },
    ];
    assert_eq!(costo_actual(&entradas, 1000, 1000), 0);
}

#[test]
fn cada_estado_vuelve_de_su_clave() {
    let claves = [
        "presupuesto",
        "confirmado",
        "en_confeccion",
        "listo",
        "entregado",
        "cancelado",
    ];
    for clave in claves {
        assert_eq!(Estado::desde_clave(clave).map(Estado::clave), Some(clave));
    }
    assert_eq!(Estado::desde_clave("Listo"), None);
}
