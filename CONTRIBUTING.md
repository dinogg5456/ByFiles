# Contribuir a ByFiles

## Preparar el equipo

Necesitas Windows 10 u 11 de 64 bits, [Rust](https://rustup.rs) con las herramientas de C++ de Visual Studio, y Node 24.

```powershell
git clone <url de este repositorio>
cd ByFiles
.\scripts\fetch-vendor.ps1   # descarga PDFium y FFmpeg, unos 260 MB
npm install
npm run tauri dev
```

## Dónde va cada cosa

| Carpeta | Qué contiene |
|---|---|
| `crates/core` | Contrato común: formatos, rutas, opciones, errores y escritura segura |
| `crates/docs` | PDF, Office, EPUB, OCR y herramientas PDF |
| `crates/media` | Imágenes, audio, video y descargas por enlace (`links`) |
| `crates/data` | Hojas, datos y comprimidos |
| `crates/office` | Texto dentro de Word, Excel y PowerPoint sin tocar el resto del archivo |
| `crates/system` | Historial, ajustes, perfiles, carpetas vigiladas y menú del Explorador |
| `src-tauri` | App: cola de trabajos, comandos, registro y `byfiles-cli` |
| `src` | Interfaz en React y TypeScript |

Los motores solo dependen de `crates/core`, nunca unos de otros. `src/lib/api.ts` es el reflejo en TypeScript de los tipos de Rust: si cambias uno, cambia el otro.

## Añadir una conversión

1. Si el formato es nuevo, añádelo a `crates/core/src/formats.rs`.
2. Declara la ruta en `routes()` del motor que corresponda, con una fidelidad honesta.
3. Escribe el resultado siempre con `OutputPlan`. Así nunca se pisa un archivo ni quedan restos al cancelar.
4. Llama a `ctx.check()` entre páginas u hojas para que cancelar sea inmediato.
5. Añade una prueba que mire el contenido, no solo que el archivo exista.

La interfaz muestra la ruta nueva sin más cambios.

## Pruebas

```powershell
npm test
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Las pruebas que necesitan Office o un idioma de OCR se saltan solas si faltan.

Para recorrer todas las conversiones en la app de verdad:

```powershell
npm run tauri build -- --debug --no-bundle
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9333"
.\target\debug\byfiles.exe
node tests/e2e/routes.mjs C:\carpeta-vacia
node tests/e2e/tools.mjs C:\carpeta-vacia
node tests/e2e/office.mjs C:\carpeta-vacia
node tests/e2e/system.mjs C:\carpeta-vacia
node tests/e2e/links.mjs C:\carpeta-vacia   # usa internet
```

## Reglas que no se negocian

- Nada sale del equipo: ni telemetría ni recursos remotos dentro de los documentos. Solo `links` se conecta, y solo cuando la persona lo pide.
- `links` descarga contenido público. Nada de cuentas, cookies, videos protegidos ni rodeos a los controles de las páginas.
- El archivo original no se toca.
- Las contraseñas no se guardan ni se registran, y el registro no lleva nombres de archivos.
- No se enlazan bibliotecas GPL o AGPL. FFmpeg se ejecuta como programa aparte.

## Publicar una versión

Cambia la versión en `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` y `package.json`, anótala en `CHANGELOG.md` y sube una etiqueta como `v0.2.0`. GitHub compila el instalador y deja un borrador para revisar.
