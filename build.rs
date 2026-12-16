fn main() {
    if std::env::var_os("CARGO_CFG_TARGET_OS").as_deref() == Some(std::ffi::OsStr::new("windows")) {
        let _ = embed_resource::compile("wcalendar.rc", embed_resource::NONE);
    }
}
