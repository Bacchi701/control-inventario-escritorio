//! Los casos de `contrato/casos/`, los mismos que ejecuta la app de Android
//! (los de mezcla están en `contrato_mezcla.rs`).

use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use nucleo::calculo::*;
use nucleo::operaciones::{Reloj, identificadores};
use serde_json::Value;

/// Solo la copia fijada de este repositorio; `contrato_huella.rs` vigila que no cambie.
fn carpeta_de_casos() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contrato/casos")
}

fn archivo(nombre: &str) -> Value {
    let texto = std::fs::read_to_string(carpeta_de_casos().join(nombre)).unwrap();
    serde_json::from_str(&texto).unwrap()
}

/// Ejecuta cada caso de una lista; devuelve cuántos ejecutó.
fn cada(raiz: &Value, lista: &str, f: impl Fn(&Value) -> Value) -> usize {
    let casos = raiz[lista].as_array().unwrap();
    assert!(!casos.is_empty(), "la lista {lista} está vacía");
    for caso in casos {
        assert_eq!(
            f(&caso["entrada"]),
            caso["esperado"],
            "{lista}: {}",
            caso["nombre"]
        );
    }
    casos.len()
}

fn texto<'a>(v: &'a Value, clave: &str) -> &'a str {
    v[clave].as_str().unwrap()
}
fn entero(v: &Value, clave: &str) -> i64 {
    v[clave].as_i64().unwrap()
}
fn logico(v: &Value, clave: &str) -> bool {
    v[clave].as_bool().unwrap()
}
fn estado(v: &Value, clave: &str) -> Estado {
    Estado::desde_clave(texto(v, clave)).unwrap()
}

fn lineas(e: &Value) -> Vec<LineaPrecio> {
    e["lineas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| LineaPrecio {
            cantidad: entero(l, "cantidad"),
            precio_unitario: entero(l, "precio_unitario"),
            es_prenda_hecha: logico(l, "es_prenda_hecha"),
        })
        .collect()
}

fn marca_anticipo(clave: &str) -> MarcaAnticipo {
    match clave {
        "no_corresponde" => MarcaAnticipo::NoCorresponde,
        "pendiente" => MarcaAnticipo::Pendiente,
        "recibido" => MarcaAnticipo::Recibido,
        otra => panic!("marca desconocida: {otra}"),
    }
}

fn confirmacion(c: &Confirmacion) -> &'static str {
    match c {
        Confirmacion::SinAnticipo => "sin_anticipo",
        Confirmacion::SinPagoCompleto => "sin_pago_completo",
        Confirmacion::RegistrarConsumo => "registrar_consumo",
        Confirmacion::ConsumoSigueValido => "consumo_sigue_valido",
    }
}

/// El `esperado` del caso que tiene esta `entrada`.
fn caso_esperado(raiz: &Value, nombre: &str, entrada: &Value) -> Value {
    let caso = raiz[nombre]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| &c["entrada"] == entrada);
    caso.unwrap()["esperado"].clone()
}

/// Las listas del contrato no tienen orden: se comparan como las escribe el caso.
fn como_en_el_caso(obtenidos: Vec<&str>, esperado: &Value) -> Value {
    let mut a: Vec<&str> = esperado
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let mut b = obtenidos.clone();
    a.sort_unstable();
    b.sort_unstable();
    if a == b {
        esperado.clone()
    } else {
        obtenidos.into()
    }
}

#[test]
fn redondeo() {
    let c = archivo("calculo.json");
    cada(&c, "redondeo", |e| {
        let n: i128 = texto(e, "numerador").parse().unwrap();
        let d: i128 = texto(e, "divisor").parse().unwrap();
        match texto(e, "modo") {
            "mitades" => dividir_redondeando(n, d).into(),
            "hacia_arriba" => dividir_hacia_arriba(n, d).into(),
            otro => panic!("modo desconocido: {otro}"),
        }
    });
}

#[test]
fn costo() {
    let c = archivo("calculo.json");
    cada(&c, "costo_actual", |e| {
        let entradas: Vec<Entrada> = e["entradas"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| Entrada {
                id: texto(x, "id").into(),
                fecha: texto(x, "fecha").parse::<NaiveDate>().unwrap(),
                cantidad: entero(x, "cantidad"),
                costo: entero(x, "costo"),
            })
            .collect();
        costo_actual(&entradas, entero(e, "existencia"), entero(e, "cantidad")).into()
    });
}

#[test]
fn precios() {
    let c = archivo("calculo.json");
    cada(&c, "precio_total", |e| precio_total(&lineas(e)).into());
    cada(&c, "anticipo_sugerido", |e| {
        anticipo_sugerido(&lineas(e), entero(e, "porcentaje")).into()
    });
    cada(&c, "precio_sugerido", |e| {
        precio_sugerido(
            entero(e, "costo_materiales"),
            entero(e, "minutos"),
            entero(e, "valor_hora"),
            entero(e, "margen"),
        )
        .into()
    });
}

#[test]
fn marcas_de_pedido() {
    let c = archivo("calculo.json");
    cada(&c, "marcas", |e| {
        let m = marcas(
            estado(e, "estado"),
            entero(e, "total"),
            entero(e, "anticipo"),
            entero(e, "pagado"),
        );
        let anticipo = match m.anticipo {
            MarcaAnticipo::NoCorresponde => "no_corresponde",
            MarcaAnticipo::Pendiente => "pendiente",
            MarcaAnticipo::Recibido => "recibido",
        };
        serde_json::json!({
            "anticipo": anticipo,
            "pago_completo": m.pago_completo,
            "prenda_lista": m.prenda_lista,
            "saldo": m.saldo,
        })
    });
}

#[test]
fn estados() {
    let c = archivo("calculo.json");
    for caso in c["destinos_posibles"].as_array().unwrap() {
        let e = &caso["entrada"];
        let destinos = destinos_posibles(estado(e, "actual"), logico(e, "solo_prendas_hechas"));
        let claves = destinos.iter().map(|d| d.clave()).collect();
        assert_eq!(
            como_en_el_caso(claves, &caso["esperado"]),
            caso["esperado"],
            "{}",
            caso["nombre"]
        );
    }
    for caso in c["confirmaciones"].as_array().unwrap() {
        let e = &caso["entrada"];
        let m = &e["marcas"];
        let marcas = Marcas {
            anticipo: marca_anticipo(texto(m, "anticipo")),
            pago_completo: logico(m, "pago_completo"),
            prenda_lista: logico(m, "prenda_lista"),
            saldo: entero(m, "saldo"),
        };
        let obtenidas = confirmaciones(
            estado(e, "actual"),
            estado(e, "destino"),
            &marcas,
            logico(e, "solo_prendas_hechas"),
            logico(e, "tiene_consumo"),
        );
        let claves = obtenidas.iter().map(confirmacion).collect();
        assert_eq!(
            como_en_el_caso(claves, &caso["esperado"]),
            caso["esperado"],
            "{}",
            caso["nombre"]
        );
    }
    assert!(c["destinos_posibles"].as_array().unwrap().len() >= 12);
    assert!(c["confirmaciones"].as_array().unwrap().len() >= 15);
}

fn lista<'a>(v: &'a Value, clave: &str) -> &'a Vec<Value> {
    v[clave].as_array().unwrap()
}

fn entradas(v: &Value) -> Vec<Entrada> {
    lista(v, "entradas")
        .iter()
        .map(|e| Entrada {
            id: texto(e, "id").into(),
            fecha: texto(e, "fecha").parse().unwrap(),
            cantidad: entero(e, "cantidad"),
            costo: entero(e, "costo"),
        })
        .collect()
}

#[test]
fn costos_de_una_accion_y_ganancia_por_hora() {
    let c = archivo("calculo.json");
    cada(&c, "costo_fijado", |e| {
        let cantidades: Vec<i64> = lista(e, "cantidades")
            .iter()
            .map(|n| n.as_i64().unwrap())
            .collect();
        costos_fijados(&entradas(e), entero(e, "existencia"), &cantidades).into()
    });
    cada(&c, "costo_materiales", |e| {
        let lineas: Vec<CantidadArticulo> = lista(e, "lineas")
            .iter()
            .map(|l| CantidadArticulo {
                articulo_id: texto(l, "articulo").into(),
                cantidad: entero(l, "cantidad"),
            })
            .collect();
        let articulos = lista(e, "articulos")
            .iter()
            .map(|a| {
                let stock = StockArticulo {
                    entradas: entradas(a),
                    existencia: entero(a, "existencia"),
                };
                (texto(a, "articulo").to_string(), stock)
            })
            .collect();
        costo_materiales(&lineas, &articulos).into()
    });
    cada(&c, "costo_recuperado", |e| {
        costo_recuperado(
            entero(e, "costo_consumido"),
            entero(e, "cantidad_consumida"),
            entero(e, "cantidad"),
            entero(e, "ya_recuperado"),
        )
        .into()
    });
    cada(&c, "ganancia_por_hora", |e| {
        ganancia_por_hora(entero(e, "ganancia"), entero(e, "minutos")).into()
    });
}

#[test]
fn revisar() {
    let c = archivo("calculo.json");
    cada(&c, "revisar", |e| {
        let items: Vec<ItemRevisar> = lista(e, "items")
            .iter()
            .map(|i| ItemRevisar {
                id: texto(i, "id").into(),
                prenda_id: i["prenda_id"].as_str().map(String::from),
                quitado: logico(i, "quitado"),
            })
            .collect();
        let materiales: Vec<MaterialRevisar> = lista(e, "materiales")
            .iter()
            .map(|m| MaterialRevisar {
                item_id: texto(m, "item").into(),
                articulo_id: texto(m, "articulo").into(),
                aporta_clienta: logico(m, "aporta_clienta"),
                quitado: logico(m, "quitado"),
            })
            .collect();
        let consumos: Vec<ConsumoRevisar> = lista(e, "consumos")
            .iter()
            .map(|c| ConsumoRevisar {
                item_id: texto(c, "item").into(),
                articulo_id: texto(c, "articulo").into(),
            })
            .collect();
        let motivos = motivos_revisar(
            estado(e, "estado"),
            logico(e, "conserva_consumo"),
            &items,
            &materiales,
            &consumos,
            logico(e, "conflicto"),
        );
        let claves = motivos.iter().map(|m| match m {
            MotivoRevisar::ConsumoSobra => "consumo_sobra",
            MotivoRevisar::FaltaConsumo => "falta_consumo",
            MotivoRevisar::Conflicto => "conflicto",
            MotivoRevisar::ConsumoDeQuitado => "consumo_de_quitado",
        });
        como_en_el_caso(claves.collect(), &caso_esperado(&c, "revisar", e))
    });
}

#[test]
fn conflicto_entre_versiones() {
    let c = archivo("calculo.json");
    cada(&c, "conflicto", |e| {
        hay_conflicto(
            texto(e, "tabla"),
            e["primero"].as_object().unwrap(),
            e["segundo"].as_object().unwrap(),
        )
        .into()
    });
}

#[test]
fn ganancia_del_periodo() {
    let c = archivo("ganancia.json");
    cada(&c, "ganancia", |e| {
        ganancia(&DatosGanancia {
            pedidos_entregados: entero(e, "pedidos_entregados"),
            retenido_cancelados: entero(e, "retenido_cancelados"),
            ventas: entero(e, "ventas"),
            costo_pedidos: entero(e, "costo_pedidos"),
            costo_ventas: entero(e, "costo_ventas"),
            gastos: entero(e, "gastos"),
            mermas: entero(e, "mermas"),
            ajustes: entero(e, "ajustes"),
        })
        .into()
    });
}

#[test]
fn texto_escrito() {
    use nucleo::formato::{leer_cantidad, leer_pesos};
    let c = archivo("texto.json");
    let entrada = |e: &Value| e.as_str().unwrap().to_owned();
    cada(&c, "pesos", |e| leer_pesos(&entrada(e)).into());
    cada(&c, "cantidad", |e| leer_cantidad(&entrada(e)).into());
}

#[test]
fn identificadores_calculados() {
    let c = archivo("identificadores.json");
    let espacio = c["espacio"].as_str().unwrap();
    assert_eq!(espacio, "6f1c0b52-4f0e-5c0a-9b57-2d3f6a8e1c01");
    cada(&c, "uuid5", |e| {
        match texto(e, "tipo") {
            "consumo" => identificadores::consumo(
                texto(e, "pedido"),
                texto(e, "item"),
                texto(e, "articulo"),
                entero(e, "ciclo"),
            ),
            "anulacion" => identificadores::anulacion(texto(e, "movimiento")),
            "reemplazo" => identificadores::reemplazo(texto(e, "movimiento")),
            otro => panic!("tipo desconocido: {otro}"),
        }
        .into()
    });
}

#[test]
fn reloj() {
    let c = archivo("identificadores.json");
    for caso in c["reloj"].as_array().unwrap() {
        let e = &caso["entrada"];
        let mut reloj = Reloj::new(texto(e, "equipo"), e["ultimo"].as_str().map(String::from));
        let resultados: Vec<Value> = e["pasos"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| match texto(p, "accion") {
                "siguiente" => reloj.siguiente(entero(p, "ahora")).into(),
                "recibir" => reloj.recibir(texto(p, "reloj"), entero(p, "ahora")).into(),
                "adelantado" => reloj.adelantado(entero(p, "ahora")).into(),
                otra => panic!("acción desconocida: {otra}"),
            })
            .collect();
        let obtenido = serde_json::json!({ "resultados": resultados, "actual": reloj.actual() });
        assert_eq!(obtenido, caso["esperado"], "{}", caso["nombre"]);
    }
    assert!(c["reloj"].as_array().unwrap().len() >= 10);
}
