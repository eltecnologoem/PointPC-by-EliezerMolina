import test from "node:test";
import assert from "node:assert/strict";
import worker from "./worker.mjs";

const endpoint = "https://eliezermolina.org/api/point-pc/reportes";
const reporte = {
  esquema: 1, id: "438671f3514c12635198b346a7324619", version: "1.0.0",
  windows: 19045, fase: "Diagnostico", motivo: "Manual", codigo: null,
  modelo: "PCI\\VEN_8086&DEV_7AF0", codigo_dispositivo: 10,
  anterior: null, propuesta: null, actual: "24.80.0.2",
};

function solicitud(datos = reporte, headers = {}) {
  return new Request(endpoint, {
    method: "POST",
    headers: { "Content-Type": "application/json", ...headers },
    body: JSON.stringify(datos),
  });
}

function servicio() {
  const filas = new Map();
  const env = {
    LIMITE_REPORTES: { limit: async () => ({ success: true }) },
    REPORTES: {
      prepare(sql) {
        return {
          bind(id, diagnostico) {
            return {
              async first() {
                if (sql.startsWith("SELECT")) return filas.get(id) ?? null;
                assert.match(sql, /^INSERT INTO/);
                if (filas.has(id)) return null;
                filas.set(id, { diagnostico });
                return { id };
              },
            };
          },
        };
      },
    },
  };
  return { env, filas };
}

test("confirma la recepción y conserva una sola fila en caso de reintento", async () => {
  const { env, filas } = servicio();
  for (let i = 0; i < 2; i++) {
    const r = await worker.fetch(solicitud(), env);
    assert.equal(r.status, 200);
    assert.deepEqual(await r.json(), { referencia: "PPC-" + reporte.id.toUpperCase() });
  }
  assert.equal(filas.size, 1);
  const cambio = await worker.fetch(solicitud({ ...reporte, actual: "25.1.0.0" }), env);
  assert.equal(cambio.status, 409);
});

test("rechaza datos personales, texto libre y lectura pública", async () => {
  const { env, filas } = servicio();
  for (const datos of [
    { ...reporte, correo: "prueba@example.invalid" },
    { ...reporte, modelo: reporte.modelo + "\\SERIE" },
    { ...reporte, actual: "1.0.0\n" },
    { ...reporte, codigo: { Windows: "5" } },
  ]) {
    assert.equal((await worker.fetch(solicitud(datos), env)).status, 400);
  }
  const lectura = await worker.fetch(new Request(endpoint), env);
  assert.equal(lectura.status, 405);
  assert.equal(filas.size, 0);
});

test("aplica límites de tamaño y de frecuencia antes de guardar", async () => {
  const { env, filas } = servicio();
  assert.equal((await worker.fetch(solicitud(reporte, { "Content-Length": "2049" }), env)).status, 413);
  assert.equal((await worker.fetch(solicitud({ ...reporte, actual: "X".repeat(3000) }), env)).status, 400);
  env.LIMITE_REPORTES.limit = async () => ({ success: false });
  assert.equal((await worker.fetch(solicitud(), env)).status, 429);
  assert.equal(filas.size, 0);
});

test("difiere la marca de notificación hasta que el proveedor acepta el correo", async () => {
  const notificados = [];
  let notificacion;
  const entorno = {
    REPORTES_CORREO: "equipo@example.invalid",
    REPORTES_REMITENTE: "avisos@example.invalid",
    EMAIL: {
      async send(mensaje) {
        notificacion = mensaje;
        throw new Error("Proveedor no disponible");
      },
    },
    REPORTES: {
      prepare(sql) {
        if (sql.startsWith("SELECT")) return { all: async () => ({ results: [{ id: reporte.id }] }) };
        return { bind: (id) => id };
      },
      async batch(ids) { notificados.push(...ids); },
    },
  };
  const ejecutar = async () => {
    let trabajo;
    worker.scheduled({}, entorno, { waitUntil(promesa) { trabajo = promesa; } });
    await trabajo;
  };
  await assert.rejects(ejecutar);
  assert.deepEqual(notificados, []);
  assert.equal(notificacion.to, entorno.REPORTES_CORREO);
  assert.match(notificacion.text, new RegExp("PPC-" + reporte.id.toUpperCase()));
  assert.doesNotMatch(notificacion.text, /PCI|24\.80\.0\.2/);

  entorno.EMAIL.send = async () => {};
  await ejecutar();
  assert.deepEqual(notificados, [reporte.id]);
});
