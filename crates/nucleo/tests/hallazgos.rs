//! Escenarios de la revisión de la mezcla (FORMATO.md §5 y §6).

mod comun;

use comun::*;
use nucleo::{Cambio, Error, Operacion, Taller};
use serde_json::{Value, json};

const HORA: i64 = 3_600_000;

fn texto(o: &Operacion) -> String {
    serde_json::to_string(o).unwrap()
}

fn mov_stock(cantidad: i64) -> Value {
    json!({"articulo_id": "a1", "tipo": "compra", "cantidad": cantidad, "costo": 5000,
           "fecha": "2026-01-10", "pedido_id": null, "pedido_item_id": null, "grupo_id": "g1",
           "nota": "", "creado_en": T})
}

fn ultimo_reloj(t: &mut Taller) -> Vec<String> {
    filas(t, "SELECT ultimo_reloj AS r FROM equipo")
}

fn sin_aplicar(t: &mut Taller) -> Vec<String> {
    filas(
        t,
        "SELECT op_id FROM operacion WHERE aplicada = 0 ORDER BY op_id",
    )
}

/// Llega 25 horas adelantada respecto de la hora `T`.
fn adelantada() -> Operacion {
    let mut o = op("o1", EQUIPO_B, 0, "clienta", "c1", json!({"nombre": "Ana"}));
    o.reloj = reloj(T + 25 * HORA, EQUIPO_B);
    o
}

#[test]
fn lo_no_aplicado_se_vuelve_a_comprobar_despues_de_recibir() {
    let mut t = Taller::en_memoria().unwrap();
    t.recibir_en(&[texto(&adelantada())], T).unwrap();
    assert_eq!(sin_aplicar(&mut t), ["op_id=o1"]);
    t.recibir_en(&[] as &[String], T + 2 * HORA).unwrap();
    assert!(sin_aplicar(&mut t).is_empty());
    assert_eq!(filas(&mut t, "SELECT nombre FROM clienta"), ["nombre=Ana"]);
    assert_eq!(ultimo_reloj(&mut t), [format!("r={}", adelantada().reloj)]);
}

#[test]
fn lo_no_aplicado_se_vuelve_a_comprobar_al_abrir() {
    let carpeta = tempfile::tempdir().unwrap();
    let ruta = carpeta.path().join("taller.db");
    let mut t = Taller::abrir(&ruta).unwrap();
    // Con la hora de entonces estaba adelantada; la de ahora ya la permite.
    t.recibir_en(&[texto(&adelantada())], T).unwrap();
    drop(t);
    let mut t = Taller::abrir(&ruta).unwrap();
    assert_eq!(filas(&mut t, "SELECT nombre FROM clienta"), ["nombre=Ana"]);
}

fn se_guarda_sin_aplicar(o: Operacion) {
    let mut t = Taller::en_memoria().unwrap();
    t.aplicar(std::slice::from_ref(&o)).unwrap();
    assert!(volcado(&mut t).is_empty(), "se aplicó {o:?}");
    assert_eq!(sin_aplicar(&mut t), [format!("op_id={}", o.op_id)]);
    assert_eq!(ultimo_reloj(&mut t), ["r=null"], "{o:?}");
}

#[test]
fn los_valores_fuera_del_contrato_no_se_aplican() {
    let dinero = json!({"tipo": "gasto", "importe": 0, "fecha": "2026-01-10", "pedido_id": null,
                        "grupo_id": "g1", "nota": "", "creado_en": T});
    se_guarda_sin_aplicar(op("o1", EQUIPO_A, 0, "mov_dinero", "d1", dinero));
    for (campo, valor) in [
        ("tipo", json!("regalo")),
        ("costo", json!(-5)),
        ("fecha", json!("2026-02-30")),
        ("fecha", json!("2026-1-5")),
    ] {
        let mut campos = mov_stock(1000);
        campos[campo] = valor;
        se_guarda_sin_aplicar(op("o1", EQUIPO_A, 0, "mov_stock", "m1", campos));
    }
    for (tabla, campos) in [
        ("pedido", json!({"estado": "xyz"})),
        ("pedido", json!({"entrega_prometida": "mañana"})),
        ("articulo", json!({"tipo": "otro"})),
        ("articulo", json!({"unidad": "litro"})),
        (
            "anulacion",
            json!({"tabla": "clienta", "movimiento_id": "m1", "creado_en": T}),
        ),
    ] {
        se_guarda_sin_aplicar(op("o1", EQUIPO_A, 0, tabla, "x", campos));
    }
    let mut t = Taller::en_memoria().unwrap();
    let cambio = Cambio {
        tabla: "pedido",
        id: "p1".into(),
        campos: vec![("estado", json!("xyz"))],
    };
    assert!(matches!(
        t.registrar(vec![cambio]),
        Err(Error::CambioInvalido(_))
    ));
}

#[test]
fn un_movimiento_sin_una_columna_no_se_aplica() {
    for columna in ["nota", "articulo_id", "pedido_id"] {
        let mut campos = mov_stock(1000);
        campos.as_object_mut().unwrap().remove(columna);
        se_guarda_sin_aplicar(op("o1", EQUIPO_A, 0, "mov_stock", "m1", campos));
    }
    let mut t = Taller::en_memoria().unwrap();
    let cambio = Cambio {
        tabla: "mov_stock",
        id: "m1".into(),
        campos: vec![("tipo", json!("compra")), ("creado_en", json!(T))],
    };
    assert!(matches!(
        t.registrar(vec![cambio]),
        Err(Error::CambioInvalido(_))
    ));
}

#[test]
fn lo_que_no_se_aplica_no_adelanta_el_reloj() {
    let nueva = |v: u32, campos: Value| {
        let mut o = op("o1", EQUIPO_A, 0, "clienta", "c1", campos);
        o.v = v;
        o
    };
    se_guarda_sin_aplicar(nueva(2, json!({"nombre": "Ana"})));
    se_guarda_sin_aplicar(nueva(0, json!({"nombre": "Ana"})));
    se_guarda_sin_aplicar(nueva(1, json!({"apodo": "Anita"})));
    let mut otro = nueva(1, json!({"nombre": "Ana"}));
    otro.equipo = EQUIPO_C.into();
    se_guarda_sin_aplicar(otro);
}

#[test]
fn registrar_otra_version_de_un_movimiento_marca_conflicto() {
    let cambio = |cantidad: i64| Cambio {
        tabla: "mov_stock",
        id: "m1".into(),
        campos: vec![
            ("articulo_id", json!("a1")),
            ("tipo", json!("compra")),
            ("cantidad", json!(cantidad)),
            ("costo", json!(5000)),
            ("fecha", json!("2026-01-10")),
            ("pedido_id", json!(null)),
            ("pedido_item_id", json!(null)),
            ("grupo_id", json!("g1")),
            ("nota", json!("")),
            ("creado_en", json!(cantidad)),
        ],
    };
    let mut t = Taller::en_memoria().unwrap();
    t.registrar(vec![cambio(2000)]).unwrap();
    t.registrar(vec![cambio(2000)]).unwrap();
    assert!(t.conflictos().unwrap().is_empty());
    assert_eq!(
        filas(&mut t, "SELECT count(*) AS n FROM operacion"),
        ["n=1"]
    );
    t.registrar(vec![cambio(3000)]).unwrap();
    assert_eq!(t.conflictos().unwrap().len(), 1);
    assert_eq!(
        filas(&mut t, "SELECT cantidad FROM mov_stock"),
        ["cantidad=2000"]
    );
}

#[test]
fn ajustes_solo_admite_su_fila() {
    se_guarda_sin_aplicar(op(
        "o1",
        EQUIPO_A,
        0,
        "ajustes",
        "77000000-0000-7000-8000-000000000001",
        json!({"margen": 10}),
    ));
}

#[test]
fn con_el_mismo_reloj_gana_el_mayor_op_id() {
    let de = |op_id: &str, nombre: &str| {
        op(
            op_id,
            EQUIPO_A,
            0,
            "clienta",
            "c1",
            json!({"nombre": nombre}),
        )
    };
    for orden in [
        [de("o1", "menor"), de("o2", "mayor")],
        [de("o2", "mayor"), de("o1", "menor")],
    ] {
        let mut t = Taller::en_memoria().unwrap();
        t.aplicar(&orden).unwrap();
        assert_eq!(
            filas(&mut t, "SELECT nombre FROM clienta"),
            ["nombre=mayor"]
        );
    }
}

#[test]
fn un_texto_sin_envoltura_se_informa_y_lo_demas_se_procesa() {
    let mut t = Taller::en_memoria().unwrap();
    let buena = texto(&op(
        "o1",
        EQUIPO_A,
        0,
        "clienta",
        "c1",
        json!({"nombre": "Ana"}),
    ));
    // De una versión futura basta con `v` y `op_id`, y se guarda tal como llegó.
    let futura = r#"{"v":2,"op_id":"o2","algo":1.50}"#.to_string();
    let textos = [
        "no es json".to_string(),
        buena,
        r#"{"v":1,"op_id":"o3"}"#.to_string(),
        futura.clone(),
        r#"{"op_id":"o4"}"#.to_string(),
    ];
    assert_eq!(t.recibir(&textos).unwrap(), [0, 2, 4]);
    assert_eq!(filas(&mut t, "SELECT nombre FROM clienta"), ["nombre=Ana"]);
    assert_eq!(
        filas(&mut t, "SELECT contenido FROM operacion WHERE aplicada = 0"),
        [format!("contenido={futura}")]
    );
}

#[test]
fn las_clientas_se_buscan_tambien_por_telefono() {
    let mut t = nucleo::Taller::en_memoria().unwrap();
    for (id, nombre, telefono) in [
        ("a", "Ana", "+56 9 8765-4321"),
        ("b", "Berta", "22 333 4444"),
        ("c", "Casa 987", ""),
    ] {
        t.guardar_clienta(&nucleo::repos::Clienta {
            id: id.into(),
            nombre: nombre.into(),
            telefono: telefono.into(),
            ..Default::default()
        })
        .unwrap();
    }
    let buscar = |texto: &str| -> Vec<String> {
        t.clientas(texto)
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect()
    };
    assert_eq!(buscar("98765"), ["a"]);
    assert_eq!(buscar("8765 43"), ["a"]);
    assert_eq!(buscar("987"), ["a", "c"]);
    // Con letras es un nombre; con menos de tres dígitos coincidiría casi todo.
    assert_eq!(buscar("ana 987"), Vec::<String>::new());
    assert_eq!(buscar("33"), Vec::<String>::new());
    assert_eq!(buscar(""), ["a", "b", "c"]);
}

#[test]
fn las_copias_locales_incluyen_las_de_antes_de_recuperar() {
    let carpeta = tempfile::tempdir().unwrap();
    for nombre in [
        "taller-2026-12-01.db",
        "taller-2026-12-02.db",
        "antes-de-importar-2026-12-10-150000000.db",
        "antes-de-importar-2026-12-10-150000000.db-wal",
        "antes-de-importar-roto.db",
        "otra.db",
    ] {
        std::fs::write(carpeta.path().join(nombre), "x").unwrap();
    }
    let lista = nucleo::respaldo::copias_locales(carpeta.path());
    let vistas: Vec<(String, bool)> = lista
        .iter()
        .map(|c| {
            let nombre = c.ruta.file_name().unwrap().to_string_lossy().into_owned();
            (nombre, c.antes_de_importar)
        })
        .collect();
    assert_eq!(
        vistas,
        [
            (
                "antes-de-importar-2026-12-10-150000000.db".to_string(),
                true
            ),
            ("taller-2026-12-02.db".to_string(), false),
            ("taller-2026-12-01.db".to_string(), false),
        ]
    );
    assert_eq!(lista[1].cuando.date().to_string(), "2026-12-02");
}
