// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Development builds are console programs, so a sign-in link opening one
    // would show a terminal. It only hands the link to the open Leonida.
    #[cfg(all(windows, debug_assertions))]
    if std::env::args().any(|a| a.starts_with("leonida://")) {
        // SAFETY: detaching from our own console has no other effect.
        unsafe { windows_sys::Win32::System::Console::FreeConsole() };
    }
    leonida_lib::run()
}
