//! Saved SSH connections, persisted as JSON in the app config directory.
//!
//! Only host/port/user live here; authentication is entirely delegated to the
//! system `ssh` (~/.ssh/config, ssh-agent, known_hosts), so no keys are stored.

use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, time::SystemTime};
use tauri::{AppHandle, Manager};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
}

fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("connections.json"))
}

pub fn load(app: &AppHandle) -> Result<Vec<Connection>, String> {
    let path = config_path(app)?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| format!("connections.json 解析失败: {e}"))
}

fn store(app: &AppHandle, list: &[Connection]) -> Result<Vec<Connection>, String> {
    let path = config_path(app)?;
    let json = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())?;
    Ok(list.to_vec())
}

/// What `upsert` hands back: the stored record (with its id, which is assigned
/// here for new connections) plus the full list.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveResult {
    pub saved: Connection,
    pub connections: Vec<Connection>,
}

pub fn upsert(app: &AppHandle, mut conn: Connection) -> Result<SaveResult, String> {
    let mut list = load(app)?;
    if conn.id.is_empty() {
        conn.id = new_id();
    }
    match list.iter_mut().find(|c| c.id == conn.id) {
        Some(existing) => *existing = conn.clone(),
        None => list.push(conn.clone()),
    }
    let connections = store(app, &list)?;
    Ok(SaveResult {
        saved: conn,
        connections,
    })
}

pub fn remove(app: &AppHandle, id: &str) -> Result<Vec<Connection>, String> {
    let mut list = load(app)?;
    list.retain(|c| c.id != id);
    store(app, &list)
}

fn new_id() -> String {
    format!(
        "c{:x}",
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}
