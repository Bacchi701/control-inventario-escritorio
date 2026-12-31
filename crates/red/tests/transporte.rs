//! El transporte contra un servidor de mentira en este mismo computador.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use nucleo::sincronizacion::{Metodo, SinRed, Transporte};
use red::{Red, TOPE_RESPUESTA};

/// La petición entera: encabezados y el cuerpo que anuncian.
fn leer(conexion: &mut TcpStream) -> String {
    let mut datos = Vec::new();
    let mut parte = [0; 4096];
    loop {
        let n = conexion.read(&mut parte).unwrap_or(0);
        datos.extend_from_slice(&parte[..n]);
        let texto = String::from_utf8_lossy(&datos);
        if let Some((encabezados, cuerpo)) = texto.split_once("\r\n\r\n") {
            let largo = encabezados
                .lines()
                .filter_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(str::to_owned)
                })
                .find_map(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if cuerpo.len() >= largo {
                return texto.into_owned();
            }
        }
        if n == 0 {
            return texto.into_owned();
        }
    }
}

/// Atiende una conexión con esa respuesta y devuelve lo que le llegó.
fn servidor(respuesta: Vec<u8>) -> (String, mpsc::Receiver<String>) {
    let escucha = TcpListener::bind("127.0.0.1:0").unwrap();
    let direccion = format!("http://127.0.0.1:{}", escucha.local_addr().unwrap().port());
    let (enviar, recibir) = mpsc::channel();
    thread::spawn(move || {
        let (mut conexion, _) = escucha.accept().unwrap();
        enviar.send(leer(&mut conexion)).unwrap();
        let _ = conexion.write_all(&respuesta);
    });
    (direccion, recibir)
}

fn http(estado: &str, extra: &str, cuerpo: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {estado}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
        cuerpo.len()
    )
    .into_bytes()
}

#[test]
fn lleva_la_llave_y_el_cuerpo_y_trae_tambien_los_errores() {
    let (direccion, llegado) = servidor(http("409 Conflict", "", r#"{"error":"reemplazo"}"#));
    let r = Red::new()
        .pedir(
            Metodo::Post,
            &format!("{direccion}/v1/operaciones"),
            Some("Bearer credencial.secreto"),
            Some(br#"{"a":1}"#),
        )
        .unwrap();
    assert_eq!(
        (r.estado, r.cuerpo.as_slice()),
        (409, &br#"{"error":"reemplazo"}"#[..])
    );
    let visto = llegado.recv().unwrap();
    assert!(
        visto.starts_with("POST /v1/operaciones HTTP/1.1"),
        "{visto}"
    );
    assert!(
        visto
            .to_ascii_lowercase()
            .contains("authorization: bearer credencial.secreto")
    );
    assert!(
        visto
            .to_ascii_lowercase()
            .contains("content-type: application/json")
    );
    assert!(visto.ends_with(r#"{"a":1}"#));
}

#[test]
fn get_con_consulta_y_delete_sin_cuerpo() {
    for (metodo, verbo) in [(Metodo::Get, "GET"), (Metodo::Delete, "DELETE")] {
        let (direccion, llegado) = servidor(http("204 No Content", "", ""));
        let r = Red::new()
            .pedir(metodo, &format!("{direccion}/v1/x?desde=0"), None, None)
            .unwrap();
        assert_eq!((r.estado, r.cuerpo.len()), (204, 0));
        let visto = llegado.recv().unwrap();
        assert!(
            visto.starts_with(&format!("{verbo} /v1/x?desde=0 HTTP/1.1")),
            "{visto}"
        );
        assert!(!visto.to_ascii_lowercase().contains("authorization"));
    }
}

#[test]
fn no_sigue_redirecciones() {
    let (destino, llegado_al_destino) = servidor(http("200 OK", "", "no"));
    let extra = format!("Location: {destino}/otra\r\n");
    let (direccion, _llegado) = servidor(http("307 Temporary Redirect", &extra, ""));
    let r = Red::new()
        .pedir(Metodo::Get, &direccion, Some("Bearer a.b"), None)
        .unwrap();
    assert_eq!(r.estado, 307);
    assert!(
        llegado_al_destino
            .recv_timeout(Duration::from_millis(300))
            .is_err()
    );
}

#[test]
fn una_respuesta_demasiado_grande_se_descarta() {
    let grande = "a".repeat(usize::try_from(TOPE_RESPUESTA).unwrap() + 1);
    let (direccion, _llegado) = servidor(http("200 OK", "", &grande));
    let r = Red::new().pedir(Metodo::Get, &direccion, None, None);
    assert_eq!(r, Err(SinRed));
    let justa = "a".repeat(usize::try_from(TOPE_RESPUESTA).unwrap());
    let (direccion, _llegado) = servidor(http("200 OK", "", &justa));
    let r = Red::new()
        .pedir(Metodo::Get, &direccion, None, None)
        .unwrap();
    assert_eq!(r.cuerpo.len(), justa.len());
}

#[test]
fn una_respuesta_cortada_o_que_no_llega_es_sin_red() {
    let (direccion, _llegado) =
        servidor(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npoco".to_vec());
    assert_eq!(
        Red::new().pedir(Metodo::Get, &direccion, None, None),
        Err(SinRed)
    );

    let escucha = TcpListener::bind("127.0.0.1:0").unwrap();
    let puerto = escucha.local_addr().unwrap().port();
    let mudo = thread::spawn(move || {
        let (conexion, _) = escucha.accept().unwrap();
        thread::sleep(Duration::from_secs(3));
        drop(conexion);
    });
    let red = Red::con_espera(Duration::from_millis(500));
    let antes = std::time::Instant::now();
    let r = red.pedir(
        Metodo::Get,
        &format!("http://127.0.0.1:{puerto}"),
        None,
        None,
    );
    assert_eq!(r, Err(SinRed));
    assert!(antes.elapsed() < Duration::from_secs(2));
    mudo.join().unwrap();
}

#[test]
fn https_habla_tls() {
    let escucha = TcpListener::bind("127.0.0.1:0").unwrap();
    let puerto = escucha.local_addr().unwrap().port();
    let primero = thread::spawn(move || {
        let (mut conexion, _) = escucha.accept().unwrap();
        let mut byte = [0];
        conexion.read_exact(&mut byte).unwrap();
        byte[0]
    });
    let r = Red::new().pedir(
        Metodo::Get,
        &format!("https://127.0.0.1:{puerto}"),
        Some("Bearer a.b"),
        None,
    );
    assert_eq!(r, Err(SinRed));
    // Un registro de saludo de TLS, no texto a la vista.
    assert_eq!(primero.join().unwrap(), 0x16);
}

#[test]
fn http_solo_hacia_este_computador_y_en_compilaciones_de_prueba() {
    let escucha = TcpListener::bind("127.0.0.1:0").unwrap();
    escucha.set_nonblocking(true).unwrap();
    let puerto = escucha.local_addr().unwrap().port();
    for url in [
        format!("http://localhost@127.0.0.1:{puerto}/"),
        format!("http://127.0.0.2:{puerto}/"),
        format!("ftp://127.0.0.1:{puerto}/"),
        "http://192.0.2.1/".to_owned(),
    ] {
        assert_eq!(
            Red::new().pedir(Metodo::Get, &url, Some("Bearer a.b"), None),
            Err(SinRed),
            "{url}"
        );
    }
    assert!(escucha.accept().is_err(), "llegó a conectarse");
}
