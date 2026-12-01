use std::{env, fs, process};

#[cfg(target_os = "linux")]
use warframe_acquisition::LinuxProc as GameMemory;
#[cfg(windows)]
use warframe_acquisition::WindowsProc as GameMemory;

use warframe_acquisition::{
    AuthorizationScanner, InventoryHttpTransport, InventoryTransport, ProcessDiscovery,
};

fn main() {
    let Some(out) = env::args().nth(1) else {
        eprintln!("usage: export_inventory <output.json>");
        process::exit(2);
    };
    let proc = GameMemory::new();
    let process = match proc.discover() {
        Ok(Some(p)) => p,
        Ok(None) => {
            eprintln!("Warframe is not running");
            process::exit(1);
        }
        Err(error) => {
            eprintln!("process discovery failed: {error:?}");
            process::exit(1);
        }
    };
    let auth = match AuthorizationScanner::new(1024 * 1024).scan(&proc, &process) {
        Ok(auth) => auth,
        Err(error) => {
            eprintln!("authorization scan failed: {error:?}");
            process::exit(1);
        }
    };
    let transport = InventoryHttpTransport::new().expect("http transport");
    let body = match transport.fetch(&auth) {
        Ok(body) => body,
        Err(error) => {
            eprintln!("inventory fetch failed: {error:?}");
            process::exit(1);
        }
    };
    fs::write(&out, &body).expect("write inventory export");
    println!("Wrote {} bytes to {out}", body.len());
}
