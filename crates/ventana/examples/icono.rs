//! Dibuja el ícono (cinta métrica sobre denim) y guarda `recursos/taller.ico` y `.png`.
//! Solo hace falta correrlo si cambia el dibujo: `cargo run -p ventana --example icono`.
#![allow(
    clippy::unwrap_used,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

const DENIM: [f32; 3] = [36.0, 80.0, 127.0];
const CINTA: [f32; 3] = [242.0, 185.0, 15.0];
const TINTA: [f32; 3] = [22.0, 32.0, 46.0];

/// Color en un punto de un cuadrado de lado 1. `None` fuera de las esquinas redondeadas.
fn color(x: f32, y: f32, marcas: u32) -> Option<[f32; 3]> {
    let r = 0.2;
    let (dx, dy) = (
        (r - x).max(x - (1.0 - r)).max(0.0),
        (r - y).max(y - (1.0 - r)).max(0.0),
    );
    if dx * dx + dy * dy > r * r {
        return None;
    }
    let (arriba, abajo) = (0.33, 0.71);
    if !(arriba..abajo).contains(&y) {
        return Some(DENIM);
    }
    // Una marca larga cada dos cortas, como en la cinta de la app.
    let paso = 1.0 / marcas as f32;
    let n = (x / paso).round();
    let grueso = 0.022_f32.max(paso * 0.1);
    let largo = if (n as u32).is_multiple_of(2) {
        0.24
    } else {
        0.13
    };
    let borde = n as u32 == 0 || n as u32 == marcas;
    if !borde && (x - n * paso).abs() < grueso && y < arriba + largo {
        return Some(TINTA);
    }
    Some(CINTA)
}

fn dibujar(lado: u32) -> Vec<u8> {
    let marcas = if lado <= 24 { 4 } else { 8 };
    let sub = 8;
    let mut px = Vec::with_capacity((lado * lado * 4) as usize);
    for y in 0..lado {
        for x in 0..lado {
            let (mut suma, mut dentro) = ([0.0; 3], 0.0);
            for s in 0..sub * sub {
                let fx = (x as f32 + ((s % sub) as f32 + 0.5) / sub as f32) / lado as f32;
                let fy = (y as f32 + ((s / sub) as f32 + 0.5) / sub as f32) / lado as f32;
                if let Some(c) = color(fx, fy, marcas) {
                    dentro += 1.0;
                    for (a, b) in suma.iter_mut().zip(c) {
                        *a += b;
                    }
                }
            }
            for a in suma {
                px.push((a / f32::max(dentro, 1.0)).round() as u8);
            }
            px.push((dentro / (sub * sub) as f32 * 255.0).round() as u8);
        }
    }
    let mut salida = Vec::new();
    let mut e = png::Encoder::new(&mut salida, lado, lado);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&px).unwrap();
    salida
}

fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("recursos");
    let lados = [16_u32, 24, 32, 48, 64, 256];
    let imagenes: Vec<Vec<u8>> = lados.iter().map(|l| dibujar(*l)).collect();
    // Un .ico es un índice seguido de los PNG.
    let mut ico = vec![0, 0, 1, 0, lados.len() as u8, 0];
    let mut desde = 6 + 16 * lados.len() as u32;
    for (lado, img) in lados.iter().zip(&imagenes) {
        let l = if *lado == 256 { 0 } else { *lado as u8 };
        ico.extend([l, l, 0, 0, 1, 0, 32, 0]);
        ico.extend((img.len() as u32).to_le_bytes());
        ico.extend(desde.to_le_bytes());
        desde += img.len() as u32;
    }
    imagenes.iter().for_each(|i| ico.extend(i));
    std::fs::write(dir.join("taller.ico"), ico).unwrap();
    std::fs::write(dir.join("taller.png"), &imagenes[4]).unwrap();
}
