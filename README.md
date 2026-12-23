<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="112" alt="Icono de ByFiles">
</p>

<h1 align="center">ByFiles</h1>

<p align="center">
  Convierte documentos, imágenes, audio y video en tu PC con Windows, sin subir nada a internet.<br>
  Un producto de <strong>ByLabs</strong>. <a href="README.en.md">Read this in English</a>.
</p>

![Pantalla para convertir archivos](docs/images/convertir.png)

## Qué hace

**Aprende con un ejemplo.** Marcas la fecha, el proveedor y el total en una factura, y ByFiles lee esos datos en las demás que tengan el mismo diseño y los pasa a Excel. También al revés: una plantilla de Word y una lista de Excel generan un documento por fila.

![Documentos a Excel, con los datos marcados en una factura](docs/images/ejemplo.png)

**Trabaja con muchos Word y Excel a la vez.** Une y divide hojas, compara dos versiones y muestra qué cambió, busca y reemplaza en muchos archivos sin perder el formato, y renombra documentos por su fecha, tipo y emisor.

![Comparación de dos versiones de un Excel](docs/images/comparar.png)

**Convierte 341 combinaciones de formatos.** Las más usadas son PDF a Word, Word a PDF, PDF a Excel, HEIC a JPG y MP4 a MP3.

| Tipo | Formatos |
|---|---|
| Documentos | PDF, Word, RTF, ODT, EPUB, HTML, Markdown, texto |
| Hojas y datos | Excel, ODS, CSV, JSON, XML, YAML |
| Presentaciones | PowerPoint, ODP |
| Imágenes | JPG, PNG, WebP, AVIF, HEIC, TIFF, GIF, BMP, ICO, SVG |
| Audio y video | MP3, WAV, FLAC, AAC, OGG, MP4, MKV, MOV, WebM, AVI |
| Comprimidos | ZIP, 7Z, TAR, TAR.GZ, RAR (solo lectura) |

**Trae 15 herramientas PDF.** Unir, dividir, ordenar, girar, reducir tamaño, imágenes a PDF, extraer imágenes, marca de agua, numerar, firmar, recortar, propiedades, tachar, poner contraseña y quitarla.

**Lee escaneos.** Convierte fotos y documentos escaneados en PDF buscable, Word o texto con el OCR de Windows.

**Trabaja sola.** Vigila carpetas y convierte lo que llegue, guarda perfiles y añade "Convertir con ByFiles" al Explorador.

![Lista de archivos lista para convertir](docs/images/archivos.png)

![Herramientas PDF, con Tachar abierta](docs/images/herramientas.png)

## Si venías de ByPDF

ByFiles es el nombre nuevo de ByPDF. Al instalarlo se quita la versión anterior y se conservan el historial, los ajustes y los perfiles.

## Privacidad

- Todo se procesa en tu equipo. No hay cuentas, telemetría ni descargas en segundo plano.
- El archivo original no se modifica y ningún resultado sobrescribe otro archivo. La única excepción es **Renombrar**, que cambia el nombre de tus archivos y permite deshacerlo.
- Las contraseñas no se guardan. El registro de errores no incluye nombres de archivos.
- **Tachar** convierte en imagen las páginas marcadas, para que el texto tapado no se pueda recuperar.

## Instalar

Descarga el instalador desde **Releases** y ábrelo. No necesita permisos de administrador. Funciona en Windows 10 y 11 de 64 bits.

El instalador todavía no lleva firma digital, así que Windows puede mostrar un aviso de SmartScreen. Puedes comparar el archivo con `SHA256SUMS.txt`.

Con Microsoft Office instalado, los documentos de Word, Excel y PowerPoint conservan mejor su aspecto. LibreOffice sirve de alternativa. Sin ninguno de los dos, ByFiles usa su propio motor, que mantiene el contenido y el formato básico.

## Desde la terminal

`byfiles-cli.exe` queda en la carpeta de instalación.

```powershell
byfiles-cli convert informe.docx --to pdf
byfiles-cli convert *.heic --to jpg --quality 85 --out fotos
byfiles-cli merge portada.pdf informe.pdf --out final
byfiles-cli join-sheets enero.xlsx febrero.xlsx --source
byfiles-cli compare antes.xlsx despues.xlsx --key Factura
byfiles-cli replace *.docx --find "2025" --replace "2026" --out nuevos
byfiles-cli fill contrato.docx --list clientes.xlsx --field "{{Nombre}}=Nombre" --pdf
byfiles-cli formats pdf
byfiles-cli doctor
```

Escribe la ruta de cada resultado en una línea y termina con código 1 si algo falla. La contraseña de un PDF se pasa mejor en la variable `BYFILES_PASSWORD`.

## Límites conocidos

- **Documentos a Excel** necesita una plantilla por cada diseño. En escaneos y fotos el OCR puede equivocarse sin avisar, así que revisa los importes antes de usarlos.
- **Unir, dividir y comparar** guardan los valores y el formato de los números, pero no las fórmulas, los colores ni los gráficos.
- **Buscar y reemplazar** cambia texto. No toca los números de las celdas, los gráficos ni las propiedades del archivo.
- **PDF a Word** reconstruye párrafos, tablas e imágenes. Los diseños muy cargados pueden necesitar retoques.
- **Firmar** coloca la imagen de tu firma. No es una firma digital con certificado.
- **Recortar** oculta los bordes, no los borra. Para datos privados usa Tachar.
- El OCR solo lee los idiomas que tengas instalados en Windows.

## Compilar

Necesitas Rust, Node 24 y las herramientas de C++ de Visual Studio.

```powershell
.\scripts\fetch-vendor.ps1   # descarga PDFium y FFmpeg y comprueba sus huellas
npm install
npm run tauri dev            # desarrollo
npm run tauri build          # instalador en target\release\bundle\nsis
```

La estructura del código, las pruebas y cómo añadir un formato están en [CONTRIBUTING.md](CONTRIBUTING.md). Para avisar de un fallo de seguridad, lee [SECURITY.md](SECURITY.md).

## Licencia

El código de ByFiles usa la [licencia MIT](LICENSE). La licencia no cubre el nombre ni el logotipo de ByLabs, que son marcas de ByLabs.

## Programas de terceros

ByFiles usa [Tauri](https://tauri.app), [PDFium](https://pdfium.googlesource.com/pdfium/) y [UnRAR](https://www.rarlab.com). Incluye [FFmpeg](https://ffmpeg.org) como programa independiente, con licencia GPLv3. Los textos de las licencias están en [vendor/licenses](vendor/licenses).
