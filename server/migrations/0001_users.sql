-- Gracze, którzy grają na Burg Client (potwierdzeni przez Mojang).
CREATE TABLE IF NOT EXISTS users (
  uuid      TEXT PRIMARY KEY,   -- 32 znaki hex, bez myślników
  name      TEXT NOT NULL,
  last_seen INTEGER NOT NULL    -- sekundy od 1970
);
