use std::collections::HashMap;

use anyhow::Result;
use rusqlite::{OptionalExtension, params, params_from_iter};

use super::Store;

impl Store {
    /// A user setting such as the UI language; `None` when never set.
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .prepare_cached("SELECT value FROM settings WHERE key = ?1")?
            .query_row([key], |row| row.get(0))
            .optional()?)
    }

    /// Loads multiple exact setting keys and prefix-matched keys in a single SQLite query.
    pub fn settings_batch(&self, keys: &[&str], prefixes: &[&str]) -> Result<HashMap<String, String>> {
        if keys.is_empty() && prefixes.is_empty() {
            return Ok(HashMap::new());
        }

        let mut clauses = Vec::new();
        let mut bind: Vec<&str> = Vec::with_capacity(keys.len() + prefixes.len());

        if !keys.is_empty() {
            let placeholders = (1..=keys.len())
                .map(|i| format!("?{i}"))
                .collect::<Vec<_>>()
                .join(", ");
            clauses.push(format!("key IN ({placeholders})"));
            bind.extend_from_slice(keys);
        }

        for prefix in prefixes {
            let idx = bind.len() + 1;
            clauses.push(format!("substr(key, 1, length(?{idx})) = ?{idx}"));
            bind.push(prefix);
        }

        let sql = format!("SELECT key, value FROM settings WHERE {}", clauses.join(" OR "));
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut values = HashMap::new();
        for row in rows {
            let (k, v) = row?;
            values.insert(k, v);
        }
        Ok(values)
    }

    pub fn delete_setting(&self, key: &str) -> Result<()> {
        self.conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            )?
            .execute(params![key, value])?;
        Ok(())
    }

    /// Inserts a setting only if absent. Returns whether this connection inserted it.
    pub fn insert_setting(&self, key: &str, value: &str) -> Result<bool> {
        let inserted = self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO NOTHING",
            params![key, value],
        )?;
        Ok(inserted != 0)
    }
}
