//! La copia de `contrato/` es la fijada y no trae ninguna lista que las pruebas no conozcan.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};

fn contrato() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contrato")
}

/// Las huellas de todos los archivos bajo `carpeta`, con rutas como las de `sha256sum`.
fn huellas(carpeta: &Path, prefijo: &str, salida: &mut BTreeMap<String, String>) {
    for entrada in fs::read_dir(carpeta).unwrap() {
        let entrada = entrada.unwrap();
        let nombre = format!("{prefijo}{}", entrada.file_name().to_str().unwrap());
        if entrada.file_type().unwrap().is_dir() {
            huellas(&entrada.path(), &format!("{nombre}/"), salida);
        } else if nombre != "./HUELLA" {
            let resumen = Sha256::digest(fs::read(entrada.path()).unwrap());
            let texto = resumen.iter().map(|b| format!("{b:02x}")).collect();
            salida.insert(nombre, texto);
        }
    }
}

#[test]
fn nadie_cambio_la_copia_del_contrato() {
    let fijadas: BTreeMap<String, String> = fs::read_to_string(contrato().join("HUELLA"))
        .unwrap()
        .lines()
        .map(|linea| {
            let (huella, ruta) = linea.split_once(' ').unwrap();
            let ruta = ruta.trim_start_matches([' ', '*']);
            (ruta.to_owned(), huella.to_owned())
        })
        .collect();
    let mut actuales = BTreeMap::new();
    huellas(&contrato(), "./", &mut actuales);
    assert_eq!(actuales, fijadas, "contrato/ no coincide con HUELLA");
}

/// Cada lista de aquí la ejecuta `contrato_calculo.rs`, `contrato_mezcla.rs` o
/// `contrato_sincronizacion.rs`.
#[test]
fn no_hay_archivos_ni_listas_sin_ejecutar() {
    let conocidas: &[(&str, &[&str])] = &[
        (
            "calculo.json",
            &[
                "anticipo_sugerido",
                "confirmaciones",
                "conflicto",
                "costo_actual",
                "costo_fijado",
                "costo_materiales",
                "costo_recuperado",
                "destinos_posibles",
                "ganancia_por_hora",
                "marcas",
                "precio_sugerido",
                "precio_total",
                "redondeo",
                "revisar",
            ],
        ),
        ("ganancia.json", &["ganancia"]),
        ("identificadores.json", &["espacio", "reloj", "uuid5"]),
        ("mezcla.json", &["mezcla"]),
        (
            "sincronizacion.json",
            &[
                "cifrado",
                "codigos",
                "codigos_invalidos",
                "descifrado_falla",
                "huella",
            ],
        ),
        ("texto.json", &["cantidad", "pesos"]),
    ];
    let casos = contrato().join("casos");
    let mut archivos: Vec<String> = fs::read_dir(&casos)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    archivos.sort();
    assert_eq!(
        archivos,
        conocidas.iter().map(|(a, _)| *a).collect::<Vec<_>>()
    );
    for (archivo, listas) in conocidas {
        let texto = fs::read_to_string(casos.join(archivo)).unwrap();
        let raiz: Value = serde_json::from_str(&texto).unwrap();
        let mut claves: Vec<&str> = raiz
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        claves.sort_unstable();
        assert_eq!(&claves, listas, "{archivo}");
    }
    assert_eq!(
        fs::read_to_string(contrato().join("VERSION"))
            .unwrap()
            .trim(),
        "1"
    );
}
