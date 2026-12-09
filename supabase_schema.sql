-- Jalankan sekali di Supabase -> SQL Editor untuk menyiapkan tabel KohakuBotz.

CREATE TABLE IF NOT EXISTS bot_stores (
  name TEXT PRIMARY KEY,
  data JSONB NOT NULL,
  updated_at BIGINT NOT NULL
);

CREATE TABLE IF NOT EXISTS bot_session_state (
  scope TEXT PRIMARY KEY,
  creds TEXT NOT NULL,
  db TEXT NOT NULL,
  ident TEXT NOT NULL,
  updated_at BIGINT NOT NULL
);
