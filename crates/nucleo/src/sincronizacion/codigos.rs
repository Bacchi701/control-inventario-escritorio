//! Los códigos que se leen con la cámara o se pegan (§3).

use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use super::cifrado::{a_base64, clave_de, de_base64};

const PREFIJO: &str = "taller:1:";
/// Muy por encima de cualquier código real.
const LARGO_MAXIMO: usize = 4_000;

/// Un código ya comprobado. Sus secretos no salen al imprimirlo y se borran de memoria.
#[derive(Clone, PartialEq, Eq)]
pub enum Codigo {
    Vincular {
        direccion: String,
        espacio: String,
        clave: String,
        invitacion: String,
    },
    Recuperar {
        direccion: String,
        espacio: String,
        clave: String,
        recuperacion: String,
    },
    /// Para crear el espacio, una sola vez.
    Activar {
        direccion: String,
        instalacion: String,
    },
}

/// El JSON de dentro, con las claves en el orden del contrato.
#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Crudo {
    t: String,
    u: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    e: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    k: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    i: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    r: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    c: Option<String>,
}

impl Codigo {
    /// Quita espacios y saltos de línea; cualquier otra cosa que no calce exactamente se
    /// rechaza.
    pub fn leer(texto: &str) -> Option<Codigo> {
        let limpio: Zeroizing<String> =
            Zeroizing::new(texto.chars().filter(|c| !c.is_whitespace()).collect());
        if limpio.len() > LARGO_MAXIMO {
            return None;
        }
        let json = de_base64(limpio.strip_prefix(PREFIJO)?)?;
        let crudo: Crudo = serde_json::from_slice(&json).ok()?;
        if !direccion_valida(&crudo.u) {
            return None;
        }
        let de_32 = |v: &Option<String>| v.clone().filter(|s| clave_de(s).is_some());
        let espacio = || crudo.e.clone().filter(|e| es_uuid(e));
        let codigo = match crudo.t.as_str() {
            "v" => Codigo::Vincular {
                direccion: crudo.u.clone(),
                espacio: espacio()?,
                clave: de_32(&crudo.k)?,
                invitacion: de_32(&crudo.i)?,
            },
            "r" => Codigo::Recuperar {
                direccion: crudo.u.clone(),
                espacio: espacio()?,
                clave: de_32(&crudo.k)?,
                recuperacion: de_32(&crudo.r)?,
            },
            "a" => Codigo::Activar {
                direccion: crudo.u.clone(),
                instalacion: crudo.c.clone().filter(|c| !c.is_empty())?,
            },
            _ => return None,
        };
        // Exactamente: el mismo orden, sin espacios y sin claves de otro tipo de código.
        (*codigo.escribir() == *limpio).then_some(codigo)
    }

    pub fn escribir(&self) -> Zeroizing<String> {
        let mut crudo = Crudo::default();
        match self {
            Codigo::Vincular {
                direccion,
                espacio,
                clave,
                invitacion,
            } => {
                crudo.t = "v".into();
                crudo.u.clone_from(direccion);
                crudo.e = Some(espacio.clone());
                crudo.k = Some(clave.clone());
                crudo.i = Some(invitacion.clone());
            }
            Codigo::Recuperar {
                direccion,
                espacio,
                clave,
                recuperacion,
            } => {
                crudo.t = "r".into();
                crudo.u.clone_from(direccion);
                crudo.e = Some(espacio.clone());
                crudo.k = Some(clave.clone());
                crudo.r = Some(recuperacion.clone());
            }
            Codigo::Activar {
                direccion,
                instalacion,
            } => {
                crudo.t = "a".into();
                crudo.u.clone_from(direccion);
                crudo.c = Some(instalacion.clone());
            }
        }
        let json = Zeroizing::new(serde_json::to_vec(&crudo).unwrap_or_default());
        Zeroizing::new(format!("{PREFIJO}{}", a_base64(&json)))
    }
}

impl Drop for Crudo {
    fn drop(&mut self) {
        for secreto in [&mut self.k, &mut self.i, &mut self.r, &mut self.c] {
            secreto.zeroize();
        }
    }
}

impl Drop for Codigo {
    fn drop(&mut self) {
        match self {
            Codigo::Vincular {
                clave, invitacion, ..
            } => {
                clave.zeroize();
                invitacion.zeroize();
            }
            Codigo::Recuperar {
                clave,
                recuperacion,
                ..
            } => {
                clave.zeroize();
                recuperacion.zeroize();
            }
            Codigo::Activar { instalacion, .. } => instalacion.zeroize(),
        }
    }
}

impl fmt::Debug for Codigo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Codigo::Vincular { .. } => "Codigo::Vincular",
            Codigo::Recuperar { .. } => "Codigo::Recuperar",
            Codigo::Activar { .. } => "Codigo::Activar",
        })
    }
}

fn es_uuid(texto: &str) -> bool {
    uuid::Uuid::try_parse(texto).is_ok_and(|u| u.as_hyphenated().to_string() == texto)
}

/// `https://` y sin `/` al final; `http://` solo hacia este equipo y solo en compilaciones
/// de prueba. Nada de usuario, consulta ni fragmento.
pub(crate) fn direccion_valida(direccion: &str) -> bool {
    if direccion.ends_with('/')
        || !direccion.bytes().all(|b| b.is_ascii_graphic())
        || direccion.contains(['?', '#', '@', '\\'])
    {
        return false;
    }
    let (resto, seguro) = match direccion.strip_prefix("https://") {
        Some(resto) => (resto, true),
        None => match direccion.strip_prefix("http://") {
            Some(resto) => (resto, false),
            None => return false,
        },
    };
    let autoridad = resto.split('/').next().unwrap_or_default();
    let (equipo, puerto) = match autoridad.split_once(':') {
        Some((equipo, puerto)) => (equipo, Some(puerto)),
        None => (autoridad, None),
    };
    if equipo.is_empty() || puerto.is_some_and(|p| p.parse::<u16>().is_err()) {
        return false;
    }
    seguro || (cfg!(debug_assertions) && matches!(equipo, "127.0.0.1" | "localhost"))
}
