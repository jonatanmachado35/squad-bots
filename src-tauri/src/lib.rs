//! Janela mínima do aplicativo. Nenhum comando é exposto à interface nesta
//! tarefa: a janela só abre, sem nenhuma ação disponível ao front-end.

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() -> Result<(), tauri::Error> {
    tauri::Builder::default().run(tauri::generate_context!())
}
