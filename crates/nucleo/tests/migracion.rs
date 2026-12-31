//! La base de la versión 1, ya publicada, pasa a la 2 sin perder nada.

#[path = "comun/taller.rs"]
mod ayudas;
mod comun;

use std::fs;
use std::path::{Path, PathBuf};

use ayudas::{clienta, taller};
use comun::{TABLAS, filas};
use nucleo::Taller;
use nucleo::respaldo::{ResultadoImportar, exportar, importar, restaurar};
use rusqlite::Connection;
use rusqlite::types::Value;

/// Una base creada por la versión publicada (esquema 1), con datos de todo tipo.
fn base_v1(destino: &Path) {
    let origen = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/datos/base-v1.sqlite");
    fs::copy(origen, destino).unwrap();
}

fn version(ruta: &Path) -> i64 {
    Connection::open(ruta)
        .unwrap()
        .query_row("PRAGMA user_version", [], |f| f.get(0))
        .unwrap()
}

/// Todas las filas de las tablas de la versión 1.
fn contenido(ruta: &Path) -> Vec<String> {
    let conn = Connection::open(ruta).unwrap();
    let mut salida = Vec::new();
    for tabla in TABLAS
        .iter()
        .chain(&["operacion", "campo_version", "equipo"])
    {
        let mut consulta = conn
            .prepare(&format!("SELECT * FROM {tabla} ORDER BY 1, 2"))
            .unwrap();
        let columnas = consulta.column_count();
        let mut filas = consulta.query([]).unwrap();
        while let Some(fila) = filas.next().unwrap() {
            let valores: Vec<Value> = (0..columnas).map(|i| fila.get(i).unwrap()).collect();
            salida.push(format!("{tabla}: {valores:?}"));
        }
    }
    salida
}

fn punto(ruta: &Path) -> (Option<String>, i64, i64, Option<i64>) {
    Connection::open(ruta)
        .unwrap()
        .query_row(
            "SELECT espacio, generacion, desde, reemplazo FROM sincronizacion",
            [],
            |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?)),
        )
        .unwrap()
}

fn copias_en(carpeta: &Path) -> Vec<PathBuf> {
    fs::read_dir(carpeta)
        .map(|d| d.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default()
}

#[test]
fn al_abrir_una_base_de_la_version_1_se_conserva_todo_y_queda_una_copia() {
    let carpeta = tempfile::tempdir().unwrap();
    let base = carpeta.path().join("taller.db");
    base_v1(&base);
    let antes = contenido(&base);
    assert!(antes.len() > 30, "la base de ejemplo trae datos");

    let mut t = Taller::abrir(&base).unwrap();
    assert_eq!(filas(&mut t, "PRAGMA user_version"), ["user_version=2"]);
    drop(t);
    assert_eq!(contenido(&base), antes);
    assert_eq!(punto(&base), (None, 0, 0, None));

    let copias = copias_en(&carpeta.path().join("copias"));
    assert_eq!(copias.len(), 1, "{copias:?}");
    assert_eq!(version(&copias[0]), 1);
    assert_eq!(contenido(&copias[0]), antes);
    assert_eq!(
        nucleo::respaldo::copias_locales(&carpeta.path().join("copias")).len(),
        1
    );

    // Abrirla otra vez no hace otra copia.
    drop(Taller::abrir(&base).unwrap());
    assert_eq!(copias_en(&carpeta.path().join("copias")).len(), 1);
}

#[test]
fn sin_copia_no_se_migra() {
    let carpeta = tempfile::tempdir().unwrap();
    let base = carpeta.path().join("taller.db");
    base_v1(&base);
    // Un archivo donde va la carpeta: no se puede copiar.
    fs::write(carpeta.path().join("copias"), "x").unwrap();
    assert!(Taller::abrir(&base).is_err());
    assert_eq!(version(&base), 1);
}

#[test]
fn una_migracion_que_falla_no_deja_nada_a_medias() {
    let carpeta = tempfile::tempdir().unwrap();
    let base = carpeta.path().join("taller.db");
    base_v1(&base);
    Connection::open(&base)
        .unwrap()
        .execute_batch("CREATE TABLE sincronizacion (otra TEXT)")
        .unwrap();
    let antes = contenido(&base);
    assert!(Taller::abrir(&base).is_err());
    assert_eq!(version(&base), 1);
    assert_eq!(contenido(&base), antes);
}

#[test]
fn una_base_nueva_nace_con_la_fila_de_sincronizacion() {
    let mut t = taller();
    assert_eq!(
        filas(
            &mut t,
            "SELECT espacio, generacion, desde, reemplazo FROM sincronizacion"
        ),
        ["espacio=null|generacion=0|desde=0|reemplazo=null"]
    );
}

#[test]
fn las_copias_de_la_version_1_se_restauran_y_se_importan() {
    let carpeta = tempfile::tempdir().unwrap();
    let copia = carpeta.path().join("copia-v1.db");
    base_v1(&copia);
    let archivo = carpeta.path().join("v1.taller");
    exportar(&copia, &archivo, "una clave larga").unwrap();
    let copias = carpeta.path().join("copias");

    let restaurada = carpeta.path().join("restaurada.db");
    let resultado = restaurar(&copia, &restaurada, &copias).unwrap();
    assert_eq!(resultado, ResultadoImportar::Listo);
    assert_eq!(version(&restaurada), 2);
    assert_eq!(punto(&restaurada).3, None);

    let importada = carpeta.path().join("importada.db");
    let resultado = importar(&archivo, "una clave larga", &importada, &copias).unwrap();
    assert_eq!(resultado, ResultadoImportar::Listo);
    assert_eq!(version(&importada), 2);
    let t = Taller::abrir(&importada).unwrap();
    assert!(
        t.clientas("")
            .unwrap()
            .iter()
            .any(|c| c.nombre == "Ana Peñalolén")
    );
    // La copia sigue como estaba.
    assert_eq!(version(&copia), 1);
}

#[test]
fn una_copia_nunca_retoma_un_reemplazo() {
    let carpeta = tempfile::tempdir().unwrap();
    let copia = carpeta.path().join("copia.db");
    let mut t = Taller::abrir(&copia).unwrap();
    clienta(&mut t, "Ana");
    drop(t);
    Connection::open(&copia)
        .unwrap()
        .execute(
            "UPDATE sincronizacion SET espacio = 'e', generacion = 3, desde = 9, reemplazo = 4",
            [],
        )
        .unwrap();
    let base = carpeta.path().join("taller.db");
    let resultado = restaurar(&copia, &base, &carpeta.path().join("copias")).unwrap();
    assert_eq!(resultado, ResultadoImportar::Listo);
    // Se borra la fila entera: al volver a sincronizar ella elige.
    assert_eq!(punto(&base), (None, 0, 0, None));
    // Sin reemplazo a medias, el punto en que estaba se conserva.
    Connection::open(&copia)
        .unwrap()
        .execute(
            "UPDATE sincronizacion SET espacio = 'e', generacion = 3, desde = 9, reemplazo = NULL",
            [],
        )
        .unwrap();
    restaurar(&copia, &base, &carpeta.path().join("copias")).unwrap();
    assert_eq!(punto(&base), (Some("e".into()), 3, 9, None));
}
