//! Las mismas operaciones, en cualquier orden y con repeticiones, dan lo mismo.

mod comun;

use std::collections::{BTreeMap, HashSet};

use comun::*;
use nucleo::{Operacion, Taller};
use serde_json::{Value, json};

/// Generador de números con semilla fija (SplitMix64).
struct Azar(u64);

impl Azar {
    fn hasta(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
}

fn generar(azar: &mut Azar) -> Vec<Operacion> {
    (0..300)
        .map(|i| {
            let equipo = [EQUIPO_A, EQUIPO_B, EQUIPO_C][azar.hasta(3)];
            let fila = azar.hasta(4);
            let n = azar.hasta(5) as i64;
            let (tabla, mut campos): (&str, Value) = match azar.hasta(11) {
                0 => ("clienta", json!({"nombre": format!("n{n}"), "creado_en": n})),
                1 => ("clienta", json!({"telefono": format!("t{n}"), "archivada": n % 2})),
                2 => ("articulo", json!({"nombre": format!("a{n}"), "minimo": n * 100})),
                3 => ("modelo", json!({"precio": n * 1000})),
                4 => ("modelo_material", json!({"cantidad": n, "quitado": n % 2})),
                5 => ("pedido", json!({"estado": "confirmado", "fecha_cierre": if n == 0 { Value::Null } else { json!(format!("2026-01-0{n}")) }})),
                6 => ("pedido_item", json!({"orden": n, "prenda_id": null})),
                7 => ("pedido_material", json!({"cantidad": n * 10, "aporta_clienta": n % 2})),
                8 => ("mov_stock", json!({"articulo_id": "a", "tipo": "compra", "cantidad": 1000 * (n % 2 + 1), "costo": 0, "fecha": "2026-01-10", "pedido_id": null, "pedido_item_id": null, "grupo_id": "g", "nota": "", "creado_en": 1})),
                9 => ("mov_dinero", json!({"tipo": "gasto", "importe": 100 * (n % 2 + 1), "fecha": "2026-01-10", "pedido_id": null, "grupo_id": "g", "nota": "", "creado_en": 1})),
                _ => ("anulacion", json!({"tabla": "mov_stock", "movimiento_id": format!("mov_stock-{fila}"), "creado_en": 1})),
            };
            // Algunas no se pueden aplicar.
            if azar.hasta(20) == 0 {
                campos["inventado"] = json!(1);
            }
            let mut o = op(&format!("op{i}"), equipo, 0, tabla, &format!("{tabla}-{fila}"), campos);
            // Relojes en desorden respecto de la creación, sin empates.
            o.reloj = format!("{}-{i:04x}-{equipo}", T + azar.hasta(50) as i64);
            if azar.hasta(25) == 0 {
                o.v = 2;
            }
            o
        })
        .collect()
}

fn se_aplica(o: &Operacion) -> bool {
    o.v == 1 && !o.campos.contains_key("inventado")
}

#[test]
fn veinte_ordenes_dan_el_mismo_volcado() {
    let mut azar = Azar(20_261_224);
    let ops = generar(&mut azar);

    let mut primero = Taller::en_memoria().unwrap();
    primero.aplicar(&ops).unwrap();
    let esperado = volcado(&mut primero);

    for vuelta in 0..20 {
        let mut orden: Vec<&Operacion> = ops.iter().collect();
        // Un tercio llega repetido.
        for _ in 0..100 {
            orden.push(&ops[azar.hasta(ops.len())]);
        }
        for i in (1..orden.len()).rev() {
            orden.swap(i, azar.hasta(i + 1));
        }
        let mut taller = Taller::en_memoria().unwrap();
        let mut resto = orden.as_slice();
        while !resto.is_empty() {
            let (lote, sigue) = resto.split_at((1 + azar.hasta(40)).min(resto.len()));
            let lote: Vec<Operacion> = lote.iter().map(|o| (*o).clone()).collect();
            taller.aplicar(&lote).unwrap();
            resto = sigue;
        }
        assert_eq!(volcado(&mut taller), esperado, "vuelta {vuelta}");
        assert_eq!(
            filas(&mut taller, "SELECT count(*) AS n FROM operacion"),
            ["n=300"]
        );
    }

    // Y el volcado es el correcto, calculado aparte de la base.
    let mut fichas: BTreeMap<(&str, &str, &str), (&str, &str)> = BTreeMap::new();
    let mut movimientos: BTreeMap<(&str, &str), (&str, &Operacion)> = BTreeMap::new();
    let mut distintos = HashSet::new();
    for o in ops.iter().filter(|o| se_aplica(o)) {
        if o.tabla.starts_with("mov_") || o.tabla == "anulacion" {
            let actual = movimientos
                .entry((&o.tabla, &o.id))
                .or_insert((&o.reloj, o));
            if o.reloj.as_str() < actual.0 {
                *actual = (&o.reloj, o);
            }
        } else {
            for campo in o.campos.keys() {
                let este = (o.reloj.as_str(), o.op_id.as_str());
                let mayor = fichas.entry((&o.tabla, &o.id, campo)).or_insert(este);
                *mayor = (*mayor).max(este);
            }
        }
    }
    // Cada versión se compara con la que quedó, solo en lo que ella decidió.
    for o in ops.iter().filter(|o| se_aplica(o)) {
        let Some((_, quedo)) = movimientos.get(&(o.tabla.as_str(), o.id.as_str())) else {
            continue;
        };
        let columnas: &[&str] = match o.tabla.as_str() {
            "mov_stock" if matches!(quedo.campos["tipo"].as_str(), Some("inicial" | "compra")) => {
                &[
                    "articulo_id",
                    "tipo",
                    "cantidad",
                    "pedido_id",
                    "pedido_item_id",
                    "costo",
                ]
            }
            "mov_stock" => &[
                "articulo_id",
                "tipo",
                "cantidad",
                "pedido_id",
                "pedido_item_id",
            ],
            "mov_dinero" => &["tipo", "importe", "pedido_id"],
            _ => &[],
        };
        if columnas
            .iter()
            .any(|c| quedo.campos.get(*c) != o.campos.get(*c))
        {
            distintos.insert(format!("conflicto: {} {}", o.tabla, o.id));
        }
    }
    // El reloj que queda es el mayor de las que se aplican.
    let mayor = ops.iter().filter(|o| se_aplica(o)).map(|o| &o.reloj).max();
    assert_eq!(
        filas(&mut primero, "SELECT ultimo_reloj AS r FROM equipo"),
        [format!("r={}", mayor.unwrap())]
    );
    let versiones: Vec<String> = fichas
        .iter()
        .map(|((tabla, id, campo), (reloj, op_id))| {
            format!(
                "campo_version: tabla={tabla}|id={id}|campo={campo}|reloj={reloj}|op_id={op_id}"
            )
        })
        .collect();
    let obtenidas: Vec<String> = esperado
        .iter()
        .filter(|f| f.starts_with("campo_version"))
        .cloned()
        .collect();
    assert_eq!(obtenidas, versiones);
    for ((tabla, id), (_, ganadora)) in &movimientos {
        let columna = match *tabla {
            "mov_stock" => "cantidad",
            "mov_dinero" => "importe",
            _ => "movimiento_id",
        };
        let valor = &ganadora.campos[columna];
        let valor = valor
            .as_str()
            .map_or_else(|| valor.to_string(), String::from);
        assert_eq!(
            filas(
                &mut primero,
                &format!("SELECT {columna} FROM {tabla} WHERE id = '{id}'")
            ),
            [format!("{columna}={valor}")]
        );
    }
    let conflictos: HashSet<String> = esperado
        .iter()
        .filter(|f| f.starts_with("conflicto"))
        .cloned()
        .collect();
    assert_eq!(conflictos, distintos);
    // La semilla produce de todo.
    assert!(!distintos.is_empty() && fichas.len() > 20 && movimientos.len() == 12);
}
