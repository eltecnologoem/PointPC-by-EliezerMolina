CREATE TABLE reportes (
    id TEXT PRIMARY KEY,
    diagnostico TEXT NOT NULL CHECK (json_valid(diagnostico)),
    recibido_en TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    notificado INTEGER NOT NULL DEFAULT 0 CHECK (notificado IN (0, 1))
);

CREATE INDEX reportes_pendientes ON reportes (recibido_en, id) WHERE notificado = 0;
