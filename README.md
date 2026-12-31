# Taller, app de escritorio

Pedidos, inventario, clientas y dinero de un taller de costura, para Windows. Funciona sin internet y guarda los datos en `%LOCALAPPDATA%\Taller`.

- Compilar: `cargo build --release -p ventana`. El programa queda en `target/release/taller.exe`.
- Crear el instalador: `instalador\crear.ps1`. Necesita [Inno Setup 6](https://jrsoftware.org/isinfo.php) y lo deja en `entrega`.
- Probar: `cargo test --workspace`.
- Decisiones y mediciones: [ARQUITECTURA.md](ARQUITECTURA.md).

Hecho con [Slint](https://slint.dev).
