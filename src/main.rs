mod encoder;
mod images;
fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("MakeLapse を起動できません");
}
