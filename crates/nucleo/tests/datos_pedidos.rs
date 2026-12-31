//! Escenarios de la segunda revisión: consumo, estados, correcciones y edición.

#[path = "comun/taller.rs"]
mod ayudas;

use ayudas::*;
use nucleo::calculo::Estado;
use nucleo::repos::*;
use nucleo::{Cambio, Error, Operacion, Taller, identificadores};
use serde_json::{Value, json};

/// 3 m de tela a $9.000 y un pedido confirmado que usa 2 m.
fn confirmado() -> (Taller, String, String) {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    comprar(&mut t, &tela, 3_000, 9_000, "2026-03-01");
    let ana = clienta(&mut t, "Ana");
    let p = borrador(
        &ana,
        vec![item("Vestido", 30_000, vec![material_de(&tela, 2_000)])],
    );
    t.guardar_pedido(&p).unwrap();
    pasar(&mut t, &p.id, Estado::Confirmado, "2026-03-02");
    (t, tela, p.id)
}

/// `hay` blusas que costaron $5.000 cada una y un pedido de `piden`, en `listo`.
fn de_blusas(hay: i64, piden: i64) -> (Taller, String, String) {
    let mut t = taller();
    let blusa = prenda(&mut t, "Blusa");
    t.cargar_inicial(&id(), &blusa, hay * 1_000, hay * 5_000, dia("2026-03-01"))
        .unwrap();
    let eva = clienta(&mut t, "Eva");
    let mut linea = item("Blusa", 12_000, vec![]);
    linea.prenda_id = Some(blusa.clone());
    linea.cantidad = piden;
    let p = borrador(&eva, vec![linea]);
    t.guardar_pedido(&p).unwrap();
    pasar(&mut t, &p.id, Estado::Confirmado, "2026-03-02");
    pasar(&mut t, &p.id, Estado::Listo, "2026-03-03");
    (t, blusa, p.id)
}

fn cancelar_y_reactivar(t: &mut Taller, p: &str, conserva: bool) {
    t.cambiar_estado(p, Estado::Cancelado, &[], true, dia("2026-03-04"))
        .unwrap();
    t.cambiar_estado(p, Estado::Confirmado, &[], conserva, dia("2026-03-05"))
        .unwrap();
}

#[test]
fn el_ciclo_ya_usado_no_tapa_el_consumo_nuevo() {
    let (mut t, tela, p) = confirmado();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
    cancelar_y_reactivar(&mut t, &p, true);
    pasar(&mut t, &p, Estado::Presupuesto, "2026-03-06");
    pasar(&mut t, &p, Estado::Confirmado, "2026-03-07");
    let mut editable = detalle(&t, &p).editable();
    editable.items[0].materiales[0].cantidad = 2_500;
    t.guardar_pedido(&editable).unwrap();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-08");
    assert_eq!(existencia(&t, &tela), 500);
    assert_eq!(detalle(&t, &p).costo_materiales, 7_500);
    assert!(detalle(&t, &p).motivos.is_empty());
}

#[test]
fn un_ciclo_que_retrocede_al_unir_equipos_no_deja_sin_descontar() {
    let (mut t, tela, p) = confirmado();
    for _ in 0..2 {
        confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
        pasar(&mut t, &p, Estado::Confirmado, "2026-03-04");
    }
    // El otro equipo solo volvió una vez y escribió después.
    t.registrar(vec![Cambio {
        tabla: "pedido",
        id: p.clone(),
        campos: vec![("ciclo", json!(1))],
    }])
    .unwrap();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-05");
    assert_eq!(existencia(&t, &tela), 1_000);
}

#[test]
fn al_entregar_se_descuentan_las_prendas_que_faltan() {
    let (mut t, blusa, p) = de_blusas(5, 3);
    let item = detalle(&t, &p).items[0].id.clone();
    t.agregar_consumo(&id(), &p, &item, &blusa, 1_000, dia("2026-03-03"))
        .unwrap();
    pasar(&mut t, &p, Estado::Entregado, "2026-03-04");
    assert_eq!(existencia(&t, &blusa), 2_000);
    assert_eq!(detalle(&t, &p).costo_materiales, 15_000);
}

#[test]
fn anular_la_entrega_de_una_prenda_anula_tambien_su_devolucion() {
    let (mut t, blusa, p) = de_blusas(2, 1);
    pasar(&mut t, &p, Estado::Entregado, "2026-03-04");
    t.recuperar(&id(), &p, &blusa, 1_000, dia("2026-03-05"))
        .unwrap();
    pasar(&mut t, &p, Estado::Listo, "2026-03-06");
    assert_eq!(
        (existencia(&t, &blusa), detalle(&t, &p).costo_materiales),
        (2_000, 0)
    );
    pasar(&mut t, &p, Estado::Entregado, "2026-03-07");
    assert_eq!(
        (existencia(&t, &blusa), detalle(&t, &p).costo_materiales),
        (1_000, 5_000)
    );
}

#[test]
fn volver_de_listo_a_confirmado_no_borra_el_material_usado() {
    let (mut t, _, p) = de_blusas(2, 1);
    let hilo = material(&mut t, "Hilo");
    comprar(&mut t, &hilo, 1_000, 2_000, "2026-03-01");
    let item = detalle(&t, &p).items[0].id.clone();
    t.agregar_consumo(&id(), &p, &item, &hilo, 500, dia("2026-03-03"))
        .unwrap();
    pasar(&mut t, &p, Estado::Confirmado, "2026-03-04");
    assert_eq!(existencia(&t, &hilo), 500);
    assert_eq!(detalle(&t, &p).costo_materiales, 1_000);
    assert!(matches!(
        detalle(&t, &p).motivos.as_slice(),
        [Motivo::ConsumoSobra { .. }]
    ));
}

/// La versión de otro equipo, más nueva: queda la de aquí y hay conflicto.
fn otra_version(t: &mut Taller, tabla: &str, mov: &str, campos: Value) {
    let equipo = "bbbbbbbb-0000-7000-8000-000000000002";
    let ahora = chrono::Utc::now().timestamp_millis() + 1_000;
    t.aplicar(&[Operacion {
        v: 1,
        op_id: id(),
        equipo: equipo.into(),
        reloj: format!("{ahora:013}-0000-{equipo}"),
        tabla: tabla.into(),
        id: mov.into(),
        campos: campos.as_object().unwrap().clone(),
    }])
    .unwrap();
}

#[test]
fn un_conflicto_se_resuelve_confirmando_la_cifra_que_quedo() {
    let (mut t, tela, p) = confirmado();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
    let pago = id();
    t.pagar(&pago, &p, 10_000, dia("2026-03-03"), false)
        .unwrap();
    let consumo = detalle(&t, &p).movimientos_stock[0].clone();
    otra_version(
        &mut t,
        "mov_stock",
        &consumo.id,
        json!({"articulo_id": tela, "tipo": "consumo", "cantidad": -2500, "costo": 7500,
               "fecha": "2026-03-03", "pedido_id": p, "pedido_item_id": consumo.pedido_item_id,
               "grupo_id": "otro", "nota": "", "creado_en": 1}),
    );
    otra_version(
        &mut t,
        "mov_dinero",
        &pago,
        json!({"tipo": "pago_pedido", "importe": 12000, "fecha": "2026-03-03", "pedido_id": p,
               "grupo_id": "otro", "nota": "", "creado_en": 1}),
    );
    t.corregir_cantidad(&consumo.id, 2_000, 0).unwrap();
    t.corregir_importe(&pago, 10_000).unwrap();
    let d = detalle(&t, &p);
    assert!(d.motivos.is_empty(), "{:?}", d.motivos);
    assert_eq!((d.costo_materiales, d.resumen.pagado), (6_000, 10_000));
    assert_eq!(existencia(&t, &tela), 1_000);
}

#[test]
fn el_costo_corregido_ocupa_el_lugar_del_original() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    comprar(&mut t, &tela, 3_000, 3_000, "2026-03-01");
    comprar(&mut t, &tela, 2_000, 4_000, "2026-03-02");
    let ana = clienta(&mut t, "Ana");
    let p = borrador(
        &ana,
        vec![item("Vestido", 30_000, vec![material_de(&tela, 2_000)])],
    );
    t.guardar_pedido(&p).unwrap();
    pasar(&mut t, &p.id, Estado::Confirmado, "2026-03-02");
    confeccionar(&mut t, &p.id, Estado::EnConfeccion, "2026-03-03");
    let original = detalle(&t, &p.id).movimientos_stock[0].id.clone();
    assert_eq!(detalle(&t, &p.id).costo_materiales, 2_800);
    t.corregir_cantidad(&original, 3_000, 0).unwrap();
    assert_eq!(detalle(&t, &p.id).costo_materiales, 4_200);
    t.corregir_cantidad(&identificadores::reemplazo(&original), 2_000, 0)
        .unwrap();
    assert_eq!(detalle(&t, &p.id).costo_materiales, 2_800);
}

#[test]
fn las_prendas_de_un_pedido_entregado_no_se_cambian_sin_volver_atras() {
    let (mut t, blusa, p) = de_blusas(3, 1);
    let otra = prenda(&mut t, "Otra");
    pasar(&mut t, &p, Estado::Entregado, "2026-03-04");
    let original = detalle(&t, &p).editable();

    let mut mas = original.clone();
    mas.items[0].cantidad = 2;
    let mut cambiada = original.clone();
    cambiada.items[0].prenda_id = Some(otra.clone());
    let mut quitada = original.clone();
    quitada.items.clear();
    for editable in [mas, cambiada.clone(), quitada] {
        assert!(matches!(
            t.guardar_pedido(&editable),
            Err(Error::DatoInvalido(_))
        ));
    }
    assert_eq!(existencia(&t, &blusa), 2_000);

    // El precio, las notas y la descripción siguen editables.
    let mut precio = original.clone();
    precio.items[0].precio_unitario = 13_000;
    precio.notas = "rebaja".into();
    t.guardar_pedido(&precio).unwrap();
    assert_eq!(detalle(&t, &p).resumen.total, 13_000);

    // Volviendo atrás el descuento se anula y ya se puede.
    pasar(&mut t, &p, Estado::Listo, "2026-03-05");
    cambiada.items[0].precio_unitario = 13_000;
    t.guardar_pedido(&cambiada).unwrap();
}

#[test]
fn no_se_cambia_la_prenda_de_un_item_que_ya_la_desconto() {
    let (mut t, blusa, p) = de_blusas(3, 2);
    let item = detalle(&t, &p).items[0].id.clone();
    t.agregar_consumo(&id(), &p, &item, &blusa, 1_000, dia("2026-03-03"))
        .unwrap();
    let mut editable = detalle(&t, &p).editable();
    editable.items[0].prenda_id = None;
    assert!(matches!(
        t.guardar_pedido(&editable),
        Err(Error::DatoInvalido(_))
    ));
}
