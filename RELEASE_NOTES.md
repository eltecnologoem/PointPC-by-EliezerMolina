# PointPC v1.0

Primera versión pública de **PointPC by EliezerMolina**.

- EXE portable escrito en Rust con revisión del equipo, búsqueda oficial, verificación y progreso por paquete y general.
- **Optimizar** muestra las versiones y los residuos antes de aplicar los cambios.
- **Buscar residuos** detecta dispositivos ausentes, paquetes sin uso y nombres de red numerados. PointPC vuelve a comprobar el hardware y guarda respaldos antes de retirar paquetes.
- Corrige el cierre inesperado al consultar el almacén de controladores OEM con permisos de administrador.
- Guarda el resultado de cada instalación. Si un adaptador de red sigue con código 10, abre el diagnóstico y deja fuera la versión activa en la siguiente búsqueda.
- Muestra la versión activa y la versión elegida antes de recuperar un controlador. Identifica el respaldo de Windows cuando existe y ofrece paquetes anteriores compatibles que ya están en su almacén.
- Incluye sugerencias según el código de Windows, reintentos, reinstalación del controlador actual y recuperación de la versión anterior que Windows conserve.
- **Manual** abre la guía sin conexión. **Verificar PointPC** muestra el SHA-256 y el estado de la firma.
- **Actualizaciones** consulta la última versión estable al abrir PointPC. Si hay una más reciente, ofrece el ZIP oficial, sus huellas y las notas.
- **Reportar problema** guarda el último fallo y permite enviar un resumen privado sin cuenta. Muestra una referencia al recibirlo y conserva los envíos pendientes. GitHub sigue disponible en **Opciones avanzadas**.

Extrae `PointPC.exe` y ábrelo en Windows 10 22H2 o Windows 11 x64. Acepta el permiso inicial de Windows si vas a aplicar cambios. El instalador de gráficos de Intel puede abrir su propia ventana.

Consulta `PointPC-SHA256.txt` para comprobar el ZIP y el EXE. Esta compilación está pendiente de firma Authenticode con el certificado del editor.

[Sitio oficial de PointPC](https://eliezermolina.org/recursos/point-pc)
