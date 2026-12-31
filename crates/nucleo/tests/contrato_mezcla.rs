//! `contrato/casos/mezcla.json`: cada caso, con las operaciones de cada recepción en su
//! orden, al revés, repetidas y de a una.

mod comun;

use comun::TABLAS;
use nucleo::Taller;
use rusqlite::types::Value as Sql;
use serde_json::{Map, Value, json};

fn lista<'a>(v: &'a Value, clave: &str) -> &'a Vec<Value> {
    v[clave].as_array().unwrap()
}

fn claves(v: &Value) -> Vec<&str> {
    v.as_object().unwrap().keys().map(String::as_str).collect()
}

/// Las filas como objetos `{columna: valor}`.
fn consultar(t: &mut Taller, sql: &str) -> Vec<Value> {
    t.registrar_con(|tx| {
        let mut consulta = tx.prepare(sql)?;
        let columnas: Vec<String> = consulta.column_names().map(|c| c.to_string()).collect();
        let filas = consulta
            .query_map([], |fila| {
                let mut objeto = Map::new();
                for (i, columna) in columnas.iter().enumerate() {
                    let valor = match fila.get::<_, Sql>(i)? {
                        Sql::Null => Value::Null,
                        Sql::Integer(n) => json!(n),
                        Sql::Text(s) => json!(s),
                        otro => panic!("tipo inesperado: {otro:?}"),
                    };
                    objeto.insert(columna.clone(), valor);
                }
                Ok(Value::Object(objeto))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((Vec::new(), filas))
    })
    .unwrap()
}

fn ordenadas(filas: &[Value]) -> Vec<String> {
    let mut textos: Vec<String> = filas.iter().map(Value::to_string).collect();
    textos.sort();
    textos
}

/// El estado de la base con la forma de `esperado`, con las listas ordenadas.
fn estado(t: &mut Taller) -> Value {
    let mut tablas = Map::new();
    for tabla in TABLAS {
        let filas = consultar(t, &format!("SELECT * FROM {tabla}"));
        if !filas.is_empty() {
            tablas.insert(tabla.into(), json!(ordenadas(&filas)));
        }
    }
    let columna = |t: &mut Taller, sql: &str| -> Vec<Value> {
        consultar(t, sql)
            .into_iter()
            .map(|f| f.as_object().unwrap().values().next().unwrap().clone())
            .collect()
    };
    let conflictos: Vec<Value> = t
        .conflictos()
        .unwrap()
        .into_iter()
        .map(|c| json!({"tabla": c.tabla, "id": c.id}))
        .collect();
    json!({
        "tablas": tablas,
        "vigentes": {
            "mov_stock": columna(t, "SELECT id FROM stock_vigente ORDER BY id"),
            "mov_dinero": columna(t, "SELECT id FROM dinero_vigente ORDER BY id"),
        },
        "no_aplicadas": columna(t, "SELECT op_id FROM operacion WHERE aplicada = 0 ORDER BY op_id"),
        "conflictos": ordenadas(&conflictos),
        "reloj": columna(t, "SELECT ultimo_reloj FROM equipo")[0],
    })
}

/// Lleva el `esperado` del caso a la misma forma que `estado`.
fn normalizar(esperado: &Value) -> Value {
    assert_eq!(
        claves(esperado),
        ["conflictos", "no_aplicadas", "reloj", "tablas", "vigentes"]
    );
    let mut tablas = Map::new();
    for (tabla, filas) in esperado["tablas"].as_object().unwrap() {
        assert!(TABLAS.contains(&tabla.as_str()), "tabla {tabla}");
        let filas = filas.as_array().unwrap();
        if !filas.is_empty() {
            tablas.insert(tabla.clone(), json!(ordenadas(filas)));
        }
    }
    let textos = |v: &Value| {
        let mut lista: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().into())
            .collect();
        lista.sort();
        lista
    };
    assert_eq!(claves(&esperado["vigentes"]), ["mov_dinero", "mov_stock"]);
    json!({
        "tablas": tablas,
        "vigentes": {
            "mov_stock": textos(&esperado["vigentes"]["mov_stock"]),
            "mov_dinero": textos(&esperado["vigentes"]["mov_dinero"]),
        },
        "no_aplicadas": textos(&esperado["no_aplicadas"]),
        "conflictos": ordenadas(lista(esperado, "conflictos")),
        "reloj": esperado["reloj"],
    })
}

#[derive(Debug, Clone, Copy)]
enum Orden {
    Igual,
    AlReves,
    Repetidas,
    DeAUna,
    DeAUnaAlReves,
}

fn ejecutar(entrada: &Value, orden: Orden) -> Value {
    let mut t = Taller::en_memoria_como(
        entrada["equipo"].as_str().unwrap(),
        entrada["ultimo"].as_str(),
    )
    .unwrap();
    for recepcion in lista(entrada, "recepciones") {
        assert_eq!(claves(recepcion), ["ahora", "operaciones"]);
        let ahora = recepcion["ahora"].as_i64().unwrap();
        let mut textos: Vec<String> = lista(recepcion, "operaciones")
            .iter()
            .map(Value::to_string)
            .collect();
        match orden {
            Orden::AlReves | Orden::DeAUnaAlReves => textos.reverse(),
            Orden::Repetidas => textos = [textos.clone(), textos].concat(),
            Orden::Igual | Orden::DeAUna => {}
        }
        let lotes: Vec<&[String]> = match orden {
            Orden::DeAUna | Orden::DeAUnaAlReves if !textos.is_empty() => {
                textos.chunks(1).collect()
            }
            _ => vec![&textos],
        };
        for lote in lotes {
            assert!(t.recibir_en(lote, ahora).unwrap().is_empty());
        }
    }
    estado(&mut t)
}

#[test]
fn mezcla() {
    let ruta = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../contrato/casos/mezcla.json"
    );
    let raiz: Value = serde_json::from_str(&std::fs::read_to_string(ruta).unwrap()).unwrap();
    let casos = lista(&raiz, "mezcla");
    assert!(casos.len() >= 41);
    let mut fallos = Vec::new();
    for caso in casos {
        let entrada = &caso["entrada"];
        assert_eq!(claves(entrada), ["equipo", "recepciones", "ultimo"]);
        let esperado = normalizar(&caso["esperado"]);
        for orden in [
            Orden::Igual,
            Orden::AlReves,
            Orden::Repetidas,
            Orden::DeAUna,
            Orden::DeAUnaAlReves,
        ] {
            let obtenido = ejecutar(entrada, orden);
            if obtenido != esperado {
                fallos.push(format!(
                    "{} ({orden:?})\n  obtenido: {obtenido}\n  esperado: {esperado}",
                    caso["nombre"]
                ));
            }
        }
    }
    assert!(fallos.is_empty(), "{}", fallos.join("\n"));
}
