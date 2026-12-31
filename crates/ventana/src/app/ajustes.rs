//! Precios y avisos, copias de seguridad y exportación.

use std::path::Path;
use std::rc::Rc;

use nucleo::formato::pesos;
use nucleo::repos::Ajustes as Valores;
use nucleo::respaldo::{self, ResultadoImportar, TablaCsv};
use nucleo::{Error, Taller};
use slint::{ComponentHandle, SharedString};

use super::celular::{RESTAURADA, campos_de_restaurar};
use super::mezcla::campo;
use super::textos::{self, plural};
use super::{App, Dialogo, Tras, global, modelo};
use crate::arranque::junto_a;
use crate::form::Campo;
use crate::interfaz::{Ajustes, Cifra, Principal};

const MINIMO_CONTRASENA: usize = 8;
/// Cuántas copias de antes de recuperar se ofrecen.
const ANTERIORES: usize = 5;
const TABLAS: [(TablaCsv, &str, &str); 5] = [
    (TablaCsv::Pedidos, "Pedidos", "pedidos"),
    (TablaCsv::Clientas, "Clientas", "clientas"),
    (TablaCsv::Inventario, "Inventario", "inventario"),
    (TablaCsv::MovimientosDinero, "Dinero", "dinero"),
    (TablaCsv::MovimientosStock, "Materiales", "materiales"),
];

impl App {
    pub(super) fn conectar_ajustes(self: &Rc<Self>, v: &Principal) {
        let g = v.global::<Ajustes>();
        g.set_version(env!("CARGO_PKG_VERSION").into());
        g.on_accion(self.al(|app, a: SharedString| match a.as_str() {
            "editar" => app.editar_ajustes(),
            "exportar" => app.exportar(),
            "importar" => app.importar(),
            "volver" => app.volver_a_una_copia(),
            "csv" => app.exportar_csv(),
            otra => app.accion_celular(otra),
        }));
    }

    pub(super) fn refrescar_ajustes(self: &Rc<Self>) {
        let Some(a) = self.leer(|t| t.ajustes()) else {
            return;
        };
        let hoy = self.hoy();
        let copia = match respaldo::ultima_copia(&self.rutas.copias) {
            Some(f) if f == hoy => "La última copia automática es de hoy. Se guardan las 14 más recientes en este computador.".into(),
            Some(f) => format!("La última copia automática es del {}. Se guardan las 14 más recientes en este computador.", textos::dia_largo(f, hoy).to_lowercase()),
            None => "Todavía no hay copias automáticas.".to_string(),
        };
        let c = |etiqueta: &str, valor: String| Cifra {
            etiqueta: etiqueta.into(),
            valor: valor.into(),
            alerta: false,
        };
        self.ver(|v| {
            let g = global::<Ajustes>(v);
            g.set_valores(modelo(vec![
                c(
                    "Valor de tu hora",
                    if a.valor_hora > 0 {
                        pesos(a.valor_hora)
                    } else {
                        "Sin poner".into()
                    },
                ),
                c("Margen sobre el costo", format!("{} %", a.margen)),
                c(
                    "Anticipo que pides",
                    format!("{} % del precio", a.anticipo_pct),
                ),
                c(
                    "Avisar las entregas",
                    if a.dias_aviso == 0 {
                        "El mismo día".into()
                    } else {
                        format!("{} antes", plural(a.dias_aviso, "día", "días"))
                    },
                ),
            ]));
            g.set_ultima_copia(copia.into());
        });
        self.refrescar_celular();
    }

    fn editar_ajustes(self: &Rc<Self>) {
        let Some(a) = self.leer(|t| t.ajustes()) else {
            return;
        };
        let form = self.formulario(vec![
            vec![
                Campo::dinero("hora", "Valor de tu hora").valor(a.valor_hora.to_string()),
                Campo::entero("margen", "Margen sobre el costo, en %")
                    .obligatorio()
                    .valor(a.margen.to_string()),
            ],
            vec![
                Campo::entero("anticipo", "Anticipo, en % del precio")
                    .obligatorio()
                    .valor(a.anticipo_pct.to_string()),
                Campo::entero("dias", "Avisar entregas, en días antes")
                    .obligatorio()
                    .valor(a.dias_aviso.to_string()),
            ],
        ]);
        self.abrir(
            Dialogo::new("Precios y avisos", form, "Guardar", move |app, f| {
                let v = Valores {
                    valor_hora: f.dinero("hora").unwrap_or(0),
                    margen: f.entero("margen").unwrap_or(0),
                    anticipo_pct: f.entero("anticipo").unwrap_or(0),
                    dias_aviso: f.entero("dias").unwrap_or(0),
                };
                let mut bien = true;
                for (campo, valor, tope) in [
                    ("margen", v.margen, 1000),
                    ("anticipo", v.anticipo_pct, 100),
                    ("dias", v.dias_aviso, 60),
                ] {
                    if valor > tope {
                        f.error(campo, &format!("Como mucho {tope}"));
                        bien = false;
                    }
                }
                // Lo que ella no tocó queda como está ahora: pudo llegar desde el celular.
                let Some(actual) = app.leer(|t| t.ajustes()) else {
                    return Tras::Quedar;
                };
                let v = Valores {
                    valor_hora: campo(&a.valor_hora, v.valor_hora, actual.valor_hora),
                    margen: campo(&a.margen, v.margen, actual.margen),
                    anticipo_pct: campo(&a.anticipo_pct, v.anticipo_pct, actual.anticipo_pct),
                    dias_aviso: campo(&a.dias_aviso, v.dias_aviso, actual.dias_aviso),
                };
                if bien && app.escribir("Ajustes guardados", None, |t| t.guardar_ajustes(&v)) {
                    Tras::Cerrar
                } else {
                    Tras::Quedar
                }
            })
            .texto(
                "Se usan para sugerir precios y anticipos. Los pedidos que ya hiciste no cambian.",
            ),
        );
    }

    // ---------- Copias ----------

    fn exportar(self: &Rc<Self>) {
        let form = self.formulario(vec![
            vec![Campo::secreto("una", "Contraseña")],
            vec![Campo::secreto("dos", "La misma contraseña otra vez")],
        ]);
        self.abrir(
            Dialogo::new("Guardar una copia", form, "Elegir dónde guardarla", |app, f| {
                let una = f.secreto("una");
                if una.chars().count() < MINIMO_CONTRASENA {
                    f.error("una", &format!("Usa al menos {MINIMO_CONTRASENA} letras o números"));
                    return Tras::Quedar;
                }
                if una != f.secreto("dos") {
                    f.error("dos", "No es igual a la primera");
                    return Tras::Quedar;
                }
                let nombre = format!("Taller {}.taller", app.hoy());
                let Some(destino) = app.archivos.guardar("Guardar una copia", &nombre, "taller") else { return Tras::Quedar };
                let base = app.ruta_base().to_path_buf();
                app.en_segundo_plano(
                    move || respaldo::exportar(&base, &destino, &una),
                    |app, r| match r {
                        Some(Ok(())) => app.avisar("Copia guardada. Guárdala también fuera de este computador", None),
                        _ => app.avisar("No se pudo guardar la copia ahí. Prueba en otra carpeta", None),
                    },
                );
                Tras::Cerrar
            })
            .texto("La copia va cifrada. Anota la contraseña en un lugar seguro: sin ella nadie puede abrirla, tampoco la app."),
        );
    }

    fn importar(self: &Rc<Self>) {
        let Some(origen) = self.archivos.abrir("Recuperar una copia", "taller") else {
            return;
        };
        let sincroniza = self.sincroniza_con_otros();
        let mut filas = vec![vec![Campo::secreto("clave", "Contraseña de la copia")]];
        if sincroniza {
            filas.extend(campos_de_restaurar());
        }
        let form = self.formulario(filas);
        let texto = self.texto_reemplazo("Lo que hay ahora se reemplaza por lo de la copia. Antes se guarda lo actual: si te arrepientes, lo encuentras en «Volver a una copia de este computador».");
        self.abrir(
            Dialogo::new(
                "Recuperar una copia",
                form,
                "Reemplazar mis datos",
                move |app, f| {
                    let (origen, clave) = (origen.clone(), f.secreto("clave"));
                    let opcion = sincroniza.then(|| f.segmento("equipos"));
                    app.recuperar_copia(opcion, move |base, copias| {
                        respaldo::importar(&origen, &clave, base, copias)
                    });
                    Tras::Cerrar
                },
            )
            .texto(texto)
            .peligro(),
        );
    }

    /// Las copias diarias y las de antes de recuperar otra, sin archivos ni contraseña.
    fn volver_a_una_copia(self: &Rc<Self>) {
        let mut lista = respaldo::copias_locales(&self.rutas.copias);
        // Las de antes de recuperar se acumulan sin límite: bastan las últimas.
        let mut anteriores = 0;
        // Con un aviso pendiente se muestran todas: puede nombrar una de las más viejas.
        let todas = self.hay_avisos_del_celular();
        lista.retain(|c| {
            anteriores += usize::from(c.antes_de_importar);
            !c.antes_de_importar || todas || anteriores <= ANTERIORES
        });
        if lista.is_empty() {
            self.avisar("Todavía no hay copias en este computador", None);
            return;
        }
        let hoy = self.hoy();
        let nombres: Vec<String> = lista
            .iter()
            .map(|c| {
                let dia = textos::dia_largo(c.cuando.date(), hoy);
                if c.antes_de_importar {
                    format!(
                        "{dia}, {}, antes de cambiar los datos",
                        c.cuando.format("%H:%M")
                    )
                } else {
                    format!("{dia}, al empezar el día")
                }
            })
            .collect();
        let nombres: Vec<&str> = nombres.iter().map(String::as_str).collect();
        let sincroniza = self.sincroniza_con_otros();
        let mut filas = vec![vec![Campo::segmentos("copia", "", &nombres, 0)]];
        if sincroniza {
            filas.extend(campos_de_restaurar());
        }
        let form = self.formulario(filas);
        let texto = self.texto_reemplazo("Lo que hay ahora se reemplaza por lo de la copia que elijas. Antes se guarda lo actual: aparecerá en esta misma lista.");
        self.abrir(
            Dialogo::new(
                "Volver a una copia de este computador",
                form,
                "Volver a esta copia",
                move |app, f| {
                    let Some(copia) = lista.get(f.segmento("copia")) else {
                        return Tras::Quedar;
                    };
                    let copia = copia.ruta.clone();
                    let opcion = sincroniza.then(|| f.segmento("equipos"));
                    app.recuperar_copia(opcion, move |base, copias| {
                        respaldo::restaurar(&copia, base, copias)
                    });
                    Tras::Cerrar
                },
            )
            .texto(texto)
            .peligro(),
        );
    }

    fn texto_reemplazo(&self, texto: &str) -> String {
        if self.editor_con_cambios() {
            format!("{texto} El pedido a medio escribir también se perderá.")
        } else {
            texto.into()
        }
    }

    /// `opcion`: con la sincronización activa, qué pasa con los otros equipos. Para llevar
    /// la copia a todos, primero se comprueba que haya internet: sin él no se importa.
    fn recuperar_copia(
        self: &Rc<Self>,
        opcion: Option<usize>,
        trabajo: impl FnOnce(&Path, &Path) -> nucleo::Result<ResultadoImportar> + Send + 'static,
    ) {
        match opcion {
            Some(o) if o != 0 => self.comprobar_y(move |app| app.reemplazar(Some(o), trabajo)),
            _ => self.reemplazar(opcion, trabajo),
        }
    }

    /// Cambia la base por la de una copia. Si no resulta, todo queda como estaba, también
    /// el pedido a medio escribir.
    fn reemplazar(
        self: &Rc<Self>,
        opcion: Option<usize>,
        trabajo: impl FnOnce(&Path, &Path) -> nucleo::Result<ResultadoImportar> + Send + 'static,
    ) {
        let (base, copias) = (self.rutas.base.clone(), self.rutas.copias.clone());
        // Se anota antes: si la app se corta, al abrir se pregunta en vez de sincronizar.
        let marca = junto_a(&base, RESTAURADA);
        if opcion.is_some() && std::fs::write(&marca, "").is_err() {
            self.avisar(
                "No se pudo recuperar la copia. Tus datos no cambiaron",
                None,
            );
            return;
        }
        self.celular_suspender();
        // Nadie puede tener la base abierta mientras se reemplaza.
        self.taller.borrow_mut().take();
        self.en_segundo_plano(
            move || trabajo(&base, &copias),
            move |app, r| {
                let listo = matches!(r, Some(Ok(ResultadoImportar::Listo)));
                if listo {
                    app.soltar_lo_abierto();
                } else if opcion.is_some() {
                    let _ = std::fs::remove_file(&marca);
                }
                let aviso = texto_importar(r.as_ref());
                if app.reabrir() {
                    app.avisar(aviso, None);
                    if listo && let Some(o) = opcion {
                        app.tras_restaurar(o);
                    }
                } else {
                    app.ofrecer_reabrir(aviso);
                }
            },
        );
    }

    /// Las fichas y el pedido abiertos son de los datos que se reemplazaron.
    fn soltar_lo_abierto(&self) {
        for actual in [&self.pedido, &self.articulo, &self.clienta] {
            actual.borrow_mut().take();
        }
        self.editor.borrow_mut().take();
        self.ver(|v| global::<crate::interfaz::Pedidos>(v).set_editando(false));
    }

    /// Vuelve a abrir la base. Devuelve si se pudo.
    pub(super) fn reabrir(self: &Rc<Self>) -> bool {
        let Ok(t) = Taller::abrir(&self.rutas.base) else {
            return false;
        };
        *self.taller.borrow_mut() = Some(t);
        self.refrescar();
        self.celular_reanudar();
        true
    }

    /// Sin base la app no puede hacer nada: se dice y se puede reintentar.
    fn ofrecer_reabrir(self: &Rc<Self>, aviso: &'static str) {
        let form = self.formulario(Vec::new());
        self.abrir(
            Dialogo::new(
                "No se pudieron volver a abrir los datos",
                form,
                "Probar otra vez",
                move |app, _| {
                    if app.reabrir() {
                        app.avisar(aviso, None);
                        Tras::Cerrar
                    } else {
                        app.avisar("Todavía no se pueden abrir", None);
                        Tras::Quedar
                    }
                },
            )
            .volver("Ahora no")
            .texto("Espera un momento y prueba otra vez. Si sigue igual, cierra Taller y ábrelo de nuevo."),
        );
    }

    fn exportar_csv(self: &Rc<Self>) {
        let form = self.formulario(vec![vec![Campo::segmentos(
            "tabla",
            "Qué quieres exportar",
            &TABLAS.map(|t| t.1),
            0,
        )]]);
        self.abrir(
            Dialogo::new("Exportar para Excel", form, "Elegir dónde guardarlo", |app, f| {
                let (tabla, _, nombre) = TABLAS[f.segmento("tabla").min(TABLAS.len() - 1)];
                let nombre = format!("{nombre} {}.csv", app.hoy());
                let Some(destino) = app.archivos.guardar("Exportar para Excel", &nombre, "csv") else { return Tras::Quedar };
                match app.leer(|t| t.csv(&destino, tabla)) {
                    Some(()) => {
                        app.avisar("Archivo guardado", None);
                        Tras::Cerrar
                    }
                    None => {
                        app.avisar("No se pudo guardar. Si el archivo está abierto en Excel, ciérralo", None);
                        Tras::Quedar
                    }
                }
            })
            .texto("El archivo no va cifrado: quien lo tenga puede leer los nombres, teléfonos e importes."),
        );
    }
}

fn texto_importar(r: Option<&Result<ResultadoImportar, Error>>) -> &'static str {
    match r {
        Some(Ok(ResultadoImportar::Listo)) => "Datos recuperados",
        Some(Ok(ResultadoImportar::ContrasenaIncorrecta)) => {
            "La contraseña no es esa, o el archivo está dañado. Tus datos no cambiaron"
        }
        Some(Ok(ResultadoImportar::ArchivoDanado)) => {
            "Ese archivo no es una copia de Taller o está dañado. Tus datos no cambiaron"
        }
        Some(Ok(ResultadoImportar::VersionNueva)) => {
            "La copia es de una versión más nueva de Taller. Actualiza la app. Tus datos no cambiaron"
        }
        Some(Ok(ResultadoImportar::DeOtraApp)) => {
            "Esa copia se hizo en el celular y solo se puede recuperar ahí. Tus datos no cambiaron"
        }
        Some(Err(_)) | None => "No se pudo recuperar la copia. Tus datos no cambiaron",
    }
}
