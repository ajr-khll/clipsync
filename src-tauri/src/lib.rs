// src-tauri/src/lib.rs
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{State, Manager};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use arboard::Clipboard;
use mdns_sd::{ServiceDaemon, ServiceInfo};
use local_ip_address::local_ip;

// Shared state to hold the Peer's IP address once found
struct AppState {
    peer_ip: Mutex<Option<String>>,
}

const PORT: u16 = 54321;
const SERVICE_TYPE: &str = "_ghostclip._tcp.local.";

// CRITICAL CHANGE: This must be named 'run', public, and NOT async
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 1. Initialize State
    let state = AppState {
        peer_ip: Mutex::new(None),
    };

    tauri::Builder::default()
        .manage(state)
        .setup(|app| {
            let handle = app.handle().clone();
            
            // SPAWN TASK 1: The Network Listener (Server)
            // We use tauri::async_runtime to spawn async tasks
            tauri::async_runtime::spawn(async move {
                start_server().await;
            });

            // SPAWN TASK 2: The Clipboard Watcher
            // We need a thread for the blocking clipboard loop
            std::thread::spawn(|| {
                monitor_clipboard();
            });

            // SPAWN TASK 3: Auto-Discovery (mDNS)
            std::thread::spawn(|| {
                start_discovery();
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

// --- LOGIC: Network Server ---
async fn start_server() {
    // Note: In a real app, handle error gracefully instead of unwrap
    if let Ok(listener) = TcpListener::bind(format!("0.0.0.0:{}", PORT)).await {
        println!("GhostClip listening on port {}", PORT);

        loop {
            if let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = vec![0; 1024];
                    match socket.read(&mut buf).await {
                        Ok(n) if n > 0 => {
                            let received_text = String::from_utf8_lossy(&buf[..n]).to_string();
                            println!("Received: {}", received_text);

                            // Write to Local Clipboard
                            // Note: Creating a new Clipboard instance repeatedly is inefficient but fine for a demo
                            if let Ok(mut clipboard) = Clipboard::new() {
                                let _ = clipboard.set_text(received_text);
                            }
                        }
                        _ => {}
                    }
                });
            }
        }
    } else {
        println!("Failed to bind to port {}", PORT);
    }
}

// --- LOGIC: Clipboard Monitor ---
fn monitor_clipboard() {
    if let Ok(mut clipboard) = Clipboard::new() {
        let mut last_content = clipboard.get_text().unwrap_or_default();

        loop {
            std::thread::sleep(Duration::from_millis(500));

            if let Ok(current_content) = clipboard.get_text() {
                if current_content != last_content {
                    println!("New clipboard content detected!");
                    last_content = current_content.clone();
                    // Connect and send logic goes here...
                }
            }
        }
    }
}

// --- LOGIC: Auto-Discovery ---
fn start_discovery() {
    if let Ok(mdns) = ServiceDaemon::new() {
        let my_ip = local_ip().unwrap_or("127.0.0.1".parse().unwrap());
        let hostname = format!("{}.local.", "ghostclip_user");

        let service_info = ServiceInfo::new(
            SERVICE_TYPE,
            "my_ghost_device",
            &hostname,
            my_ip,
            PORT,
            None,
        ).unwrap();
        
        let _ = mdns.register(service_info);

        if let Ok(receiver) = mdns.browse(SERVICE_TYPE) {
            while let Ok(event) = receiver.recv() {
                match event {
                    mdns_sd::ServiceEvent::ServiceResolved(info) => {
                        println!("Found peer at: {:?}", info.get_addresses());
                    }
                    _ => {}
                }
            }
        }
    }
}
