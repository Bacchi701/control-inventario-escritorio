//! El transporte real: HTTPS con el TLS y los certificados de Windows, con tiempos de
//! espera, tope de respuesta y sin seguir redirecciones. Se usa fuera del hilo de la
//! ventana. No registra nada.

use std::time::Duration;

use nucleo::sincronizacion::{Metodo, Respuesta, SinRed, Transporte};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// Una entrega trae hasta un millón de caracteres cifrados más los identificadores.
pub const TOPE_RESPUESTA: u64 = 4 * 1024 * 1024;
const CONEXION: Duration = Duration::from_secs(15);
const TOTAL: Duration = Duration::from_secs(60);

pub struct Red {
    seguro: Agent,
    /// Para `http://` hacia este computador, que nunca pasa por un proxy.
    local: Agent,
}

impl Red {
    pub fn new() -> Red {
        Red::con_espera(TOTAL)
    }

    /// `total` es lo más que puede durar una petición; las pruebas la acortan.
    #[doc(hidden)]
    pub fn con_espera(total: Duration) -> Red {
        let base = || {
            Agent::config_builder()
                .tls_config(
                    TlsConfig::builder()
                        .provider(TlsProvider::NativeTls)
                        .root_certs(RootCerts::PlatformVerifier)
                        .build(),
                )
                .http_status_as_error(false)
                .max_redirects(0)
                .timeout_connect(Some(CONEXION))
                .timeout_global(Some(total))
                .user_agent("Taller")
        };
        Red {
            seguro: base().https_only(true).build().new_agent(),
            local: base().proxy(None).build().new_agent(),
        }
    }

    /// Solo `https://`; `http://` solo hacia `127.0.0.1` o `localhost` y solo en
    /// compilaciones de prueba. Sin usuario en la dirección.
    fn agente(&self, url: &str) -> Option<&Agent> {
        let (resto, seguro) = match url.strip_prefix("https://") {
            Some(resto) => (resto, true),
            None => (url.strip_prefix("http://")?, false),
        };
        let autoridad = resto.split(['/', '?', '#']).next()?;
        if autoridad.contains(['@', '\\']) {
            return None;
        }
        if seguro {
            return Some(&self.seguro);
        }
        let equipo = autoridad.split(':').next()?;
        let de_aqui = cfg!(debug_assertions) && matches!(equipo, "127.0.0.1" | "localhost");
        de_aqui.then_some(&self.local)
    }
}

impl Default for Red {
    fn default() -> Red {
        Red::new()
    }
}

impl Transporte for Red {
    fn pedir(
        &self,
        metodo: Metodo,
        url: &str,
        autorizacion: Option<&str>,
        cuerpo: Option<&[u8]>,
    ) -> Result<Respuesta, SinRed> {
        let agente = self.agente(url).ok_or(SinRed)?;
        let llave = autorizacion.map(|a| ("Authorization", a));
        let respuesta = match metodo {
            Metodo::Post => {
                let mut peticion = agente.post(url).header("Content-Type", "application/json");
                if let Some((nombre, valor)) = llave {
                    peticion = peticion.header(nombre, valor);
                }
                peticion.send(cuerpo.unwrap_or_default())
            }
            Metodo::Get | Metodo::Delete => {
                let mut peticion = if metodo == Metodo::Get {
                    agente.get(url)
                } else {
                    agente.delete(url)
                };
                if let Some((nombre, valor)) = llave {
                    peticion = peticion.header(nombre, valor);
                }
                peticion.call()
            }
        };
        let mut respuesta = respuesta.map_err(|_| SinRed)?;
        let estado = respuesta.status().as_u16();
        let cuerpo = respuesta
            .body_mut()
            .with_config()
            .limit(TOPE_RESPUESTA)
            .read_to_vec()
            .map_err(|_| SinRed)?;
        Ok(Respuesta { estado, cuerpo })
    }
}
