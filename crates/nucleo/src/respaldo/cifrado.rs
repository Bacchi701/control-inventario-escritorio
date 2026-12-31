//! El archivo con contraseña, igual en las dos apps: `TALLER1`, sal de 16 bytes,
//! iteraciones (u32 big-endian), nonce de 12 bytes y AES-256-GCM del SQLite, con la
//! cabecera como dato autenticado. La clave sale de PBKDF2-HMAC-SHA256.

use std::fs;
use std::ops::RangeInclusive;
use std::path::Path;
use std::time::Duration;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use pbkdf2::sha2::Sha256;
use rusqlite::{Connection, OpenFlags};
use zeroize::Zeroizing;

use super::diario::copiar_y_comprobar;
use super::reemplazo::reemplazar;
use super::{ResultadoImportar, Temporal, con_sufijo, escribir};
use crate::error::{Error, Result};

const MARCA: &[u8] = b"TALLER1";
const SAL: usize = 16;
const NONCE: usize = 12;
const CABECERA: usize = MARCA.len() + SAL + 4 + NONCE;
const ITERACIONES: u32 = 600_000;
/// Fuera de aquí el archivo no es nuestro, o congelaría la app.
const ACEPTADAS: RangeInclusive<u32> = 100_000..=5_000_000;

fn cifrador(contrasena: &str, sal: &[u8], iteraciones: u32) -> Result<Aes256Gcm> {
    let mut clave = Zeroizing::new([0_u8; 32]);
    pbkdf2::pbkdf2_hmac::<Sha256>(contrasena.as_bytes(), sal, iteraciones, &mut *clave);
    Aes256Gcm::new_from_slice(&*clave).map_err(|_| Error::Cifrado)
}

/// Escribe en `destino` una copia cifrada de la base, que puede estar en uso.
pub fn exportar(base: &Path, destino: &Path, contrasena: &str) -> Result<()> {
    // La copia sin cifrar queda junto a la base, nunca en la carpeta de destino.
    let temporal = Temporal::nuevo(con_sufijo(base, ".exportar"))?;
    let conn = Connection::open_with_flags(base, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    copiar_y_comprobar(&conn, &temporal.0)?;
    let datos = Zeroizing::new(fs::read(&temporal.0)?);

    let mut cabecera = [0_u8; CABECERA];
    let (marca, resto) = cabecera.split_at_mut(MARCA.len());
    marca.copy_from_slice(MARCA);
    let (sal, resto) = resto.split_at_mut(SAL);
    let (iteraciones, nonce) = resto.split_at_mut(4);
    getrandom::fill(sal).map_err(|_| Error::Cifrado)?;
    getrandom::fill(nonce).map_err(|_| Error::Cifrado)?;
    iteraciones.copy_from_slice(&ITERACIONES.to_be_bytes());

    let nonce = Nonce::try_from(&*nonce).map_err(|_| Error::Cifrado)?;
    let cifrado = cifrador(contrasena, sal, ITERACIONES)?
        .encrypt(
            &nonce,
            Payload {
                msg: &datos,
                aad: &cabecera,
            },
        )
        .map_err(|_| Error::Cifrado)?;
    escribir(destino, &[&cabecera, &cifrado])
}

struct Partes<'a> {
    cabecera: &'a [u8],
    sal: &'a [u8],
    iteraciones: u32,
    nonce: &'a [u8],
    cifrado: &'a [u8],
}

/// `None` si la cabecera no es de un respaldo.
fn partes(archivo: &[u8]) -> Option<Partes<'_>> {
    let (cabecera, cifrado) = archivo.split_at_checked(CABECERA)?;
    let resto = cabecera.strip_prefix(MARCA)?;
    let (sal, resto) = resto.split_at_checked(SAL)?;
    let (iteraciones, nonce) = resto.split_at_checked(4)?;
    let iteraciones = u32::from_be_bytes(iteraciones.try_into().ok()?);
    ACEPTADAS.contains(&iteraciones).then_some(Partes {
        cabecera,
        sal,
        iteraciones,
        nonce,
        cifrado,
    })
}

/// Reemplaza la base por la del respaldo, que nadie puede tener abierta. Antes guarda una
/// copia de la actual en `carpeta_copias`; si algo falla, la actual queda como estaba.
///
/// Una contraseña equivocada y un archivo alterado dan lo mismo,
/// `ContrasenaIncorrecta`: el texto para ella debe decir ambas posibilidades.
pub fn importar(
    origen: &Path,
    contrasena: &str,
    base: &Path,
    carpeta_copias: &Path,
) -> Result<ResultadoImportar> {
    let archivo = fs::read(origen)?;
    let Some(Partes {
        cabecera,
        sal,
        iteraciones,
        nonce,
        cifrado,
    }) = partes(&archivo)
    else {
        return Ok(ResultadoImportar::ArchivoDanado);
    };
    let nonce = Nonce::try_from(nonce).map_err(|_| Error::Cifrado)?;
    let abierto = cifrador(contrasena, sal, iteraciones)?.decrypt(
        &nonce,
        Payload {
            msg: cifrado,
            aad: cabecera,
        },
    );
    match abierto {
        Ok(datos) => reemplazar(&Zeroizing::new(datos), base, carpeta_copias),
        Err(_) => Ok(ResultadoImportar::ContrasenaIncorrecta),
    }
}
