//! Pedidos: estados, consumo, correcciones, "Revisar", listas y clientas.

#[path = "comun/taller.rs"]
mod ayudas;

use ayudas::*;
use nucleo::calculo::{Confirmacion, Estado, MarcaAnticipo};
use nucleo::repos::*;
use nucleo::{Error, Operacion, Taller, identificadores};
use serde_json::json;

/// 3 m de tela a $9.000 y un pedido confirmado de $30.000 que usa 2 m.
fn confirmado() -> (Taller, String, String) {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    comprar(&mut t, &tela, 3_000, 9_000, "2026-03-01");
    let ana = clienta(&mut t, "Ana");
    let mut vestido = item("Vestido", 30_000, vec![material_de(&tela, 2_000)]);
    vestido.minutos = 120;
    let mut p = borrador(&ana, vec![vestido]);
    p.anticipo = 15_000;
    t.guardar_pedido(&p).unwrap();
    pasar(&mut t, &p.id, Estado::Confirmado, "2026-03-02");
    (t, tela, p.id)
}

fn consumos(t: &Taller, pedido: &str) -> Vec<MovimientoStock> {
    detalle(t, pedido)
        .movimientos_stock
        .into_iter()
        .filter(|m| m.tipo == TipoStock::Consumo)
        .collect()
}

fn ciclo(t: &Taller, pedido: &str) -> i64 {
    detalle(t, pedido).ciclo
}

#[test]
fn de_la_compra_a_la_entrega_con_las_cifras_exactas() {
    let (mut t, tela, p) = confirmado();
    assert_eq!(
        (existencia(&t, &tela), disponible(&t, &tela)),
        (3_000, 1_000)
    );
    let d = detalle(&t, &p);
    assert_eq!(d.resumen.marcas.anticipo, MarcaAnticipo::Pendiente);
    let m = &d.materiales[0];
    assert_eq!(
        (m.previsto, m.consumido, m.disponible, m.faltante),
        (2_000, 0, 3_000, 0)
    );
    let a_confeccion = d
        .destinos
        .iter()
        .find(|x| x.estado == Estado::EnConfeccion)
        .unwrap();
    assert_eq!(
        a_confeccion.confirmaciones,
        [Confirmacion::SinAnticipo, Confirmacion::RegistrarConsumo]
    );

    let anticipo = id();
    for _ in 0..2 {
        t.pagar(&anticipo, &p, 15_000, dia("2026-03-02"), false)
            .unwrap();
    }
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
    assert_eq!(
        (existencia(&t, &tela), disponible(&t, &tela)),
        (1_000, 1_000)
    );
    pasar(&mut t, &p, Estado::Listo, "2026-03-08");
    t.pagar(&id(), &p, 15_000, dia("2026-03-10"), false)
        .unwrap();
    pasar(&mut t, &p, Estado::Entregado, "2026-03-10");

    let d = detalle(&t, &p);
    assert_eq!((d.resumen.total, d.resumen.pagado), (30_000, 30_000));
    assert_eq!(d.costo_materiales, 6_000);
    assert_eq!(d.resumen.fecha_cierre, Some(dia("2026-03-10")));
    assert_eq!(d.pagos.len(), 2);
    assert!(d.resumen.marcas.pago_completo && d.motivos.is_empty());
    let r = marzo(&t);
    assert_eq!(
        (r.datos.pedidos_entregados, r.datos.costo_pedidos),
        (30_000, 6_000)
    );
    assert_eq!((r.ganancia, r.caja), (24_000, 21_000));
    assert_eq!((r.minutos_entregados, r.ganancia_entregados), (120, 24_000));
    assert_eq!(r.desglose.pagos, 30_000);
}

#[test]
fn cancelar_retiene_el_anticipo_y_recuperar_descuenta_la_perdida() {
    let (mut t, tela, p) = confirmado();
    t.pagar(&id(), &p, 10_000, dia("2026-03-02"), false)
        .unwrap();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
    t.cambiar_estado(&p, Estado::Cancelado, &[], true, dia("2026-03-05"))
        .unwrap();
    let d = detalle(&t, &p);
    assert_eq!(d.resumen.marcas.saldo, 0);
    assert!(d.motivos.is_empty());
    let r = marzo(&t);
    assert_eq!(
        (r.datos.retenido_cancelados, r.datos.costo_pedidos),
        (10_000, 6_000)
    );
    assert_eq!((r.ganancia, r.caja), (4_000, 1_000));

    let clave = id();
    for _ in 0..2 {
        t.recuperar(&clave, &p, &tela, 500, dia("2026-03-06"))
            .unwrap();
    }
    assert_eq!(existencia(&t, &tela), 1_500);
    assert_eq!(marzo(&t).ganancia, 5_500);
    // Devolver baja lo retenido y la caja.
    t.devolver(&id(), &p, 4_000, dia("2026-03-07")).unwrap();
    let r = marzo(&t);
    assert_eq!(
        (r.ganancia, r.caja, r.desglose.devoluciones),
        (1_500, -3_000, 4_000)
    );
}

#[test]
fn volver_de_confeccion_y_repetir_sube_el_ciclo_sin_duplicar() {
    let (mut t, tela, p) = confirmado();
    let item = detalle(&t, &p).items[0].id.clone();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
    assert_eq!(
        consumos(&t, &p)[0].id,
        identificadores::consumo(&p, &item, &tela, 0)
    );
    pasar(&mut t, &p, Estado::Confirmado, "2026-03-04");
    assert_eq!((ciclo(&t, &p), existencia(&t, &tela)), (1, 3_000));
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-05");
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-05");
    let c = consumos(&t, &p);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].id, identificadores::consumo(&p, &item, &tela, 1));
    assert_eq!(existencia(&t, &tela), 1_000);
    assert!(detalle(&t, &p).motivos.is_empty());
}

#[test]
fn saltar_de_confirmado_a_entregado_registra_el_consumo() {
    let (mut t, tela, p) = confirmado();
    confeccionar(&mut t, &p, Estado::Entregado, "2026-03-09");
    assert_eq!(existencia(&t, &tela), 1_000);
    assert_eq!(consumos(&t, &p)[0].costo, 6_000);
    assert!(detalle(&t, &p).motivos.is_empty());
    assert_eq!(marzo(&t).ganancia, 24_000);
    // Volver a "listo" borra la fecha y no toca los materiales.
    pasar(&mut t, &p, Estado::Listo, "2026-03-10");
    assert_eq!(detalle(&t, &p).resumen.fecha_cierre, None);
    assert_eq!(
        (ciclo(&t, &p), existencia(&t, &tela), marzo(&t).ganancia),
        (0, 1_000, 0)
    );
}

#[test]
fn entregar_sin_anotar_el_consumo_queda_en_revisar() {
    let (mut t, tela, p) = confirmado();
    pasar(&mut t, &p, Estado::Entregado, "2026-03-09");
    let d = detalle(&t, &p);
    assert!(d.resumen.revisar);
    assert_eq!(
        d.motivos,
        [Motivo::FaltaConsumo {
            previstos: vec![CantidadArticulo {
                articulo_id: tela,
                cantidad: 2_000
            }]
        }]
    );
}

#[test]
fn quitar_un_material_ya_cortado_conserva_el_consumo_y_pide_revisar() {
    let (mut t, tela, p) = confirmado();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
    let mut editable = detalle(&t, &p).editable();
    editable.items[0].materiales.clear();
    t.guardar_pedido(&editable).unwrap();
    assert_eq!(existencia(&t, &tela), 1_000);
    let d = detalle(&t, &p);
    assert!(matches!(
        d.motivos.as_slice(),
        [Motivo::ConsumoDeQuitado { consumos }] if consumos[0].cantidad == 2_000
    ));
    assert!(t.pedidos(FiltroPedidos::Abiertos, "").unwrap()[0].revisar);
    assert_eq!(d.materiales[0].previsto, 0);
    assert_eq!(d.materiales[0].consumido, 2_000);
}

#[test]
fn guardar_dos_veces_la_misma_clave_no_crea_otro_pedido() {
    let (mut t, tela, p) = confirmado();
    let editable = detalle(&t, &p).editable();
    let antes = t.pedidos(FiltroPedidos::Abiertos, "").unwrap();
    assert_eq!(t.guardar_pedido(&editable).unwrap(), p);
    assert_eq!(t.pedidos(FiltroPedidos::Abiertos, "").unwrap(), antes);
    assert_eq!(antes.len(), 1);
    assert_eq!(disponible(&t, &tela), 1_000);
    assert_eq!(detalle(&t, &p).editable(), editable);
}

#[test]
fn material_extra_y_correccion_de_un_consumo() {
    let (mut t, tela, p) = confirmado();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
    let item = detalle(&t, &p).items[0].id.clone();
    let extra = id();
    for _ in 0..2 {
        t.agregar_consumo(&extra, &p, &item, &tela, 500, dia("2026-03-04"))
            .unwrap();
    }
    assert_eq!(
        (existencia(&t, &tela), detalle(&t, &p).costo_materiales),
        (500, 7_500)
    );
    t.corregir_cantidad(&extra, 250, 0).unwrap();
    assert_eq!(
        (existencia(&t, &tela), detalle(&t, &p).costo_materiales),
        (750, 6_750)
    );
    let reemplazo = identificadores::reemplazo(&extra);
    t.corregir_cantidad(&reemplazo, 1_000, 0).unwrap();
    assert_eq!(
        (existencia(&t, &tela), detalle(&t, &p).costo_materiales),
        (0, 9_000)
    );
    assert_eq!(consumos(&t, &p).len(), 2);
    assert!(detalle(&t, &p).motivos.is_empty());
}

#[test]
fn deshacer_el_consumo_automatico_deja_el_pedido_en_revisar() {
    let (mut t, tela, p) = confirmado();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
    let grupo = consumos(&t, &p)[0].grupo_id.clone();
    t.deshacer(&grupo).unwrap();
    t.deshacer(&grupo).unwrap();
    assert_eq!((existencia(&t, &tela), ciclo(&t, &p)), (3_000, 1));
    assert!(matches!(
        detalle(&t, &p).motivos.as_slice(),
        [Motivo::FaltaConsumo { .. }]
    ));
}

#[test]
fn reactivar_un_cancelado_pregunta_por_el_consumo() {
    for conserva in [true, false] {
        let (mut t, tela, p) = confirmado();
        confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
        t.cambiar_estado(&p, Estado::Cancelado, &[], false, dia("2026-03-04"))
            .unwrap();
        assert!(matches!(
            detalle(&t, &p).motivos.as_slice(),
            [Motivo::ConsumoSobra { .. }]
        ));
        assert_eq!(
            detalle(&t, &p).destinos[0].confirmaciones,
            [Confirmacion::ConsumoSigueValido]
        );
        t.cambiar_estado(&p, Estado::Confirmado, &[], conserva, dia("2026-03-05"))
            .unwrap();
        assert!(detalle(&t, &p).motivos.is_empty());
        let esperado = if conserva { (1_000, 0) } else { (3_000, 1) };
        assert_eq!((existencia(&t, &tela), ciclo(&t, &p)), esperado);
    }
}

#[test]
fn un_destino_que_no_corresponde_es_un_error_propio() {
    let (mut t, _, p) = confirmado();
    assert!(matches!(
        t.cambiar_estado(&p, Estado::Listo, &[], false, dia("2026-03-03")),
        Err(Error::DestinoNoPosible {
            actual: Estado::Confirmado,
            destino: Estado::Listo
        })
    ));
    assert_eq!(detalle(&t, &p).resumen.estado, Estado::Confirmado);
}

#[test]
fn un_pago_previo_no_entra_en_la_caja() {
    let (mut t, _, p) = confirmado();
    t.pagar(&id(), &p, 15_000, dia("2026-03-02"), true).unwrap();
    let d = detalle(&t, &p);
    assert_eq!(d.resumen.pagado, 15_000);
    assert_eq!(d.resumen.marcas.anticipo, MarcaAnticipo::Recibido);
    assert_eq!(marzo(&t).caja, -9_000);
}

#[test]
fn una_prenda_hecha_se_reserva_y_se_descuenta_al_entregar() {
    let mut t = taller();
    let blusa = prenda(&mut t, "Blusa");
    t.cargar_inicial(&id(), &blusa, 2_000, 10_000, dia("2026-03-01"))
        .unwrap();
    let eva = clienta(&mut t, "Eva");
    let mut linea = item("Blusa", 12_000, vec![]);
    linea.prenda_id = Some(blusa.clone());
    let p = borrador(&eva, vec![linea]);
    t.guardar_pedido(&p).unwrap();
    pasar(&mut t, &p.id, Estado::Confirmado, "2026-03-02");
    assert_eq!(
        (existencia(&t, &blusa), disponible(&t, &blusa)),
        (2_000, 1_000)
    );
    assert_eq!(detalle(&t, &p.id).items[0].prenda_disponible, Some(2_000));
    pasar(&mut t, &p.id, Estado::Listo, "2026-03-03");
    assert_eq!(disponible(&t, &blusa), 1_000);
    pasar(&mut t, &p.id, Estado::Entregado, "2026-03-04");
    assert_eq!(
        (existencia(&t, &blusa), disponible(&t, &blusa)),
        (1_000, 1_000)
    );
    assert_eq!(marzo(&t).ganancia, 7_000);
    pasar(&mut t, &p.id, Estado::Listo, "2026-03-05");
    assert_eq!(
        (existencia(&t, &blusa), disponible(&t, &blusa)),
        (2_000, 1_000)
    );
    assert_eq!(ciclo(&t, &p.id), 1);
    pasar(&mut t, &p.id, Estado::Entregado, "2026-03-06");
    assert_eq!(existencia(&t, &blusa), 1_000);
}

#[test]
fn lo_que_falta_comprar_y_para_quien() {
    let mut t = taller();
    let tela = articulo(&mut t, "Tela", TipoArticulo::Material, 1_000);
    let hilo = material(&mut t, "Hilo");
    comprar(&mut t, &tela, 1_500, 3_000, "2026-03-01");
    comprar(&mut t, &hilo, 1_500, 3_000, "2026-03-01");
    let ana = clienta(&mut t, "Ana");
    let p = borrador(
        &ana,
        vec![item("Falda", 9_000, vec![material_de(&tela, 2_000)])],
    );
    t.guardar_pedido(&p).unwrap();
    assert!(t.falta_comprar().unwrap().is_empty());
    assert_eq!(detalle(&t, &p.id).materiales[0].faltante, 500);
    pasar(&mut t, &p.id, Estado::Confirmado, "2026-03-02");
    let faltantes = t.falta_comprar().unwrap();
    assert_eq!(faltantes.len(), 1);
    let f = &faltantes[0];
    assert_eq!(
        (f.articulo_id.as_str(), f.disponible, f.falta),
        (tela.as_str(), -500, 1_500)
    );
    assert_eq!(f.clientas, ["Ana"]);
}

#[test]
fn listas_ordenadas_busqueda_y_resumen_por_clienta() {
    let mut t = taller();
    let maria = clienta(&mut t, "María Núñez");
    let ana = clienta(&mut t, "Ana");
    let nuevo = |t: &mut Taller, quien: &str, que: &str, entrega: Option<&str>| {
        let mut p = borrador(quien, vec![item(que, 10_000, vec![])]);
        p.entrega = entrega.map(dia);
        p.anticipo = 5_000;
        t.guardar_pedido(&p).unwrap();
        p.id
    };
    let sin_fecha = nuevo(&mut t, &ana, "Basta", None);
    let tarde = nuevo(&mut t, &maria, "Pantalón", Some("2026-03-20"));
    let pronto = nuevo(&mut t, &ana, "Cortina", Some("2026-03-05"));
    let ids = |t: &Taller, filtro, buscar| -> Vec<String> {
        t.pedidos(filtro, buscar)
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect()
    };
    let abiertos = FiltroPedidos::Abiertos;
    assert_eq!(ids(&t, abiertos, ""), [&*pronto, &*tarde, &*sin_fecha]);
    assert_eq!(ids(&t, abiertos, "MARIA"), [&*tarde]);
    assert_eq!(ids(&t, abiertos, "pantalon"), [&*tarde]);
    assert_eq!(ids(&t, abiertos, "nuñez"), [&*tarde]);
    assert_eq!(ids(&t, abiertos, "nunez"), [&*tarde]);

    for (p, fecha) in [(&pronto, "2026-03-04"), (&sin_fecha, "2026-03-09")] {
        pasar(&mut t, p, Estado::Confirmado, fecha);
        pasar(&mut t, p, Estado::Entregado, fecha);
    }
    assert_eq!(
        ids(&t, FiltroPedidos::Cerrados, ""),
        [&*sin_fecha, &*pronto]
    );
    let de_ana = t.pedidos_de_clienta(&ana).unwrap();
    assert_eq!(de_ana.len(), 2);
    assert_eq!(de_ana[0].descripcion, "Basta");

    pasar(&mut t, &tarde, Estado::Confirmado, "2026-03-09");
    t.pagar(&id(), &tarde, 2_000, dia("2026-03-09"), false)
        .unwrap();
    let lista = t.clientas("").unwrap();
    assert_eq!(lista[0].nombre, "Ana");
    assert_eq!(
        (
            lista[0].pedidos_abiertos,
            lista[0].saldo,
            lista[0].anticipo_pendiente
        ),
        (0, 20_000, 0)
    );
    assert_eq!(
        (
            lista[1].pedidos_abiertos,
            lista[1].saldo,
            lista[1].anticipo_pendiente
        ),
        (1, 8_000, 3_000)
    );
    assert_eq!(t.clientas("maria").unwrap().len(), 1);

    let mut c = t.clienta(&maria).unwrap().unwrap();
    c.medidas = vec![Medida {
        nombre: "cintura".into(),
        valor: "72".into(),
    }];
    c.telefono = "123".into();
    t.guardar_clienta(&c).unwrap();
    assert_eq!(t.clienta(&maria).unwrap().unwrap(), c);
}

#[test]
fn dos_equipos_con_cantidades_distintas_marcan_revisar_con_ambas_cifras() {
    let (mut t, tela, p) = confirmado();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
    let c = consumos(&t, &p).remove(0);
    let equipo = "bbbbbbbb-0000-7000-8000-000000000002";
    t.aplicar(&[Operacion {
        v: 1,
        op_id: id(),
        equipo: equipo.into(),
        // Más nueva: queda la que ya estaba.
        reloj: format!("9999999999999-0000-{equipo}"),
        tabla: "mov_stock".into(),
        id: c.id.clone(),
        campos: json!({"articulo_id": tela, "tipo": "consumo", "cantidad": -2500, "costo": 7500,
                       "fecha": "2026-03-03", "pedido_id": p, "pedido_item_id": c.pedido_item_id,
                       "grupo_id": "otro", "nota": "", "creado_en": 1})
        .as_object()
        .unwrap()
        .clone(),
    }])
    .unwrap();
    // Con reloj imposible no se aplica; con uno de ahora sí.
    assert!(detalle(&t, &p).motivos.is_empty());
    let ahora = chrono::Utc::now().timestamp_millis() + 1_000;
    t.aplicar(&[Operacion {
        v: 1,
        op_id: id(),
        equipo: equipo.into(),
        reloj: format!("{ahora:013}-0000-{equipo}"),
        tabla: "mov_stock".into(),
        id: c.id.clone(),
        campos: json!({"articulo_id": tela, "tipo": "consumo", "cantidad": -2500, "costo": 7500,
                       "fecha": "2026-03-03", "pedido_id": p, "pedido_item_id": c.pedido_item_id,
                       "grupo_id": "otro", "nota": "", "creado_en": 1})
        .as_object()
        .unwrap()
        .clone(),
    }])
    .unwrap();
    let d = detalle(&t, &p);
    let [Motivo::Conflicto { movimientos }] = d.motivos.as_slice() else {
        panic!("{:?}", d.motivos);
    };
    let cifras: Vec<i64> = movimientos[0].versiones.iter().map(|v| v.cifra).collect();
    assert_eq!(cifras, [-2_000, -2_500]);
    assert!(t.pedidos(FiltroPedidos::Abiertos, "").unwrap()[0].revisar);
    // Corregir el movimiento deja atrás el conflicto.
    t.corregir_cantidad(&c.id, 2_500, 0).unwrap();
    assert!(detalle(&t, &p).motivos.is_empty());
}

#[test]
fn reactivado_con_el_consumo_valido_lo_que_falta_se_descuenta_aparte() {
    let (mut t, tela, p) = confirmado();
    let mut editable = detalle(&t, &p).editable();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
    t.cambiar_estado(&p, Estado::Cancelado, &[], true, dia("2026-03-04"))
        .unwrap();
    t.cambiar_estado(&p, Estado::Confirmado, &[], true, dia("2026-03-05"))
        .unwrap();
    editable.items[0].materiales[0].cantidad = 2_500;
    t.guardar_pedido(&editable).unwrap();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-06");
    assert_eq!(existencia(&t, &tela), 500);
    assert!(detalle(&t, &p).motivos.is_empty());
}

#[test]
fn anular_el_consumo_al_cambiar_de_estado_anula_tambien_lo_recuperado() {
    let mut t = taller();
    let tela = material(&mut t, "Tela");
    t.cargar_inicial(&id(), &tela, 10_000, 10_000, dia("2026-03-01"))
        .unwrap();
    let ana = clienta(&mut t, "Ana");
    let p = borrador(
        &ana,
        vec![item("Falda", 9_000, vec![material_de(&tela, 3_000)])],
    );
    t.guardar_pedido(&p).unwrap();
    pasar(&mut t, &p.id, Estado::Confirmado, "2026-03-02");
    confeccionar(&mut t, &p.id, Estado::EnConfeccion, "2026-03-03");
    t.cambiar_estado(&p.id, Estado::Cancelado, &[], true, dia("2026-03-04"))
        .unwrap();
    t.recuperar(&id(), &p.id, &tela, 1_000, dia("2026-03-05"))
        .unwrap();
    t.cambiar_estado(&p.id, Estado::Confirmado, &[], false, dia("2026-03-06"))
        .unwrap();
    assert_eq!(existencia(&t, &tela), 10_000);
    assert_eq!(ciclo(&t, &p.id), 1);
    assert_eq!(detalle(&t, &p.id).costo_materiales, 0);
    assert!(detalle(&t, &p.id).movimientos_stock.is_empty());
}

#[test]
fn deshacer_un_solo_consumo_no_toca_lo_recuperado() {
    let (mut t, tela, p) = confirmado();
    confeccionar(&mut t, &p, Estado::EnConfeccion, "2026-03-03");
    t.recuperar(&id(), &p, &tela, 500, dia("2026-03-04"))
        .unwrap();
    let grupo = consumos(&t, &p)[0].grupo_id.clone();
    t.deshacer(&grupo).unwrap();
    assert_eq!(existencia(&t, &tela), 3_500);
}
