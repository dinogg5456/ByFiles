 <div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="116" alt="ByFiles">

# ByFiles

### Todos tus archivos. Todas tus herramientas. Un solo lugar.

Convierte documentos, imágenes, audio y video directamente en tu PC con Windows. Sin subir tus archivos a internet, sin cuentas y sin complicaciones.

**Desarrollado por ByLabs.**

<br>

[![Windows](https://img.shields.io/badge/WINDOWS-10%20%2F%2011-181818?style=flat-square&logo=windows&logoColor=white)](#instalación)
[![Rust](https://img.shields.io/badge/BUILT%20WITH-RUST-181818?style=flat-square&logo=rust&logoColor=CE6842)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/POWERED%20BY-TAURI-181818?style=flat-square&logo=tauri&logoColor=FFC131)](https://tauri.app/)
[![MIT](https://img.shields.io/badge/LICENSE-MIT-181818?style=flat-square)](LICENSE)

<br>

[**Descargar ByFiles**](../../releases) · [**Ver funcionalidades**](#funcionalidades) · [**English version**](README.en.md)

<br><br>

<img src="docs/images/convertir.png" width="100%" alt="Interfaz principal de ByFiles">

<sub>Una experiencia de conversión diseñada para trabajar desde tu escritorio.</sub>

</div>

---

## Una nueva forma de trabajar con tus archivos.

Convertir archivos no debería significar abrir varias páginas web, subir documentos privados o instalar herramientas diferentes para cada tarea.

**ByFiles reúne todo en una aplicación de escritorio.**

Desde conversiones entre formatos hasta herramientas avanzadas para PDF, OCR y automatización de carpetas. Todo desde tu equipo.

## Funcionalidades

<table>
<tr>
<td width="50%" valign="top">

### Aprende con un ejemplo

Marca la fecha, el cliente y el total en una factura, y ByFiles lee esos datos en las demás que tengan el mismo diseño y los pasa a Excel.

También al revés: una plantilla de Word y una lista de Excel generan un documento por fila.

</td>
<td width="50%" valign="top">

### Muchos Word y Excel a la vez

- Unir y dividir hojas de Excel.
- Comparar dos versiones y ver qué cambió.
- Buscar y reemplazar en muchos archivos de Word, Excel y PowerPoint.
- Renombrar documentos según su fecha, tipo y emisor.

</td>
</tr>
<tr>
<td width="50%" valign="top">

### 341 combinaciones de formatos

Convierte entre una amplia variedad de formatos de documentos, hojas de cálculo, imágenes, audio, video y archivos comprimidos.

**Desde PDF hasta MP4, desde HEIC hasta JPG.**

</td>
<td width="50%" valign="top">

### 15 herramientas PDF

Un conjunto de herramientas para trabajar con documentos:

- Unir y dividir.
- Ordenar y girar páginas.
- Reducir tamaño.
- Convertir imágenes a PDF.
- Extraer imágenes.
- Marcas de agua y numeración.
- Firmar y recortar.
- Consultar propiedades.
- Tachar información.
- Añadir y quitar contraseñas.

</td>
</tr>
<tr>
<td width="50%" valign="top">

### OCR integrado

Reconoce texto en fotografías y documentos escaneados.

Convierte tus escaneos en PDF buscables, documentos Word o texto utilizando los idiomas OCR instalados en Windows.

</td>
<td width="50%" valign="top">

### Automatización

Deja que ByFiles se encargue de las tareas repetitivas:

- Supervisión de carpetas.
- Conversión automática de archivos nuevos.
- Perfiles de conversión guardados.
- Integración con el Explorador de Windows.

</td>
</tr>
<tr>
<td colspan="2" valign="top">

### Descargar videos

Pega enlaces públicos de YouTube, TikTok o Instagram y guárdalos como **MP4** o **MP3**. Elige la calidad, quédate solo con un trozo o escoge videos de una lista.

</td>
</tr>
</table>

## Formatos compatibles

ByFiles ofrece 341 combinaciones de conversión entre los formatos compatibles.

| Categoría | Formatos |
|:---|:---|
| Documentos | PDF, Word, RTF, ODT, EPUB, HTML, Markdown, TXT |
| Hojas de cálculo y datos | Excel, ODS, CSV, JSON, XML, YAML |
| Presentaciones | PowerPoint, ODP |
| Imágenes | JPG, PNG, WebP, AVIF, HEIC, TIFF, GIF, BMP, ICO, SVG |
| Audio y video | MP3, WAV, FLAC, AAC, OGG, MP4, MKV, MOV, WebM, AVI |
| Archivos comprimidos | ZIP, 7Z, TAR, TAR.GZ, RAR (solo lectura) |

## Explora ByFiles

<div align="center">

### Documentos a Excel

<img src="docs/images/ejemplo.png" width="100%" alt="Datos marcados en una factura para pasarlos a Excel">

<sub>Marca los datos en un documento y ByFiles los busca en los que se le parecen.</sub>

<br><br>

### Comparación de Excel

<img src="docs/images/comparar.png" width="100%" alt="Diferencias entre dos versiones de un Excel">

<sub>Celdas distintas, filas nuevas y filas quitadas entre dos versiones.</sub>

<br><br>

### Descargar videos

<img src="docs/images/descargar.png" width="100%" alt="Lista de YouTube con un video elegido para descargar">

<sub>Pega un enlace o una lista y elige qué guardar. En la imagen, películas libres de Blender.</sub>

<br><br>

### Conversión de archivos

<img src="docs/images/convertir.png" width="100%" alt="Pantalla de conversión de ByFiles">

<sub>Selecciona tus archivos, configura el formato de salida y realiza tus conversiones.</sub>

<br><br>

### Gestión de archivos

<img src="docs/images/archivos.png" width="100%" alt="Lista de archivos preparados para convertir">

<sub>Organiza y administra los archivos que vas a procesar.</sub>

<br><br>

### Herramientas PDF

<img src="docs/images/herramientas.png" width="100%" alt="Herramientas PDF de ByFiles">

<sub>Herramientas integradas para editar, organizar y proteger tus documentos.</sub>

</div>

### Descargar videos

ByFiles usa [yt-dlp](https://github.com/yt-dlp/yt-dlp) y [Deno](https://deno.com/). No vienen en el instalador: la primera vez que abres **Descargar**, ByFiles te pide permiso para bajarlos de sus páginas oficiales en GitHub (68 MB) y comprueba sus huellas.

- Solo funciona con contenido público. No usa tus cuentas ni abre videos privados, de pago o protegidos.
- Descarga tus propios videos, los de uso libre o los que tengas permiso para guardar. Las normas de cada página pueden no permitir la descarga.
- ByFiles no tiene relación con YouTube, TikTok ni Instagram.

## Privacidad desde el diseño.

Tus documentos pueden contener información personal, académica o empresarial. Por eso ByFiles está diseñado para procesarlos directamente en tu computadora.

| Principio | Implementación |
|:---|:---|
| Procesamiento local | Los archivos se procesan en tu equipo. |
| Conexión a internet | Solo la usa **Descargar**, cuando tú lo pides. El resto funciona sin conexión. |
| Sin cuentas | No necesitas registrarte. |
| Sin telemetría | No recopila estadísticas de uso. |
| Sin descargas en segundo plano | No realiza descargas automáticas en segundo plano. |
| Archivos originales | No se modifican. Solo **Renombrar** cambia su nombre, y permite deshacerlo. |
| Resultados | Nunca sobrescriben otros archivos. |
| Contraseñas | No se almacenan. |
| Registros de errores | No incluyen nombres de archivos. |

### Protección de información confidencial

La herramienta **Tachar** rasteriza las páginas marcadas, evitando que el texto cubierto pueda recuperarse como texto seleccionable del documento original.

Para información sensible, utiliza esta herramienta en lugar de simplemente ocultar los márgenes con Recortar.

## Más allá de la interfaz gráfica.

ByFiles también incluye `byfiles-cli.exe`, una herramienta de línea de comandos para automatizar conversiones y operaciones con documentos.

### Ejemplos de uso

```powershell
# Convertir Word a PDF
byfiles-cli convert informe.docx --to pdf

# Convertir varias imágenes HEIC a JPG
byfiles-cli convert *.heic --to jpg --quality 85 --out fotos

# Unir documentos PDF
byfiles-cli merge portada.pdf informe.pdf --out final

# Unir varios Excel en una sola tabla
byfiles-cli join-sheets enero.xlsx febrero.xlsx --source

# Comparar dos versiones de un Excel
byfiles-cli compare antes.xlsx despues.xlsx --key Factura

# Reemplazar un texto en muchos documentos
byfiles-cli replace *.docx --find "2025" --replace "2026" --out nuevos

# Crear un PDF por cada fila de una lista
byfiles-cli fill contrato.docx --list clientes.xlsx --field "{{Nombre}}=Nombre" --pdf

# Consultar formatos disponibles
byfiles-cli formats pdf

# Diagnosticar el entorno
byfiles-cli doctor
```

### Diseñado para automatización

- Los resultados se imprimen con una ruta por línea.
- Devuelve el código de salida `1` cuando una operación falla.
- Permite proporcionar contraseñas mediante la variable de entorno `BYFILES_PASSWORD`.

## Instalación

### Requisitos del sistema

| Requisito | Compatibilidad |
|:---|:---|
| Sistema operativo | Windows 10 / 11 |
| Arquitectura | 64 bits |
| Permisos de administrador | No requeridos |
| Microsoft Office | Recomendado |
| LibreOffice | Alternativa compatible |

### Descargar

1. Visita la sección [Releases](../../releases).
2. Descarga el instalador de ByFiles.
3. Ejecuta el instalador.
4. Abre ByFiles y comienza a trabajar.

> **Aviso de Windows SmartScreen**
>
> El instalador todavía no cuenta con firma digital. Windows puede mostrar una advertencia al ejecutarlo. Puedes verificar la integridad del archivo comparándolo con los valores publicados en `SHA256SUMS.txt`.

### Si venías de ByPDF

ByFiles es el nombre nuevo de ByPDF. Al instalarlo se quita la versión anterior y se conservan el historial, los ajustes y los perfiles. Los scripts que usaban `bypdf-cli` deben cambiar a `byfiles-cli`.

### Compatibilidad con documentos de Office

Para obtener los mejores resultados al convertir archivos Word, Excel y PowerPoint, recomendamos tener Microsoft Office instalado.

LibreOffice también funciona como alternativa.

Si ninguno está disponible, ByFiles utiliza su propio motor de conversión, que conserva el contenido y el formato básico.

## Límites conocidos

La transparencia también forma parte del producto.

| Herramienta | Consideración |
|:---|:---|
| Documentos a Excel | Necesita una plantilla por cada diseño. Para leer escaneos en español, instala ese idioma en Windows. En escaneos y fotos puede haber errores sin marcar: revisa los importes. |
| Unir, dividir y comparar | Conservan los valores y el formato de los números, pero no las fórmulas, los colores ni los gráficos. |
| Buscar y reemplazar | Cambia texto. No toca los números de las celdas, los gráficos ni las propiedades del archivo. |
| PDF a Word | Reconstruye párrafos, tablas e imágenes. Diseños complejos pueden requerir ajustes manuales. |
| Firmar | Inserta una imagen de tu firma. No es una firma digital basada en certificados. |
| Recortar | Oculta los bordes, pero conserva el contenido subyacente. |
| Descargar | Cuando YouTube, TikTok o Instagram cambian, puede dejar de funcionar hasta que pulses **Actualizar**. Algunas publicaciones solo se ven con una cuenta y no se pueden descargar. |
| OCR | Reconoce únicamente los idiomas instalados en Windows. |

## Desarrollo y compilación

¿Quieres compilar ByFiles desde el código fuente?

### Requisitos de desarrollo

- Rust.
- Node.js 24.
- Herramientas de C++ de Visual Studio.
- Entorno de desarrollo Windows.

### Compilar desde el repositorio

```powershell
# Descargar dependencias de terceros y verificar sus huellas
.\scripts\fetch-vendor.ps1

# Instalar dependencias
npm install

# Iniciar el entorno de desarrollo
npm run tauri dev

# Generar el instalador
npm run tauri build
```

El instalador NSIS se genera en:

```text
target\release\bundle\nsis
```

### Documentación para desarrolladores

| Archivo | Contenido |
|:---|:---|
| [CONTRIBUTING.md](CONTRIBUTING.md) | Estructura, pruebas y cómo añadir formatos. |
| [SECURITY.md](SECURITY.md) | Reporte de vulnerabilidades de seguridad. |
| [LICENSE](LICENSE) | Condiciones de licencia del código. |
| [vendor/licenses](vendor/licenses) | Licencias de componentes externos. |

## Tecnologías

<div align="center">

<img src="https://skillicons.dev/icons?i=rust,tauri,ts,js,nodejs&theme=dark" alt="Tecnologías utilizadas">

</div>

ByFiles utiliza:

- **Rust:** lógica principal y procesamiento.
- **Tauri:** infraestructura de la aplicación de escritorio.
- **TypeScript:** desarrollo de la interfaz.
- **Node.js:** herramientas y entorno de construcción.

## Licencia

El código fuente de ByFiles se distribuye bajo la [licencia MIT](LICENSE).

Esta licencia no concede derechos sobre el nombre ni el logotipo de ByLabs, que son marcas de ByLabs.

## Componentes de terceros

ByFiles utiliza:

- [Tauri](https://tauri.app/)
- [PDFium](https://pdfium.googlesource.com/pdfium/)
- [UnRAR](https://www.rarlab.com/)
- [FFmpeg](https://ffmpeg.org/), incluido como programa independiente bajo licencia GPLv3.

Las licencias y avisos correspondientes están disponibles en [`vendor/licenses`](vendor/licenses).

---

<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="64" alt="ByFiles">

# ByFiles

**Tus archivos. Tu equipo. Tu control.**

Un producto de **ByLabs**.

[Descargar](../../releases) · [Código fuente](../../)

<sub>© ByLabs. Todos los derechos reservados.</sub>

</div>
