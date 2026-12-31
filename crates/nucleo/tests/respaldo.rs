//! Copias diarias, respaldo con contraseña, restauración y CSV.

#[path = "comun/taller.rs"]
mod ayudas;

use std::fs;
use std::path::{Path, PathBuf};

use ayudas::*;
use chrono::Days;
use nucleo::respaldo::*;
use nucleo::{Error, Taller};
use rusqlite::Connection;

const CLAVE: &str = "tijeras y tiza";

struct Sitio {
    carpeta: tempfile::TempDir,
}

impl Sitio {
    fn new() -> Sitio {
        Sitio {
            carpeta: tempfile::tempdir().unwrap(),
        }
    }

    fn ruta(&self, nombre: &str) -> PathBuf {
        self.carpeta.path().join(nombre)
    }

    /// Una base cerrada con una clienta de ese nombre.
    fn base(&self, archivo: &str, nombre: &str) -> PathBuf {
        let ruta = self.ruta(archivo);
        let mut t = Taller::abrir(&ruta).unwrap();
        clienta(&mut t, nombre);
        ruta
    }
}

fn clientas(ruta: &Path) -> Vec<String> {
    let t = Taller::abrir(ruta).unwrap();
    t.clientas("")
        .unwrap()
        .into_iter()
        .map(|c| c.nombre)
        .collect()
}

fn equipo(ruta: &Path) -> (String, String) {
    Connection::open(ruta)
        .unwrap()
        .query_row("SELECT id, ultimo_reloj FROM equipo", [], |f| {
            Ok((f.get(0)?, f.get(1)?))
        })
        .unwrap()
}

fn anteriores(carpeta: &Path) -> Vec<PathBuf> {
    fs::read_dir(carpeta)
        .map(|d| d.map(|e| e.unwrap().path()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            let nombre = p.file_name().unwrap().to_str().unwrap();
            nombre.starts_with("antes-de-importar-") && nombre.ends_with(".db")
        })
        .collect()
}

#[test]
fn una_copia_por_dia_y_se_conservan_14() {
    let s = Sitio::new();
    let copias_en = s.ruta("copias");
    assert_eq!(ultima_copia(&copias_en), None);
    let mut t = Taller::abrir(&s.ruta("taller.db")).unwrap();
    clienta(&mut t, "Ana");
    for n in 0..16 {
        let hoy = dia("2026-03-01").checked_add_days(Days::new(n)).unwrap();
        assert!(t.respaldo_diario(&copias_en, hoy).unwrap());
        assert!(!t.respaldo_diario(&copias_en, hoy).unwrap());
    }
    let lista = copias(&copias_en);
    assert_eq!(lista.len(), 14);
    assert_eq!(lista[13].0, dia("2026-03-03"));
    assert_eq!(ultima_copia(&copias_en), Some(dia("2026-03-16")));
    assert_eq!(fs::read_dir(&copias_en).unwrap().count(), 14);
    assert_eq!(clientas(&lista[0].1), ["Ana"]);

    // Una copia que falla no borra las anteriores: el temporal está ocupado.
    fs::create_dir(copias_en.join("taller-2026-03-17.db.tmp")).unwrap();
    assert!(t.respaldo_diario(&copias_en, dia("2026-03-17")).is_err());
    assert_eq!(copias(&copias_en), lista);
}

#[test]
fn exportar_e_importar_reemplaza_los_datos_y_guarda_los_de_antes() {
    let s = Sitio::new();
    let origen = s.base("origen.db", "Ana");
    let archivo = s.ruta("respaldo.taller");
    exportar(&origen, &archivo, CLAVE).unwrap();
    let cifrado = fs::read(&archivo).unwrap();
    assert!(cifrado.starts_with(b"TALLER1"));
    assert_eq!(cifrado[23..27], 600_000_u32.to_be_bytes());
    assert!(!cifrado.windows(3).any(|v| v == b"Ana"));

    let base = s.base("taller.db", "Eva");
    let (equipo_antes, reloj_antes) = equipo(&base);
    let copias_en = s.ruta("copias");
    let r = importar(&archivo, CLAVE, &base, &copias_en).unwrap();
    assert_eq!(r, ResultadoImportar::Listo);
    let (equipo_despues, reloj_despues) = equipo(&base);
    assert!(equipo_despues != equipo_antes && equipo_despues != equipo(&origen).0);
    // El reloj no retrocede respecto de lo que había aquí.
    assert_eq!(reloj_despues, reloj_antes);
    assert_eq!(clientas(&base), ["Ana"]);
    let guardadas = anteriores(&copias_en);
    assert_eq!(guardadas.len(), 1);
    assert_eq!(clientas(&guardadas[0]), ["Eva"]);
    assert!(copias(&copias_en).is_empty());
    for sobra in [
        "taller.db.importar",
        "origen.db.exportar",
        "respaldo.taller.tmp",
    ] {
        assert!(!s.ruta(sobra).exists(), "{sobra}");
    }
}

#[test]
fn lo_que_no_sirve_deja_los_datos_como_estaban() {
    let s = Sitio::new();
    let origen = s.base("origen.db", "Ana");
    let archivo = s.ruta("respaldo.taller");
    exportar(&origen, &archivo, CLAVE).unwrap();
    let bueno = fs::read(&archivo).unwrap();
    let base = s.base("taller.db", "Eva");
    let antes = fs::read(&base).unwrap();
    let copias_en = s.ruta("copias");

    let probar = |bytes: &[u8], clave: &str| {
        let ruta = s.ruta("malo.taller");
        fs::write(&ruta, bytes).unwrap();
        importar(&ruta, clave, &base, &copias_en).unwrap()
    };
    use ResultadoImportar::*;
    assert_eq!(probar(&bueno, "otra"), ContrasenaIncorrecta);
    let mut cambiado = bueno.clone();
    *cambiado.last_mut().unwrap() ^= 1;
    assert_eq!(probar(&cambiado, CLAVE), ContrasenaIncorrecta);
    assert_eq!(
        probar(&bueno[..bueno.len() - 100], CLAVE),
        ContrasenaIncorrecta
    );
    assert_eq!(probar(&bueno[..30], CLAVE), ArchivoDanado);
    assert_eq!(probar(b"cualquier cosa", CLAVE), ArchivoDanado);
    // Unas iteraciones absurdas se rechazan sin calcularlas.
    let mut lento = bueno.clone();
    lento[23..27].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(probar(&lento, CLAVE), ArchivoDanado);

    // Una copia diaria que no es una base.
    let basura = s.ruta("basura.db");
    fs::write(&basura, "no es una base\n".repeat(200)).unwrap();
    assert_eq!(
        restaurar(&basura, &base, &copias_en).unwrap(),
        ArchivoDanado
    );

    assert_eq!(fs::read(&base).unwrap(), antes);
    assert!(anteriores(&copias_en).is_empty());
    assert!(importar(&s.ruta("no existe"), CLAVE, &base, &copias_en).is_err());
}

#[test]
fn reconoce_los_datos_de_otra_app_y_de_una_version_mas_nueva() {
    let s = Sitio::new();
    let base = s.base("taller.db", "Eva");
    let copias_en = s.ruta("copias");
    let importado = |otra: &Path| {
        let archivo = s.ruta("otro.taller");
        exportar(otra, &archivo, CLAVE).unwrap();
        importar(&archivo, CLAVE, &base, &copias_en).unwrap()
    };

    let celular = s.ruta("celular.db");
    Connection::open(&celular)
        .unwrap()
        .execute_batch("CREATE TABLE room_master_table (id INTEGER); PRAGMA user_version = 1;")
        .unwrap();
    assert_eq!(importado(&celular), ResultadoImportar::DeOtraApp);

    let nueva = s.base("nueva.db", "Ana");
    Connection::open(&nueva)
        .unwrap()
        .pragma_update(None, "user_version", 3)
        .unwrap();
    assert_eq!(importado(&nueva), ResultadoImportar::VersionNueva);
    assert_eq!(clientas(&base), ["Eva"]);
}

#[test]
fn no_se_reemplaza_una_base_abierta() {
    let s = Sitio::new();
    let copia = s.base("copia.db", "Ana");
    let base = s.ruta("taller.db");
    let mut abierta = Taller::abrir(&base).unwrap();
    clienta(&mut abierta, "Eva");
    assert!(matches!(
        restaurar(&copia, &base, &s.ruta("copias")),
        Err(Error::BaseEnUso)
    ));
    clienta(&mut abierta, "Rosa");
    drop(abierta);
    assert_eq!(clientas(&base), ["Eva", "Rosa"]);
}

#[test]
fn lo_que_estaba_en_el_wal_queda_en_la_copia_de_antes() {
    let s = Sitio::new();
    let copia = s.base("copia.db", "Ana");
    // Los archivos tal como quedan si la app se corta: los datos solo en el `-wal`.
    let viva = s.ruta("viva.db");
    let mut abierta = Taller::abrir(&viva).unwrap();
    clienta(&mut abierta, "Eva");
    let base = s.ruta("taller.db");
    fs::copy(&viva, &base).unwrap();
    fs::copy(s.ruta("viva.db-wal"), s.ruta("taller.db-wal")).unwrap();
    drop(abierta);

    let copias_en = s.ruta("copias");
    assert_eq!(
        restaurar(&copia, &base, &copias_en).unwrap(),
        ResultadoImportar::Listo
    );
    assert!(!s.ruta("taller.db-wal").exists());
    assert_eq!(clientas(&base), ["Ana"]);
    assert_eq!(clientas(&anteriores(&copias_en)[0]), ["Eva"]);
}

#[test]
fn una_base_danada_se_puede_restaurar_y_se_guarda_igual() {
    let s = Sitio::new();
    let mut t = Taller::abrir(&s.ruta("origen.db")).unwrap();
    clienta(&mut t, "Ana");
    let copias_en = s.ruta("copias");
    t.respaldo_diario(&copias_en, dia("2026-03-01")).unwrap();
    let base = s.ruta("taller.db");
    let rota = "esto no es una base de datos\n".repeat(100);
    fs::write(&base, &rota).unwrap();
    fs::write(s.ruta("taller.db-wal"), "resto").unwrap();

    let copia = copias(&copias_en).remove(0).1;
    assert_eq!(
        restaurar(&copia, &base, &copias_en).unwrap(),
        ResultadoImportar::Listo
    );
    assert_eq!(clientas(&base), ["Ana"]);
    let guardada = anteriores(&copias_en).remove(0);
    assert_eq!(fs::read_to_string(guardada).unwrap(), rota);
}

#[test]
fn csv_para_la_planilla() {
    let s = Sitio::new();
    let mut t = taller();
    let ana = nucleo::repos::Clienta {
        id: id(),
        nombre: "=1+1".into(),
        telefono: "+56 9 1234".into(),
        notas: "dice \"hola\"; y\nchao".into(),
        ..Default::default()
    };
    t.guardar_clienta(&ana).unwrap();
    let tela = material(&mut t, "-Tela");
    comprar(&mut t, &tela, 1_500, 3_000, "2026-03-01");
    t.merma(&id(), &tela, 500, dia("2026-03-02"), "@casa")
        .unwrap();

    let escrito = |t: &Taller, tabla: TablaCsv| {
        let ruta = s.ruta("tabla.csv");
        t.csv(&ruta, tabla).unwrap();
        let texto = fs::read_to_string(&ruta).unwrap();
        texto.strip_prefix('\u{feff}').expect("sin BOM").to_owned()
    };
    let clientas = escrito(&t, TablaCsv::Clientas);
    assert!(clientas.starts_with("Nombre;Teléfono;Medidas;"));
    assert!(clientas.contains("'=1+1;'+56 9 1234;;\"dice \"\"hola\"\"; y\nchao\";no;0;0\r\n"));
    let stock = escrito(&t, TablaCsv::MovimientosStock);
    assert!(
        stock.contains("2026-03-02;'-Tela;Merma;-0,5;m;1000;;'@casa\r\n"),
        "{stock}"
    );
    assert!(escrito(&t, TablaCsv::Inventario).contains("'-Tela;Material;m;1;0;1;0;0;no"));
    assert!(escrito(&t, TablaCsv::MovimientosDinero).contains("2026-03-01;Compra;3000;;\r\n"));
    assert_eq!(escrito(&t, TablaCsv::Pedidos).lines().count(), 1);
}

#[test]
fn un_primer_arranque_cortado_no_deja_los_datos_como_danados() {
    let s = Sitio::new();
    let base = s.ruta("taller.db");
    // Impide la primera escritura, como un disco lleno.
    fs::create_dir(s.ruta("taller.db-journal")).unwrap();
    // Falle o no este arranque, el siguiente tiene que abrir.
    let _ = Taller::abrir(&base);
    fs::remove_dir(s.ruta("taller.db-journal")).unwrap();
    Taller::abrir(&base).unwrap();
}

/// Una copia alterada con `sql` se rechaza así y los datos no cambian.
fn alterada(sql: &str, esperado: ResultadoImportar) {
    let s = Sitio::new();
    let copia = s.base("copia.db", "Ana");
    let conn = Connection::open(&copia).unwrap();
    conn.execute_batch(sql).unwrap();
    conn.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))
        .unwrap();
    drop(conn);
    let base = s.base("taller.db", "Eva");
    let copias_en = s.ruta("copias");
    assert_eq!(
        restaurar(&copia, &base, &copias_en).unwrap(),
        esperado,
        "{sql}"
    );
    assert_eq!(clientas(&base), ["Eva"]);
    assert!(anteriores(&copias_en).is_empty(), "{sql}");
}

#[test]
fn una_vista_cambiada_no_es_de_taller() {
    alterada(
        "DROP VIEW stock_vigente; CREATE VIEW stock_vigente AS SELECT m.* FROM mov_stock m;",
        ResultadoImportar::DeOtraApp,
    );
}

#[test]
fn lo_que_no_se_podria_abrir_no_reemplaza_a_los_datos() {
    for sql in [
        "DELETE FROM equipo",
        "INSERT INTO operacion (op_id, tabla, id_fila, reloj, contenido, aplicada, recibida_en)
         VALUES ('x', '', '', '', x'00', 0, 0)",
        "UPDATE equipo SET ultimo_reloj = '9999999999999-ffff-aaaaaaaa-0000-7000-8000-000000000001'",
        "UPDATE equipo SET ultimo_reloj = 'mañana'",
    ] {
        alterada(sql, ResultadoImportar::ArchivoDanado);
    }
}

#[test]
fn con_la_base_vacia_el_wal_queda_en_la_copia_de_antes() {
    let s = Sitio::new();
    let copia = s.base("copia.db", "Ana");
    let viva = s.ruta("viva.db");
    let mut abierta = Taller::abrir(&viva).unwrap();
    clienta(&mut abierta, "Eva");
    let wal = fs::read(s.ruta("viva.db-wal")).unwrap();
    drop(abierta);
    let base = s.ruta("taller.db");
    fs::write(&base, "").unwrap();
    fs::write(s.ruta("taller.db-wal"), &wal).unwrap();

    let copias_en = s.ruta("copias");
    assert_eq!(
        restaurar(&copia, &base, &copias_en).unwrap(),
        ResultadoImportar::Listo
    );
    let mut guardada = anteriores(&copias_en).remove(0).into_os_string();
    guardada.push("-wal");
    assert_eq!(fs::read(guardada).unwrap(), wal);
}
