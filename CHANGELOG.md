# Cambios

Los números de versión siguen [SemVer](https://semver.org/lang/es/).

## 0.4.0

### Nuevo

- **Descargar:** guarda videos públicos de YouTube, TikTok e Instagram como MP4 o MP3. Permite pegar varios enlaces, elegir la calidad, quedarse con un trozo y escoger videos de una lista.
- La primera vez, ByFiles pide permiso para bajar yt-dlp y Deno de sus páginas oficiales y comprueba sus huellas. No vienen en el instalador.

### Cambiado

- Es la primera parte de ByFiles que usa internet, y solo cuando tú pides una descarga o una actualización del motor. Lo demás sigue funcionando sin conexión.

### Corregido

- Elegir “Junto al original” ahora se respeta aunque en Ajustes haya otra carpeta.

## 0.3.0

ByPDF pasa a llamarse **ByFiles**. El instalador reemplaza a ByPDF y conserva el historial, los ajustes y los perfiles.

### Nuevo

- **Documentos a Excel:** marcas los datos en un documento y ByFiles los lee en los demás que tengan el mismo diseño.
- **Excel a documentos:** una plantilla de Word y una lista generan un documento por fila, en Word o PDF.
- Unir varios Excel, dividir uno y comparar dos versiones.
- Buscar y reemplazar en muchos Word, Excel y PowerPoint a la vez.
- Renombrar archivos según su contenido, con opción de deshacer.
- Órdenes nuevas en la terminal: `join-sheets`, `split-sheet`, `compare`, `replace` y `fill`.

### Cambiado

- El programa de terminal se llama ahora `byfiles-cli` y la variable de la contraseña, `BYFILES_PASSWORD`. Los scripts que usaban `bypdf-cli` deben cambiarse.

## 0.2.0

### Nuevo

- Cinco herramientas PDF: imágenes a PDF, firmar, tachar datos, recortar y editar propiedades.
- Unir PDFs protegidos, cada uno con su contraseña.
- `bypdf-cli`, para convertir desde la terminal o un script.
- Registro de errores sin nombres de archivos y botón para copiar el diagnóstico.
- Sección Acerca de y lista de atajos de teclado (F1).

### Cambiado

- Diseño nuevo en blanco y negro con la marca ByLabs. El color queda para los formatos.

## 0.1.0

- Primera versión: conversión de documentos, hojas, presentaciones, imágenes, audio, video y comprimidos; diez herramientas PDF; OCR; carpetas vigiladas; perfiles e historial.
