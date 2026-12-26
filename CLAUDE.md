# FileTools

Aplicación de escritorio (Rust + egui) con herramientas locales para documentos, texto, notas, imágenes, audio y vídeo. Se distribuye como paquete `.deb`.

## Organización

Workspace de Cargo:

- Un crate por dominio (`filetools-<dominio>`): lógica de las herramientas, sin interfaz.
- Un crate base con lo que comparten los dominios.
- El crate de la aplicación: interfaz, tema, cola de trabajos y catálogo.

La dependencia va siempre de la app a los dominios y de los dominios a la base, nunca al revés ni entre dominios salvo necesidad clara.

## Modo de trabajo

- Planificación, decisiones y revisión: Opus. Código: Sonnet. Exploración y tareas ligeras: Haiku.
- Todo se procesa en local. Solo se usa la red cuando la herramienta lo pide explícitamente.
- Nunca sobrescribir los ficheros de entrada del usuario.
- El trabajo pesado va fuera del hilo de la interfaz.
- Antes de dar algo por terminado: `cargo fmt`, `cargo clippy --workspace` y `cargo test --workspace`.
- Trabajar en rama y fusionar en `main`.
