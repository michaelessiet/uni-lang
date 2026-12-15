// The list benchmark app in Tauri 2: the web view shows src/index.html; the page calls
// `first_frame` once its first frame with the list is presented.
use std::io::Write;

#[tauri::command]
fn first_frame() {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(b"FIRST_FRAME\n");
    let _ = out.flush();
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![first_frame])
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
