//! Lo propio del sistema: dónde se guardan los datos y que la app se abra una sola vez.

mod llavero;

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

pub use llavero::LlaveroWindows;

/// `%LOCALAPPDATA%\Taller`. No se sincroniza con otros equipos ni pide permisos de administrador.
pub fn carpeta_datos() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join("Taller"))
}

/// Mientras exista, ninguna otra ventana de Taller puede usar la misma carpeta.
/// El sistema libera el bloqueo al cerrar, también si la app se cae.
#[derive(Debug)]
pub struct Instancia(#[allow(dead_code)] File);

impl Instancia {
    /// `None` si ya hay otra abierta.
    pub fn tomar(carpeta: &Path) -> io::Result<Option<Instancia>> {
        std::fs::create_dir_all(carpeta)?;
        let f = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(carpeta.join("taller.lock"))?;
        match f.try_lock() {
            Ok(()) => Ok(Some(Instancia(f))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }
}

/// Si la ventana que está en primer plano es de este programa.
#[allow(unsafe_code)]
pub fn ventana_activa() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    let mut proceso = 0_u32;
    // SAFETY: ninguna de las dos exige nada del que llama. Con una ventana nula o ya
    // cerrada, la segunda no escribe y `proceso` queda en 0; el puntero es válido.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &raw mut proceso);
    }
    proceso == std::process::id()
}

/// `false` si ella desactivó los efectos de animación en Windows.
#[allow(unsafe_code)]
pub fn animaciones() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut activas: i32 = 1;
    // SAFETY: con esta acción Windows escribe un BOOL (i32) en el puntero, que apunta a
    // `activas` y vive durante toda la llamada.
    let bien = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut activas).cast(), 0)
    };
    bien == 0 || activas != 0
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_segunda_instancia_no_entra_hasta_cerrar_la_primera() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("taller-prueba-{}", std::process::id()));
        let primera = Instancia::tomar(&dir)?;
        assert!(primera.is_some());
        assert!(Instancia::tomar(&dir)?.is_none());
        drop(primera);
        assert!(Instancia::tomar(&dir)?.is_some());
        std::fs::remove_dir_all(dir)
    }
}
