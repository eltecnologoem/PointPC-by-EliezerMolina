# Recepción privada de reportes de PointPC

PointPC envía el diagnóstico que el usuario revisó a `POST https://eliezermolina.org/api/point-pc/reportes`. El Worker lo acepta una sola vez por referencia y lo guarda en la base privada `pointpc-reportes` de Cloudflare D1. La ruta pública solo acepta reportes. La consulta de la base requiere acceso a la cuenta de Cloudflare.

## Prueba y despliegue

Desde `servicio-reportes/`, con Node y Wrangler:

```text
node --test worker.test.mjs
wrangler d1 migrations apply pointpc-reportes --local
wrangler dev --ip 127.0.0.1 --port 8794
```

Para producción, crea la base `pointpc-reportes` en la cuenta que administra `eliezermolina.org`. Copia `wrangler.jsonc` a `wrangler.production.json`, reemplaza el UUID de ejemplo por el de la base y aplica la migración antes de desplegar.

```text
wrangler d1 migrations apply pointpc-reportes --remote --config wrangler.production.json
wrangler deploy --config wrangler.production.json
```

## Consultar reportes y recibir avisos

Abre la base `pointpc-reportes` en Cloudflare D1 y ejecuta esta consulta en su consola. También puedes ejecutarla con `wrangler d1 execute pointpc-reportes --remote --config wrangler.production.json --command "<consulta>"`.

```sql
SELECT 'PPC-' || upper(id) AS referencia, recibido_en, diagnostico
FROM reportes
ORDER BY recibido_en DESC, id
LIMIT 50;
```

Para activar el correo, configura [Cloudflare Email Sending](https://developers.cloudflare.com/email-service/get-started/send-emails/) con un remitente autorizado y un destino verificado. Guarda `REPORTES_CORREO` y `REPORTES_REMITENTE` como secretos del Worker. Añade el enlace `send_email` con nombre `EMAIL` y el disparador `triggers.crons` con `*/10 * * * *` en la configuración de producción. Cuando el proveedor acepta el correo, el Worker marca esos reportes como notificados. El aviso incluye sus referencias. El diagnóstico se consulta en D1.

Cada reporte guarda únicamente datos técnicos predefinidos y la hora de recepción. La dirección IP solo se usa como clave temporal para limitar solicitudes; no se escribe en D1.
