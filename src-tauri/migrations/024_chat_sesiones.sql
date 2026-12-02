-- conversación continua del chat de Discord: una sesión del agente por bot y servidor
CREATE TABLE IF NOT EXISTS chat_sesiones (
    bot_id TEXT NOT NULL,
    guild_id TEXT NOT NULL,
    agente TEXT NOT NULL,
    session_id TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (bot_id, guild_id)
);
