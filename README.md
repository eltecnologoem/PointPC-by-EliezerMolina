# PointPC by EliezerMolina

**Encuentra e instala los controladores que le faltan a tu PC**

[Sitio oficial de PointPC](https://eliezermolina.org/recursos/point-pc) · [Notas de la versión v1.0](RELEASE_NOTES.md)

![Pantalla inicial de PointPC con las opciones Optimizar, Revisar controladores, Buscar residuos y Manual de uso](docs/pointpc.png)

PointPC es una aplicación portable para Windows. Revisa el equipo, descarga controladores de fuentes oficiales y ayuda a recuperar controladores y limpiar referencias de hardware retirado.

## Cómo usar PointPC

1. Extrae y abre `PointPC.exe`. Concede el permiso inicial de Windows para aplicar cambios. Puedes cancelar el permiso y usar el modo revisión.
2. En **Revisar controladores**, elige los dispositivos. **Solo faltantes** marca los que no tienen controlador. **Incluir instalados** permite buscar actualizaciones y acceder a la reinstalación.
3. Pulsa **Buscar selección**. PointPC consulta Windows Update y usa el Catálogo de Microsoft, ASUS o Intel cuando encuentra una coincidencia admisible. Puedes dejar que descargue los paquetes al terminar la búsqueda. Si hay términos pendientes, revísalos y acéptalos una vez para ese lote.
4. Pulsa **Autorizar instalación**. PointPC comprueba el estado de los dispositivos al finalizar e indica si Windows pide reiniciar.

**Optimizar** te muestra primero las versiones, las fuentes y los residuos detectados. Puedes cambiar la selección antes de autorizar el plan. **Buscar residuos** permite reanalizar, seleccionar en lote y revisar el informe de limpieza. Marca los dispositivos que ya retiraste. Los paquetes elegibles se respaldan antes de retirarlos y los nombres de red solo se simplifican si el nombre base está disponible.

Selecciona una fila con incidencias para ver recomendaciones según el código de Windows. Si falla una descarga o instalación, reintenta la fase correspondiente. **Ver opciones de recuperación** compara la versión activa con el respaldo de Windows, si existe, y los paquetes anteriores compatibles que siguen en su almacén. **Aplicar esta versión** autoriza el cambio mostrado. **Reinstalar selección** vuelve a aplicar el controlador actual de los dispositivos seleccionados.

PointPC guarda el resultado de la instalación en el historial local del usuario. Si un adaptador de red sigue con código 10, al volver a abrir la app verás **Diagnóstico del dispositivo** con el estado actual y el último intento disponible. La búsqueda ofrece versiones nuevas y deja fuera la versión activa mientras persiste el código 10.

El **Manual** integrado se abre con **F1**. **Salir** espera a que la operación activa llegue a un punto seguro. Los archivos, respaldos, informes y huellas se guardan en `Descargas\ControladoresListos`.

## Requisitos y origen

- Windows 10 22H2 o Windows 11 de 64 bits. La búsqueda y la descarga usan Internet.
- `PointPC.exe` contiene el programa nativo, la interfaz y el manual. Se ejecuta sin instalar Rust, PowerShell, .NET ni WebView2.
- Usa **Verificar PointPC** para leer el SHA-256 del EXE y el estado de la firma según Windows. Compara las huellas con las del sitio oficial. Esta compilación está pendiente de una firma Authenticode con el certificado del editor.
- Algunas descargas pueden requerir Internet de nuevo si se cierra PointPC antes de instalar. Los archivos exportados con sus huellas quedan en Descargas.

## Desarrollo privado

- `native/` contiene la aplicación Rust y su `Cargo.lock`.
- `src/assets/` contiene el logo, los iconos y el manual. `src/Intel-WiFi-2480-IDs.txt` contiene el índice oficial de hardware preservado. Los demás archivos bajo `src/` son la referencia de la implementación previa.
- `docs/` contiene la captura y la guía incluida en el ZIP.
- `tools/` y `tests/` contienen utilidades de desarrollo. `release/` contiene los artefactos locales de distribución.

Para compilar, instala Rust con el destino `x86_64-pc-windows-msvc`, las herramientas de compilación de MSVC y el SDK de Windows. Abre la consola de desarrollador x64 y ejecuta lo siguiente desde `native/`.

```text
cargo test --release --locked
cargo build --release --locked
```

El resultado es `native\target\release\PointPC.exe`. El enlazador usa el runtime estático. Ejecuta `tools\Compilar-Lanzador.ps1` desde una consola de desarrollo para copiar el EXE recién compilado a la carpeta indicada. Los scripts de desarrollo quedan en el repositorio privado.

Si dispones del certificado de firma, usa `tools\Firmar-Lanzador.ps1` sobre el EXE. Ejecuta `tools\Empaquetar-v1.ps1 -Exe <ejecutable> -Destino <carpeta nueva>` para generar el ZIP y las huellas. Publica `PointPC-v1.0-portable.zip` y `PointPC-v1.0-SHA256.txt` en GitHub Releases. El repositorio público puede compartir el README de descarga, la captura y las notas de lanzamiento.

Proyecto de Eliezer Molina.
