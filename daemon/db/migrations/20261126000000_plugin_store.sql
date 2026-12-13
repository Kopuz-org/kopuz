-- A plugin's own small key/value store; entries past the plugin's cap leave least recently used first.
CREATE TABLE plugin_store (
    plugin_id TEXT NOT NULL,
    key TEXT NOT NULL,
    value BLOB NOT NULL,
    used_at INTEGER NOT NULL,
    PRIMARY KEY (plugin_id, key)
);
