//! Files of web/media/: `./mk fetch` brings them.
#![allow(dead_code)]
use std::path::Path;

/// None with a message if the file is not there, and the test should pass.
pub fn media(file: &str) -> Option<Vec<u8>> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/media").join(file);
    match std::fs::read(&p) {
        Ok(v) => Some(v),
        Err(_) => {
            eprintln!("SKIPPED: no {file} in web/media, run ./mk fetch");
            None
        }
    }
}
