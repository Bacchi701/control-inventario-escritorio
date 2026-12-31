//! Los ocho casos de mezcla y las operaciones que no se pueden aplicar.

mod comun;

use comun::*;
use nucleo::{Conflicto, Operacion, Taller};
use serde_json::{Value, json};

/// Aplica en el orden dado y en el inverso, una por una; el resultado debe ser el mismo.
fn en_ambos_ordenes(ops: &[Operacion]) -> Taller {
    let mut directo = Taller::en_memoria().unwrap();
    for o in ops {
        directo.aplicar(std::slice::from_ref(o)).unwrap();
    }
    let mut inverso = Taller::en_memoria().unwrap();
    for o in ops.iter().rev() {
        inverso.aplicar(std::slice::from_ref(o)).unwrap();
    }
    assert_eq!(volcado(&mut directo), volcado(&mut inverso));
    directo
}

fn compra(cantidad: i64) -> Value {
    json!({"articulo_id": "a1", "tipo": "compra", "cantidad": cantidad, "costo": 5000,
           "fecha": "2026-01-10", "pedido_id": null, "pedido_item_id": null, "grupo_id": "g1",
           "nota": "", "creado_en": T})
}

#[test]
fn campos_distintos_de_una_clienta_en_dos_equipos_se_conservan() {
    let mut t = en_ambos_ordenes(&[
        op(
            "o1",
            EQUIPO_A,
            0,
            "clienta",
            "c1",
            json!({"nombre": "Ana", "telefono": "1", "creado_en": T}),
        ),
        op(
            "o2",
            EQUIPO_A,
            10,
            "clienta",
            "c1",
            json!({"telefono": "222"}),
        ),
        op(
            "o3",
            EQUIPO_B,
            5,
            "clienta",
            "c1",
            json!({"notas": "alérgica a la lana"}),
        ),
    ]);
    assert_eq!(
        filas(
            &mut t,
            "SELECT nombre, telefono, notas, medidas, archivada, creado_en FROM clienta"
        ),
        [format!(
            "nombre=Ana|telefono=222|notas=alérgica a la lana|medidas=|archivada=0|creado_en={T}"
        )]
    );
}

#[test]
fn en_el_mismo_campo_gana_el_reloj_mayor() {
    let mut t = en_ambos_ordenes(&[
        op(
            "o1",
            EQUIPO_A,
            20,
            "clienta",
            "c1",
            json!({"telefono": "nuevo"}),
        ),
        op(
            "o2",
            EQUIPO_B,
            10,
            "clienta",
            "c1",
            json!({"telefono": "viejo"}),
        ),
    ]);
    assert_eq!(
        filas(&mut t, "SELECT telefono FROM clienta"),
        ["telefono=nuevo"]
    );
    assert_eq!(
        filas(&mut t, "SELECT campo, reloj FROM campo_version"),
        [format!(
            "campo=telefono|reloj={}",
            reloj(T + 20_000, EQUIPO_A)
        )]
    );
}

#[test]
fn una_actualizacion_que_llega_antes_que_la_creacion_no_se_pierde() {
    let mut t = en_ambos_ordenes(&[
        op(
            "o2",
            EQUIPO_B,
            30,
            "clienta",
            "c1",
            json!({"telefono": "333"}),
        ),
        op(
            "o1",
            EQUIPO_A,
            0,
            "clienta",
            "c1",
            json!({"nombre": "Ana", "telefono": "", "creado_en": T}),
        ),
    ]);
    assert_eq!(
        filas(&mut t, "SELECT nombre, telefono, creado_en FROM clienta"),
        [format!("nombre=Ana|telefono=333|creado_en={T}")]
    );
}

#[test]
fn una_ficha_incompleta_toma_los_valores_por_defecto() {
    let mut t = en_ambos_ordenes(&[
        op(
            "o1",
            EQUIPO_A,
            0,
            "ajustes",
            "ajustes",
            json!({"valor_hora": 4000}),
        ),
        op("o2", EQUIPO_A, 1, "pedido", "p1", json!({"notas": "x"})),
    ]);
    assert_eq!(
        filas(&mut t, "SELECT * FROM ajustes"),
        ["id=ajustes|valor_hora=4000|margen=30|anticipo_pct=50|dias_aviso=3|creado_en=null"]
    );
    assert_eq!(
        filas(&mut t, "SELECT * FROM pedido"),
        [
            "id=p1|clienta_id=|estado=|anticipo=0|entrega_prometida=null|fecha_cierre=null|notas=x|ciclo=0|conserva_consumo=0|creado_en=null"
        ]
    );
}

#[test]
fn un_movimiento_repetido_queda_con_el_reloj_menor_y_marca_conflicto() {
    let mut t = en_ambos_ordenes(&[
        op("o1", EQUIPO_A, 10, "mov_stock", "m1", compra(2000)),
        op("o2", EQUIPO_B, 5, "mov_stock", "m1", compra(3000)),
    ]);
    assert_eq!(
        filas(&mut t, "SELECT id, cantidad FROM mov_stock"),
        ["id=m1|cantidad=3000"]
    );
    assert_eq!(
        t.conflictos().unwrap(),
        [Conflicto {
            tabla: "mov_stock".into(),
            id: "m1".into()
        }]
    );
    assert!(filas(&mut t, "SELECT * FROM campo_version").is_empty());
}

#[test]
fn un_movimiento_repetido_igual_no_es_conflicto() {
    let mut t = en_ambos_ordenes(&[
        op("o1", EQUIPO_A, 10, "mov_stock", "m1", compra(2000)),
        op("o2", EQUIPO_B, 5, "mov_stock", "m1", compra(2000)),
    ]);
    assert_eq!(
        filas(&mut t, "SELECT cantidad FROM mov_stock"),
        ["cantidad=2000"]
    );
    assert!(t.conflictos().unwrap().is_empty());
}

#[test]
fn el_mismo_consumo_en_dos_equipos_solo_es_conflicto_si_cambia_lo_decidido() {
    let consumo = |cantidad: i64, costo: i64, creado_en: i64| {
        let mut campos = compra(cantidad);
        campos["tipo"] = json!("consumo");
        campos["costo"] = json!(costo);
        campos["creado_en"] = json!(creado_en);
        campos
    };
    let igual = en_ambos_ordenes(&[
        op(
            "o1",
            EQUIPO_A,
            10,
            "mov_stock",
            "m1",
            consumo(-1000, 1667, 1),
        ),
        op(
            "o2",
            EQUIPO_B,
            5,
            "mov_stock",
            "m1",
            consumo(-1000, 1714, 2),
        ),
    ]);
    assert!(igual.conflictos().unwrap().is_empty());

    let distinto = en_ambos_ordenes(&[
        op(
            "o1",
            EQUIPO_A,
            10,
            "mov_stock",
            "m1",
            consumo(-1000, 1667, 1),
        ),
        op(
            "o2",
            EQUIPO_B,
            5,
            "mov_stock",
            "m1",
            consumo(-1500, 1667, 1),
        ),
    ]);
    assert_eq!(distinto.conflictos().unwrap().len(), 1);
}

#[test]
fn una_anulacion_que_llega_antes_vale_igual() {
    let mut t = en_ambos_ordenes(&[
        op(
            "o1",
            EQUIPO_B,
            9,
            "anulacion",
            "x1",
            json!({"tabla": "mov_stock", "movimiento_id": "m1", "creado_en": T}),
        ),
        op("o2", EQUIPO_A, 1, "mov_stock", "m1", compra(2000)),
        op("o3", EQUIPO_A, 2, "mov_stock", "m2", compra(700)),
        op(
            "o4",
            EQUIPO_A,
            3,
            "mov_dinero",
            "m1",
            json!({"tipo": "compra", "importe": 5000, "fecha": "2026-01-10", "pedido_id": null,
                   "grupo_id": "g1", "nota": "", "creado_en": T}),
        ),
    ]);
    assert_eq!(filas(&mut t, "SELECT id FROM stock_vigente"), ["id=m2"]);
    // La anulación apunta a `mov_stock`: el movimiento de dinero con el mismo id sigue vigente.
    assert_eq!(
        filas(&mut t, "SELECT id, importe FROM dinero_vigente"),
        ["id=m1|importe=5000"]
    );
}

#[test]
fn un_op_id_repetido_no_hace_nada() {
    let mut t = Taller::en_memoria().unwrap();
    let primera = op("o1", EQUIPO_A, 0, "clienta", "c1", json!({"nombre": "Ana"}));
    let repetida = op(
        "o1",
        EQUIPO_A,
        50,
        "clienta",
        "c1",
        json!({"nombre": "Otra"}),
    );
    t.aplicar(std::slice::from_ref(&primera)).unwrap();
    let antes = volcado(&mut t);
    t.aplicar(&[primera, repetida]).unwrap();
    assert_eq!(volcado(&mut t), antes);
    assert_eq!(
        filas(&mut t, "SELECT count(*) AS n FROM operacion"),
        ["n=1"]
    );
}

/// La operación queda guardada sin aplicar y ninguna tabla cambia.
fn no_se_aplica(o: Operacion) {
    let mut t = Taller::en_memoria().unwrap();
    t.aplicar(std::slice::from_ref(&o)).unwrap();
    assert!(volcado(&mut t).is_empty(), "se aplicó {o:?}");
    assert_eq!(
        filas(&mut t, "SELECT op_id, aplicada FROM operacion"),
        [format!("op_id={}|aplicada=0", o.op_id)]
    );
}

#[test]
fn una_version_mas_nueva_se_guarda_sin_aplicar() {
    let mut o = op("o1", EQUIPO_A, 0, "clienta", "c1", json!({"nombre": "Ana"}));
    o.v = 2;
    no_se_aplica(o);
}

#[test]
fn una_tabla_o_un_campo_desconocido_dejan_la_operacion_entera_sin_aplicar() {
    no_se_aplica(op(
        "o1",
        EQUIPO_A,
        0,
        "clienta",
        "c1",
        json!({"nombre": "Ana", "apodo": "Anita"}),
    ));
    no_se_aplica(op(
        "o2",
        EQUIPO_A,
        0,
        "proveedor",
        "p1",
        json!({"nombre": "Telas"}),
    ));
    no_se_aplica(op("o3", EQUIPO_A, 0, "operacion", "p1", json!({})));
    no_se_aplica(op("o4", EQUIPO_A, 0, "clienta", "c1", json!({"id": "c2"})));
    no_se_aplica(op(
        "o5",
        EQUIPO_A,
        0,
        "clienta; DROP TABLE clienta",
        "c1",
        json!({}),
    ));
    no_se_aplica(op(
        "o6",
        EQUIPO_A,
        0,
        "clienta",
        "c1",
        json!({"nombre = 'x' --": "Ana"}),
    ));
}

#[test]
fn un_tipo_equivocado_deja_la_operacion_sin_aplicar() {
    for (i, (tabla, campos)) in [
        ("clienta", json!({"nombre": 5})),
        ("clienta", json!({"nombre": null})),
        ("clienta", json!({"archivada": true})),
        ("clienta", json!({"archivada": 2})),
        ("clienta", json!({"creado_en": "ayer"})),
        ("articulo", json!({"minimo": 1.5})),
        ("articulo", json!({"minimo": 18446744073709551615_u64})),
        ("pedido", json!({"fecha_cierre": 3})),
        ("mov_stock", json!({"creado_en": null})),
        ("clienta", json!({"medidas": []})),
    ]
    .into_iter()
    .enumerate()
    {
        no_se_aplica(op(&format!("o{i}"), EQUIPO_A, 0, tabla, "x", campos));
    }
}

#[test]
fn los_campos_que_admiten_nulo_se_pueden_borrar() {
    let mut t = en_ambos_ordenes(&[
        op(
            "o1",
            EQUIPO_A,
            0,
            "pedido",
            "p1",
            json!({"fecha_cierre": "2026-01-10"}),
        ),
        op(
            "o2",
            EQUIPO_A,
            1,
            "pedido",
            "p1",
            json!({"fecha_cierre": null}),
        ),
    ]);
    assert_eq!(
        filas(&mut t, "SELECT fecha_cierre FROM pedido"),
        ["fecha_cierre=null"]
    );
}

#[test]
fn un_reloj_demasiado_adelantado_o_mal_formado_no_se_aplica() {
    let ahora = chrono::Utc::now().timestamp_millis();
    let mut adelantada = op("o1", EQUIPO_B, 0, "clienta", "c1", json!({"nombre": "Ana"}));
    adelantada.reloj = reloj(ahora + 25 * 3_600_000, EQUIPO_B);
    no_se_aplica(adelantada.clone());
    let mut mala = adelantada;
    mala.reloj = "ayer".into();
    no_se_aplica(mala);
}

#[test]
fn la_operacion_se_guarda_con_los_campos_ordenados_y_sin_espacios() {
    let mut t = Taller::en_memoria().unwrap();
    let o = op(
        "o1",
        EQUIPO_A,
        0,
        "clienta",
        "c1",
        json!({"telefono": "", "nombre": "Ana María", "creado_en": T}),
    );
    t.aplicar(std::slice::from_ref(&o)).unwrap();
    let esperado = format!(
        r#"{{"v":1,"op_id":"o1","equipo":"{EQUIPO_A}","reloj":"{}","tabla":"clienta","id":"c1","campos":{{"creado_en":{T},"nombre":"Ana María","telefono":""}}}}"#,
        o.reloj
    );
    assert_eq!(
        filas(
            &mut t,
            "SELECT contenido, tabla, id_fila, aplicada, enviada FROM operacion"
        ),
        [format!(
            "contenido={esperado}|tabla=clienta|id_fila=c1|aplicada=1|enviada=1"
        )]
    );
    assert_eq!(serde_json::from_str::<Operacion>(&esperado).unwrap(), o);
}
