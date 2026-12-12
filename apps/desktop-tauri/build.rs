fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "desktop_command",
            "open_microphone_settings",
            "reset_microphone_permission",
            "capture_video",
            "capture_quality",
            "capture_stop",
            "capture_picker_model",
            "capture_picker_previews",
            "capture_picker_restore",
            "capture_picker_select",
            "capture_audio_start",
            "capture_audio_stop",
            "update_check",
            "update_prepare",
            "update_install",
        ]),
    ))
    .expect("validate the Dorham desktop manifest");
}
