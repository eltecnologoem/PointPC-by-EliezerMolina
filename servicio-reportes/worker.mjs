const RUTA = "/api/point-pc/reportes";
const LIMITE = 2048;
const FASES = new Set([
  "Inicio", "Revision", "Busqueda", "Descarga", "Instalacion", "Reinstalacion",
  "Residuos", "Limpieza", "ConsultaRecuperacion", "Recuperacion", "Diagnostico", "General",
]);
const MOTIVOS = new Set(["Fallo", "Interrupcion", "Incidencia", "Manual"]);
const VERSION = /^\d{1,5}(\.\d{1,5}){1,3}$/;
const MODELO = /^(PCI\\VEN_[0-9A-F]{4}&DEV_[0-9A-F]{4}|USB\\VID_[0-9A-F]{4}&PID_[0-9A-F]{4})$/;
const CAMPOS = [
  "esquema", "id", "version", "windows", "fase", "motivo", "codigo", "modelo",
  "codigo_dispositivo", "anterior", "propuesta", "actual",
];

function json(estado, datos, headers = {}) {
  return Response.json(datos, { status: estado, headers: { "Cache-Control": "no-store", ...headers } });
}

function entero(valor, minimo, maximo) {
  return Number.isInteger(valor) && valor >= minimo && valor <= maximo;
}

function coincide(texto, patron) {
  return typeof texto === "string" && patron.test(texto) && !/[\r\n]/.test(texto);
}

function validaCodigo(codigo) {
  if (codigo === null) return true;
  if (!codigo || typeof codigo !== "object" || Object.keys(codigo).length !== 1) return false;
  return entero(codigo.Windows, -2147483648, 2147483647) || entero(codigo.Hresult, 0, 4294967295);
}

function validar(datos) {
  if (!datos || typeof datos !== "object" || Array.isArray(datos)
      || Object.keys(datos).length !== CAMPOS.length
      || !CAMPOS.every((campo) => Object.hasOwn(datos, campo))) return false;
  return datos.esquema === 1
    && coincide(datos.id, /^[0-9a-f]{32}$/)
    && coincide(datos.version, VERSION)
    && (datos.windows === null || entero(datos.windows, 1, 4294967295))
    && FASES.has(datos.fase)
    && MOTIVOS.has(datos.motivo)
    && validaCodigo(datos.codigo)
    && (datos.modelo === null || coincide(datos.modelo, MODELO))
    && (datos.codigo_dispositivo === null || entero(datos.codigo_dispositivo, 1, 4294967295))
    && [datos.anterior, datos.propuesta, datos.actual].every((v) => v === null || coincide(v, VERSION));
}

async function leerJson(request) {
  if (!request.body) return null;
  const bytes = new Uint8Array(LIMITE);
  const lector = request.body.getReader();
  let longitud = 0;
  try {
    for (;;) {
      const { done, value } = await lector.read();
      if (done) break;
      if (longitud + value.length > LIMITE) {
        await lector.cancel();
        return null;
      }
      bytes.set(value, longitud);
      longitud += value.length;
    }
    return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes.subarray(0, longitud)));
  } catch {
    return null;
  } finally {
    lector.releaseLock();
  }
}

async function recibir(request, env) {
  if (new URL(request.url).pathname !== RUTA) return json(404, { error: "ruta" });
  if (request.method !== "POST") return json(405, { error: "metodo" }, { Allow: "POST" });
  if (request.headers.get("Content-Type")?.split(";")[0].trim().toLowerCase() !== "application/json") {
    return json(415, { error: "tipo" });
  }
  const tamano = Number(request.headers.get("Content-Length"));
  if (tamano > LIMITE) return json(413, { error: "tamano" });

  try {
    const ip = request.headers.get("CF-Connecting-IP") || "sin-direccion";
    const { success } = await env.LIMITE_REPORTES.limit({ key: ip });
    if (!success) return json(429, { error: "limite" }, { "Retry-After": "60" });
    const datos = await leerJson(request);
    if (!validar(datos)) return json(400, { error: "datos" });

    const { id } = datos;
    const diagnostico = JSON.stringify(Object.fromEntries(CAMPOS
      .filter((campo) => campo !== "id")
      .map((campo) => [campo, datos[campo]])));
    const guardado = await env.REPORTES.prepare(
      "INSERT INTO reportes (id, diagnostico) VALUES (?1, ?2) ON CONFLICT(id) DO NOTHING RETURNING id"
    ).bind(id, diagnostico).first();
    if (!guardado) {
      const existente = await env.REPORTES.prepare("SELECT diagnostico FROM reportes WHERE id = ?1").bind(id).first();
      if (existente?.diagnostico !== diagnostico) return json(409, { error: "referencia" });
    }
    return json(200, { referencia: "PPC-" + id.toUpperCase() });
  } catch {
    return json(503, { error: "servicio" });
  }
}

async function notificar(env) {
  if (!env.EMAIL || !env.REPORTES_CORREO || !env.REPORTES_REMITENTE) return;
  const { results } = await env.REPORTES.prepare(
    "SELECT id FROM reportes WHERE notificado = 0 ORDER BY recibido_en, id LIMIT 25"
  ).all();
  if (!results.length) return;

  const referencias = results.map(({ id }) => "PPC-" + id.toUpperCase());
  await env.EMAIL.send({
    from: env.REPORTES_REMITENTE,
    to: env.REPORTES_CORREO,
    subject: "PointPC · Nuevos reportes",
    text: "Recibiste " + referencias.length + " reportes. Consúltalos en la base privada PointPC.\n\n" + referencias.join("\n"),
  });
  await env.REPORTES.batch(results.map(({ id }) =>
    env.REPORTES.prepare("UPDATE reportes SET notificado = 1 WHERE id = ?1").bind(id)
  ));
}

export default {
  fetch: recibir,
  scheduled(_evento, env, ctx) {
    ctx.waitUntil(notificar(env));
  },
};
