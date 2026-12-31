//! AES-256-GCM con la clave del espacio (§2) y las huellas de los secretos (§1).

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use pbkdf2::sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::error::{Error, Result};

const NONCE: usize = 12;

/// SHA-256 en hexadecimal minúsculo del texto de un secreto.
pub fn huella(texto: &str) -> String {
    Sha256::digest(texto.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn a_base64(datos: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(datos)
}

/// Sin relleno y en su única forma: nada de `=` ni de bits sobrantes.
pub(crate) fn de_base64(texto: &str) -> Option<Zeroizing<Vec<u8>>> {
    URL_SAFE_NO_PAD.decode(texto).ok().map(Zeroizing::new)
}

/// Del generador criptográfico del sistema.
pub(crate) fn al_azar<const N: usize>() -> Result<Zeroizing<[u8; N]>> {
    let mut datos = Zeroizing::new([0_u8; N]);
    getrandom::fill(&mut *datos).map_err(|_| Error::Cifrado)?;
    Ok(datos)
}

/// 32 bytes al azar escritos en base64url: claves, secretos, invitaciones y códigos.
pub(crate) fn secreto() -> Result<Zeroizing<String>> {
    Ok(Zeroizing::new(a_base64(&*al_azar::<32>()?)))
}

/// La clave tal como se guarda, de vuelta a sus bytes.
pub(crate) fn clave_de(texto: &str) -> Option<Zeroizing<[u8; 32]>> {
    let datos = de_base64(texto)?;
    let mut clave = Zeroizing::new([0_u8; 32]);
    if datos.len() != clave.len() {
        return None;
    }
    clave.copy_from_slice(&datos);
    Some(clave)
}

/// `base64url(nonce ‖ texto cifrado ‖ etiqueta)` con el nonce dado, para los casos del
/// contrato. La app usa siempre uno al azar (`cifrar`).
pub fn cifrar_con(
    clave: &[u8; 32],
    nonce: &[u8; NONCE],
    autenticado: &str,
    claro: &[u8],
) -> Result<String> {
    let cifrador = Aes256Gcm::new_from_slice(clave).map_err(|_| Error::Cifrado)?;
    let cifrado = cifrador
        .encrypt(
            &Nonce::try_from(&nonce[..]).map_err(|_| Error::Cifrado)?,
            Payload {
                msg: claro,
                aad: autenticado.as_bytes(),
            },
        )
        .map_err(|_| Error::Cifrado)?;
    Ok(a_base64(&[&nonce[..], &cifrado].concat()))
}

pub(crate) fn cifrar(clave: &[u8; 32], autenticado: &str, claro: &[u8]) -> Result<String> {
    cifrar_con(clave, &*al_azar::<NONCE>()?, autenticado, claro)
}

/// `None` si la clave, los datos autenticados o el texto cifrado no calzan.
pub fn descifrar(clave: &[u8; 32], autenticado: &str, cifrado: &str) -> Option<Zeroizing<Vec<u8>>> {
    let datos = de_base64(cifrado)?;
    let (nonce, resto) = datos.split_at_checked(NONCE)?;
    let cifrador = Aes256Gcm::new_from_slice(clave).ok()?;
    cifrador
        .decrypt(
            &Nonce::try_from(nonce).ok()?,
            Payload {
                msg: resto,
                aad: autenticado.as_bytes(),
            },
        )
        .ok()
        .map(Zeroizing::new)
}

pub(crate) fn autenticado_operacion(espacio: &str, op_id: &str) -> String {
    format!("taller|1|op|{espacio}|{op_id}")
}

pub(crate) fn autenticado_equipo(espacio: &str, credencial: &str) -> String {
    format!("taller|1|equipo|{espacio}|{credencial}")
}
