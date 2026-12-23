mod connections;
#[cfg(test)]
mod e2e;
mod listing;
mod remote;
mod transfer;

use tauri::AppHandle;

pub use connections::Connection;
pub use listing::Listing;
pub use transfer::TransferRequest;

#[tauri::command]
async fn list_connections(app: AppHandle) -> Result<Vec<Connection>, String> {
    connections::load(&app)
}

#[tauri::command]
async fn save_connection(
    app: AppHandle,
    conn: Connection,
) -> Result<connections::SaveResult, String> {
    let (name, host, user) = (conn.name.trim(), conn.host.trim(), conn.user.trim());
    if name.is_empty() || host.is_empty() || user.is_empty() {
        return Err("名称、主机和用户名不能为空".into());
    }
    connections::upsert(
        &app,
        Connection {
            name: name.into(),
            host: host.into(),
            user: user.into(),
            ..conn
        },
    )
}

#[tauri::command]
async fn delete_connection(app: AppHandle, id: String) -> Result<Vec<Connection>, String> {
    connections::remove(&app, &id)
}

#[tauri::command]
fn local_home() -> Result<String, String> {
    std::env::var("HOME").map_err(|_| "无法确定 HOME 目录".to_string())
}

#[tauri::command]
async fn list_local(path: String) -> Result<Listing, String> {
    tauri::async_runtime::spawn_blocking(move || listing::list_local(&path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_remote(conn: Connection, path: String) -> Result<Listing, String> {
    remote::list_remote(&conn, &path).await
}

#[tauri::command]
async fn start_transfer(app: AppHandle, req: TransferRequest) -> Result<String, String> {
    transfer::start(app, req)
}

#[tauri::command]
fn cancel_transfer(id: String) -> Result<(), String> {
    transfer::cancel(&id)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            list_connections,
            save_connection,
            delete_connection,
            local_home,
            list_local,
            list_remote,
            start_transfer,
            cancel_transfer
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
