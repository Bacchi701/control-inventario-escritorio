//! Todos los casos de `contrato/casos/sincronizacion.json`.

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use nucleo::sincronizacion::{Codigo, cifrar_con, descifrar, huella};
use serde_json::{Value, json};

fn casos() -> Value {
    let ruta =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contrato/casos/sincronizacion.json");
    serde_json::from_str(&std::fs::read_to_string(ruta).unwrap()).unwrap()
}

fn lista(nombre: &str) -> Vec<Value> {
    let lista = casos()[nombre].as_array().unwrap().clone();
    assert!(!lista.is_empty(), "{nombre}");
    lista
}

fn texto<'a>(caso: &'a Value, campo: &str) -> &'a str {
    caso[campo].as_str().unwrap()
}

fn bytes<const N: usize>(base64: &str) -> [u8; N] {
    URL_SAFE_NO_PAD.decode(base64).unwrap().try_into().unwrap()
}

#[test]
fn no_hay_listas_sin_ejecutar() {
    let casos = casos();
    let mut listas: Vec<&str> = casos
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    listas.sort_unstable();
    assert_eq!(
        listas,
        [
            "cifrado",
            "codigos",
            "codigos_invalidos",
            "descifrado_falla",
            "huella"
        ]
    );
}

#[test]
fn huellas() {
    for caso in lista("huella") {
        assert_eq!(huella(texto(&caso, "texto")), texto(&caso, "huella"));
    }
}

#[test]
fn cifrado_y_descifrado() {
    for caso in lista("cifrado") {
        let clave = bytes::<32>(texto(&caso, "clave"));
        let nonce = bytes::<12>(texto(&caso, "nonce"));
        let autenticado = texto(&caso, "autenticado");
        let claro = texto(&caso, "claro").as_bytes();
        let cifrado = cifrar_con(&clave, &nonce, autenticado, claro).unwrap();
        assert_eq!(cifrado, texto(&caso, "cifrado"), "{}", caso["nombre"]);
        let abierto = descifrar(&clave, autenticado, &cifrado).unwrap();
        assert_eq!(&abierto[..], claro);
    }
}

#[test]
fn lo_alterado_no_se_descifra() {
    for caso in lista("descifrado_falla") {
        let clave = bytes::<32>(texto(&caso, "clave"));
        let abierto = descifrar(&clave, texto(&caso, "autenticado"), texto(&caso, "cifrado"));
        assert!(abierto.is_none(), "{}", caso["nombre"]);
    }
}

#[test]
fn codigos_validos() {
    for caso in lista("codigos") {
        let escrito = texto(&caso, "codigo");
        let codigo = Codigo::leer(escrito).unwrap_or_else(|| panic!("{escrito}"));
        let leido = match &codigo {
            Codigo::Vincular {
                direccion,
                espacio,
                clave,
                invitacion,
            } => json!({"t": "v", "u": direccion, "e": espacio, "k": clave, "i": invitacion}),
            Codigo::Recuperar {
                direccion,
                espacio,
                clave,
                recuperacion,
            } => json!({"t": "r", "u": direccion, "e": espacio, "k": clave, "r": recuperacion}),
            Codigo::Activar {
                direccion,
                instalacion,
            } => json!({"t": "a", "u": direccion, "c": instalacion}),
        };
        assert_eq!(leido, caso["contenido"]);
        // Al escribirlo sale igual, sin los espacios que traía.
        let limpio: String = escrito.chars().filter(|c| !c.is_whitespace()).collect();
        assert_eq!(*codigo.escribir(), limpio);
    }
}

#[test]
fn codigos_rechazados() {
    for caso in lista("codigos_invalidos") {
        let escrito = caso.as_str().unwrap();
        assert!(Codigo::leer(escrito).is_none(), "{escrito}");
    }
}

#[test]
fn http_solo_hacia_este_equipo_y_solo_en_compilaciones_de_prueba() {
    let activar = |direccion: &str| {
        Codigo::Activar {
            direccion: direccion.into(),
            instalacion: "x".into(),
        }
        .escribir()
    };
    for vale in ["http://127.0.0.1:8787", "http://localhost", "https://a.b/c"] {
        assert_eq!(
            Codigo::leer(&activar(vale)).is_some(),
            vale.starts_with("https") || cfg!(debug_assertions),
            "{vale}"
        );
    }
    for no in [
        "http://127.0.0.1.evil.com",
        "http://localhost@evil.com",
        "http://localhost:80@evil.com",
        "http://10.0.0.1",
        "https://",
        "https://usuario@a.b",
        "https://a.b?x=1",
        "https://a.b#x",
        "https://a b",
        "ftp://a.b",
    ] {
        assert!(Codigo::leer(&activar(no)).is_none(), "{no}");
    }
}

#[test]
fn un_codigo_nunca_muestra_sus_secretos() {
    for caso in lista("codigos") {
        let codigo = Codigo::leer(texto(&caso, "codigo")).unwrap();
        let visto = format!("{codigo:?}");
        for campo in ["k", "i", "r", "c"] {
            if let Some(secreto) = caso["contenido"][campo].as_str() {
                assert!(!visto.contains(secreto), "{visto}");
            }
        }
    }
}
