//! Las llaves de la sincronización, cifradas por Windows para el usuario actual.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::ptr;

use nucleo::sincronizacion::Llavero;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use zeroize::{Zeroize, Zeroizing};

pub struct LlaveroWindows {
    ruta: PathBuf,
}

impl LlaveroWindows {
    pub fn new(carpeta: &Path) -> LlaveroWindows {
        LlaveroWindows {
            ruta: carpeta.join("llaves.dpapi"),
        }
    }
}

impl Llavero for LlaveroWindows {
    fn leer(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        match fs::read(&self.ruta) {
            Ok(cifrado) => dpapi(&cifrado, Sentido::Abrir).map(Some),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Escribe en un temporal y lo renombra: un corte deja el archivo de antes o el nuevo.
    fn guardar(&self, datos: &[u8]) -> io::Result<()> {
        let cifrado = dpapi(datos, Sentido::Cerrar)?;
        if let Some(carpeta) = self.ruta.parent() {
            fs::create_dir_all(carpeta)?;
        }
        let temporal = self.ruta.with_extension("dpapi.tmp");
        let escrito = File::create(&temporal)
            .and_then(|mut f| {
                f.write_all(&cifrado)?;
                f.sync_all()
            })
            .and_then(|()| fs::rename(&temporal, &self.ruta));
        if escrito.is_err() {
            let _ = fs::remove_file(&temporal);
        }
        escrito
    }

    fn borrar(&self) -> io::Result<()> {
        let _ = fs::remove_file(self.ruta.with_extension("dpapi.tmp"));
        match fs::remove_file(&self.ruta) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Copy)]
enum Sentido {
    Cerrar,
    Abrir,
}

/// `CryptProtectData` o su inverso, para el usuario actual y sin mostrar ventanas.
#[allow(unsafe_code)]
fn dpapi(datos: &[u8], sentido: Sentido) -> io::Result<Zeroizing<Vec<u8>>> {
    let entrada = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(datos.len()).map_err(|_| io::ErrorKind::InvalidInput)?,
        // Windows solo lee de este puntero, aunque el tipo no lo diga.
        pbData: datos.as_ptr().cast_mut(),
    };
    let mut salida = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    // SAFETY: `entrada` describe `datos`, que vive durante toda la llamada y no se modifica;
    // `salida` es un bloque propio que Windows llena. Los demás punteros son nulos, que
    // ambas funciones admiten: sin descripción, sin entropía extra y sin diálogo.
    let bien = unsafe {
        match sentido {
            Sentido::Cerrar => CryptProtectData(
                &entrada,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut salida,
            ),
            Sentido::Abrir => CryptUnprotectData(
                &entrada,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut salida,
            ),
        }
    };
    if bien == 0 || salida.pbData.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: al tener éxito, Windows deja en `salida` un bloque de `cbData` bytes que es
    // nuestro hasta liberarlo con `LocalFree`; nadie más lo usa. Se copia, se borra y se
    // libera una sola vez.
    let copia = unsafe {
        let bloque = std::slice::from_raw_parts_mut(salida.pbData, salida.cbData as usize);
        let copia = Zeroizing::new(bloque.to_vec());
        bloque.zeroize();
        LocalFree(salida.pbData.cast());
        copia
    };
    Ok(copia)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const DATOS: &[u8] = b"clave-muy-secreta \x00\xff fin";

    fn leido(l: &LlaveroWindows) -> Option<Vec<u8>> {
        l.leer().unwrap().map(|d| d.to_vec())
    }

    #[test]
    fn lo_guardado_vuelve_igual_y_en_el_disco_no_se_lee() {
        let carpeta = tempfile::tempdir().unwrap();
        let llavero = LlaveroWindows::new(&carpeta.path().join("aun-no-existe"));
        assert_eq!(leido(&llavero), None);
        llavero.guardar(DATOS).unwrap();
        assert_eq!(leido(&llavero).as_deref(), Some(DATOS));
        let disco = std::fs::read(&llavero.ruta).unwrap();
        assert!(!disco.windows(12).any(|v| v == &DATOS[..12]));
        // Se reemplaza entero y no deja temporales.
        llavero.guardar(b"otra").unwrap();
        assert_eq!(leido(&llavero).as_deref(), Some(&b"otra"[..]));
        let archivos = std::fs::read_dir(llavero.ruta.parent().unwrap()).unwrap();
        assert_eq!(archivos.count(), 1);
        llavero.borrar().unwrap();
        llavero.borrar().unwrap();
        assert_eq!(leido(&llavero), None);
    }

    #[test]
    fn un_archivo_alterado_o_cortado_es_un_error_y_no_un_llavero_vacio() {
        let carpeta = tempfile::tempdir().unwrap();
        let llavero = LlaveroWindows::new(carpeta.path());
        llavero.guardar(DATOS).unwrap();
        let mut disco = std::fs::read(&llavero.ruta).unwrap();
        let ultimo = disco.len() - 1;
        disco[ultimo] ^= 1;
        std::fs::write(&llavero.ruta, &disco).unwrap();
        assert!(llavero.leer().is_err());
        std::fs::write(&llavero.ruta, b"").unwrap();
        assert!(llavero.leer().is_err());
    }
}
