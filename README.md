# PointPC by EliezerMolina

**Encuentra e instala los controladores que le faltan a tu PC**

[Sitio oficial de PointPC](https://eliezermolina.org/recursos/point-pc) · [Descargar PointPC.exe](https://github.com/eltecnologoem/PointPC-by-EliezerMolina/releases/latest/download/PointPC.exe) · [Última versión y ZIP portable](https://github.com/eltecnologoem/PointPC-by-EliezerMolina/releases/latest) · [Notas de la versión v1.0](RELEASE_NOTES.md)

![Pantalla inicial de PointPC con las opciones Optimizar, Revisar controladores, Buscar residuos y Manual de uso](docs/pointpc.png)

PointPC es una aplicación portable para Windows. Revisa el equipo, descarga controladores de fuentes oficiales y ayuda a recuperar controladores y limpiar referencias de hardware retirado.

## Cómo usar PointPC

1. Descarga `PointPC.exe` directamente. Si prefieres el ZIP, descarga `PointPC-portable.zip` desde **Assets** y extráelo. Abre `PointPC.exe`. Concede el permiso inicial de Windows para aplicar cambios. Puedes cancelar el permiso y usar el modo revisión.
2. En **Revisar controladores**, elige los dispositivos. **Solo faltantes** marca los que no tienen controlador. **Incluir instalados** permite buscar actualizaciones y acceder a la reinstalación.
3. Pulsa **Buscar selección**. PointPC consulta Windows Update y usa el Catálogo de Microsoft, ASUS o Intel cuando encuentra una coincidencia admisible. Puedes dejar que descargue los paquetes al terminar la búsqueda. Si hay términos pendientes, revísalos y acéptalos una vez para ese lote.
4. Pulsa **Autorizar instalación**. PointPC comprueba el estado de los dispositivos al finalizar e indica si Windows pide reiniciar.

**Optimizar** te muestra primero las versiones, las fuentes y los residuos detectados. Puedes cambiar la selección antes de autorizar el plan. **Buscar residuos** permite reanalizar, seleccionar en lote y revisar el informe de limpieza. Marca los dispositivos que ya retiraste. Los paquetes elegibles se respaldan antes de retirarlos y los nombres de red solo se simplifican si el nombre base está disponible.

Selecciona una fila con incidencias para ver recomendaciones según el código de Windows. Si falla una descarga o instalación, reintenta la fase correspondiente. **Ver opciones de recuperación** compara la versión activa con el respaldo de Windows, si existe, y los paquetes anteriores compatibles que siguen en su almacén. **Aplicar esta versión** autoriza el cambio mostrado. **Reinstalar selección** vuelve a aplicar el controlador actual de los dispositivos seleccionados.

PointPC guarda el resultado de la instalación en el historial local del usuario. Si un adaptador de red sigue con código 10, al volver a abrir la app verás **Diagnóstico del dispositivo** con el estado actual y el último intento disponible. La búsqueda ofrece versiones nuevas y deja fuera la versión activa mientras persiste el código 10.

El **Manual** integrado se abre con **F1**. **Salir** espera a que la operación activa llegue a un punto seguro. Los archivos, respaldos, informes y huellas se guardan en `Descargas\ControladoresListos`.

Al abrirse, PointPC consulta en segundo plano la última versión estable publicada en GitHub. También puedes usar **Actualizaciones** para consultarla. Si hay una versión nueva, pulsa **Descargar ZIP**, extrae el archivo y abre el nuevo `PointPC.exe` cuando hayas cerrado la versión anterior.

Si una operación falla, **Reportar problema** muestra el último resumen guardado. Desde un dispositivo con incidencias, **Reportar diagnóstico** incluye el código de Windows y las versiones del controlador disponibles. Revisa los datos y pulsa **Enviar reporte**. El equipo lo recibirá en privado y verás un número de referencia. Si la conexión falla, podrás reintentar incluso después de cerrar PointPC. **Copiar reporte** y **Opciones avanzadas → Abrir en GitHub** siguen disponibles. El resumen excluye nombres de usuario, correos, rutas, números de serie y registros completos.

## Requisitos y origen

- Windows 10 22H2 o Windows 11 de 64 bits. La búsqueda y la descarga usan Internet.
- `PointPC.exe` contiene el programa nativo, la interfaz y el manual. Se ejecuta sin instalar Rust, PowerShell, .NET ni WebView2.
- Usa **Verificar PointPC** para leer el SHA-256 del EXE y el estado de la firma según Windows. Compara las huellas con las del sitio oficial. Esta compilación está pendiente de una firma Authenticode con el certificado del editor.
- Algunas descargas pueden requerir Internet de nuevo si se cierra PointPC antes de instalar. Los archivos exportados con sus huellas quedan en Descargas.

## Desarrollo y contribuciones

- `native/` contiene la aplicación Rust y su `Cargo.lock`.
- `src/assets/` contiene el logo, los iconos y el manual. `src/Intel-WiFi-2480-IDs.txt` contiene el índice oficial de hardware preservado. Los demás archivos bajo `src/` son la referencia de la implementación previa.
- `docs/` contiene la captura y la guía incluida en el ZIP.
- `tools/` y `tests/` contienen utilidades de desarrollo. [GitHub Releases](https://github.com/eltecnologoem/PointPC-by-EliezerMolina/releases) reúne las compilaciones públicas por versión.

`main` contiene el código más reciente integrado. La primera publicación será `v1.0`. Después del lanzamiento, `develop` reunirá los cambios revisados para la siguiente versión. Cada versión tendrá una rama propia, por ejemplo `release/v1.1`, creada desde `develop`. El PR de esa rama hacia `main` incluirá las pruebas y las notas de la versión.

Abre los PR de contribución hacia `develop` cuando exista. Describe el cambio, indica cómo lo probaste en Windows y espera la revisión de un mantenedor antes de integrar. Para reportar un problema, incluye el modelo del equipo, la versión de Windows y el código de error cuando corresponda. Quita nombres de usuario, rutas personales y números de serie de los registros o capturas.

Para compilar, instala Rust con el destino `x86_64-pc-windows-msvc`, las herramientas de compilación de MSVC y el SDK de Windows. Abre la consola de desarrollador x64 y ejecuta lo siguiente desde `native/`.

```text
cargo test --release --locked --target x86_64-pc-windows-msvc
cargo build --release --locked --target x86_64-pc-windows-msvc
```

El resultado es `native\target\x86_64-pc-windows-msvc\release\PointPC.exe`. El enlazador usa el runtime estático. La versión visible y los metadatos del EXE se generan a partir de `native/Cargo.toml`.

## Publicar una versión

El [servicio de reportes](servicio-reportes/README.md) se despliega por separado del EXE.

1. Verifica el EXE en Windows y, si dispones del certificado de firma, fírmalo con `tools\Firmar-Lanzador.ps1` antes de empaquetar.
2. Ejecuta `tools\Empaquetar.ps1 -Exe <ruta a PointPC.exe>`. El script genera `PointPC.exe`, `PointPC-portable.zip` y `PointPC-SHA256.txt` en `release/<etiqueta>/`. Conserva cada compilación final en su carpeta de versión.
3. Crea el Release de GitHub desde el commit probado de `main` con la etiqueta de esa versión, por ejemplo `v1.0`. Adjunta `PointPC.exe`, `PointPC-portable.zip` y `PointPC-SHA256.txt` con esos nombres exactos, copia las notas y marca la publicación como la última versión estable al publicarla.

El índice [`release/latest.json`](release/latest.json) contiene los enlaces permanentes para el sitio web. Los enlaces de descarga `releases/latest/download/PointPC.exe` y `releases/latest/download/PointPC-portable.zip` se mantienen al publicar una nueva versión estable con los mismos nombres de archivo. La aplicación consulta la API oficial y muestra los enlaces de la versión concreta que encontró. Cada etiqueta conserva sus propios archivos y huellas en GitHub Releases.

Proyecto de Eliezer Molina.
