#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use plataforma::{Instancia, LlaveroWindows};
use red::Red;
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use slint::ComponentHandle;
use ventana::app::{App, Archivos, Enlace, Rutas};
use ventana::arranque::{self, Mensajes};
use ventana::interfaz::Principal;

/// Diálogos de archivos de Windows, con la ventana como dueña: sin eso un clic en Taller los
/// deja detrás y la app parece congelada.
struct Sistema(slint::Weak<Principal>);

impl Sistema {
    fn dialogo(&self, titulo: &str) -> FileDialog {
        let dialogo = FileDialog::new().set_title(titulo);
        match self.0.upgrade() {
            Some(v) => dialogo.set_parent(&v.window().window_handle()),
            None => dialogo,
        }
    }
}

impl Archivos for Sistema {
    fn mostrar(&self, ruta: &std::path::Path) {
        // El explorador lo abre con lo que Windows tenga para ese tipo de archivo.
        if std::process::Command::new("explorer")
            .arg(ruta)
            .spawn()
            .is_err()
        {
            mensaje("No se pudo abrir el archivo. Ábrelo desde su carpeta.");
        }
    }
    fn guardar(&self, titulo: &str, nombre: &str, extension: &str) -> Option<PathBuf> {
        self.dialogo(titulo)
            .set_file_name(nombre)
            .add_filter(extension, &[extension])
            .save_file()
    }
    fn abrir(&self, titulo: &str, extension: &str) -> Option<PathBuf> {
        self.dialogo(titulo)
            .add_filter("Copia de Taller", &[extension])
            .pick_file()
    }
}

fn mensaje(texto: &str) {
    MessageDialog::new()
        .set_title("Taller")
        .set_level(MessageLevel::Warning)
        .set_description(texto)
        .show();
}

struct Dialogos;

impl Mensajes for Dialogos {
    fn avisar(&self, texto: &str) {
        mensaje(texto);
    }
    fn preguntar(&self, texto: &str) -> bool {
        MessageDialog::new()
            .set_title("Taller")
            .set_level(MessageLevel::Warning)
            .set_description(texto)
            .set_buttons(MessageButtons::YesNo)
            .show()
            == MessageDialogResult::Yes
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let Some(carpeta) = plataforma::carpeta_datos() else {
        mensaje("Windows no indicó dónde guardar los datos de tu sesión.");
        return Ok(());
    };
    // Vive hasta el final de main: mientras tanto nadie más abre la base.
    let _instancia = match Instancia::tomar(&carpeta) {
        Ok(Some(i)) => i,
        Ok(None) => {
            mensaje("Taller ya está abierto. Búscalo en la barra de tareas.");
            return Ok(());
        }
        Err(_) => {
            mensaje(
                "No se puede escribir en la carpeta de datos. Revisa que haya espacio en el disco.",
            );
            return Ok(());
        }
    };
    let rutas = Rutas {
        base: carpeta.join("taller.db"),
        copias: carpeta.join("copias"),
    };
    let hoy = chrono::Local::now().date_naive();
    let Some(taller) = arranque::abrir(&rutas.base, &rutas.copias, hoy, &Dialogos) else {
        return Ok(());
    };
    let ventana = Principal::new()?;
    ventana.set_sin_movimiento(!plataforma::animaciones());
    let app = App::conectar(
        &ventana,
        taller,
        rutas,
        Box::new(Sistema(ventana.as_weak())),
        Enlace {
            transporte: Arc::new(Red::new()),
            llavero: Box::new(LlaveroWindows::new(&carpeta)),
            activa: Box::new(plataforma::ventana_activa),
        },
    );
    // Después de mostrar la ventana, para no retrasar el arranque.
    let copia = app.clone();
    slint::Timer::single_shot(Duration::from_secs(2), move || copia.copia_diaria());
    ventana.run()
}
