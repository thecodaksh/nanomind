//! A file the user dropped onto the window, read once so its text can travel
//! with the next message.
//!
//! This is not the agent sandbox in `tools`: there is no folder allowlist,
//! because picking the file is the permission. The rules are otherwise the
//! same, so an attachment cannot become a way around them: text only, nothing
//! is written, and the size cap follows what this machine can parse (`limit`).
//! The text goes to the model as part of the user's message, so a cloud reply
//! sees it too — the drop is the user's choice.

use serde::Serialize;

/// Never more than this, whatever the window: a message this size is slow to
/// read and is rarely what the user meant to attach.
pub const MAX_BYTES: u64 = 32 * 1024;

/// A cap below this is not worth a click. It is also the floor for a window
/// too small to budget anything useful.
pub const MIN_BYTES: u64 = 4 * 1024;

/// The cap for one attachment on this machine.
///
/// The text joins the next message, so the model's context window is the real
/// limit: half of it is budgeted for the file, and the other half stays for
/// the conversation, the reply and the chat template. Each token is counted as
/// 2 bytes because wide scripts can come close to one token a character; plain
/// English needs less, so the estimate errs on the safe side. RAM only sets the
/// top: a machine under 8 GB serves a small window, and a large file there
/// makes every reply slower without fitting any better.
pub fn limit(ctx: u32, ram_gb: f32) -> u64 {
    let by_window = if ctx == 0 {
        MAX_BYTES
    } else {
        u64::from(ctx) / 2 * 2
    };
    let ceiling = if ram_gb < 8.0 { 8 * 1024 } else { MAX_BYTES };
    by_window.min(ceiling).clamp(MIN_BYTES, MAX_BYTES)
}

#[derive(Serialize, Clone, Debug)]
pub struct Attachment {
    pub name: String,
    pub bytes: u64,
    pub text: String,
}

/// The first bytes of a picture or other binary file. Checked before the
/// size cap so a large PNG is not described as a text file that is too long.
fn head_is_binary(path: &std::path::Path) -> bool {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    let mut buf = [0u8; 16];
    let n = std::io::Read::read(&mut file, &mut buf).unwrap_or(0);
    let head = &buf[..n];
    head.contains(&0)
        || head.starts_with(b"\x89PNG")
        || head.starts_with(&[0xFF, 0xD8, 0xFF])
        || head.starts_with(b"GIF8")
        || head.starts_with(b"%PDF")
        || head.starts_with(b"RIFF")
}

/// A service-account file or a PEM block. The text would be stored in the
/// chat and sent with the next message, including to cloud if that is ticked.
fn looks_like_a_key(text: &str) -> bool {
    text.contains("BEGIN PRIVATE KEY")
        || text.contains("BEGIN RSA PRIVATE KEY")
        || text.contains("BEGIN OPENSSH PRIVATE KEY")
        || text.contains("\"private_key\"")
}

pub fn read(path: &str, cap: u64) -> Result<Attachment, String> {
    let path = std::path::Path::new(path.trim());
    if path.as_os_str().is_empty() {
        return Err("no file was given".to_string());
    }
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .ok_or_else(|| "that path has no file name".to_string())?;

    let meta = std::fs::metadata(path).map_err(|error| format!("cannot open {name}: {error}"))?;
    if meta.is_dir() {
        return Err(format!("{name} is a folder, not a file"));
    }
    let cap = cap.clamp(MIN_BYTES, MAX_BYTES);
    // A picture fails the size check first and would be described as "too big
    // for 8 KiB", which hides the real rule: attachments are text.
    if head_is_binary(path) {
        return Err(format!(
            "{name} is a picture or another binary file. Attach a text file."
        ));
    }
    if meta.len() > cap {
        return Err(format!(
            "{name} is {} KiB; on this machine an attachment is capped at {} KiB",
            meta.len() / 1024,
            cap / 1024
        ));
    }

    let bytes = std::fs::read(path).map_err(|error| format!("cannot read {name}: {error}"))?;
    if bytes.iter().take(1024).any(|byte| *byte == 0) {
        return Err(format!("{name} looks binary; attach a text file"));
    }
    let text = String::from_utf8(bytes).map_err(|_| format!("{name} is not UTF-8 text"))?;
    if looks_like_a_key(&text) {
        return Err(format!(
            "{name} contains a private key, so it was not attached."
        ));
    }

    Ok(Attachment {
        name,
        bytes: meta.len(),
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nanomind-attach-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("note.txt"), "hello").unwrap();
        std::fs::write(dir.join("blob.bin"), [0u8, 159, 146, 150]).unwrap();
        std::fs::write(dir.join("big.txt"), "x".repeat((MAX_BYTES + 1) as usize)).unwrap();
        dir
    }

    #[test]
    fn reads_a_text_file_and_keeps_its_name_and_size() {
        let dir = fixture("read");
        let file = read(&dir.join("note.txt").display().to_string(), MAX_BYTES).unwrap();
        assert_eq!(file.name, "note.txt");
        assert_eq!(file.text, "hello");
        assert_eq!(file.bytes, 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_binary_folders_oversized_files_and_empty_paths() {
        let dir = fixture("refuse");
        assert!(read(&dir.join("blob.bin").display().to_string(), MAX_BYTES).is_err());
        assert!(read(&dir.join("sub").display().to_string(), MAX_BYTES).is_err());
        assert!(read(&dir.join("big.txt").display().to_string(), MAX_BYTES).is_err());
        assert!(read(&dir.join("absent.txt").display().to_string(), MAX_BYTES).is_err());
        assert!(read("   ", MAX_BYTES).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The cap follows the window the machine serves, never above the ceiling.
    #[test]
    fn the_cap_follows_the_window_and_the_machine() {
        assert_eq!(limit(32768, 16.0), MAX_BYTES);
        assert_eq!(limit(8192, 16.0), 8 * 1024);
        assert_eq!(limit(4096, 16.0), MIN_BYTES);
        // A small machine serves a small window; a big file is not allowed to
        // make it slower.
        assert_eq!(limit(32768, 6.0), 8 * 1024);
        // 8 KiB exactly at 8 GB, not under the small-machine ceiling.
        assert_eq!(limit(0, 16.0), MAX_BYTES);
        assert_eq!(limit(2048, 16.0), MIN_BYTES);
    }

    #[test]
    fn the_cap_is_what_read_enforces() {
        let dir = fixture("cap");
        std::fs::write(dir.join("mid.txt"), "y".repeat(6 * 1024)).unwrap();
        let file = dir.join("mid.txt").display().to_string();
        assert!(read(&file, 8 * 1024).is_ok());
        // A lower cap is not silently ignored: the same file is then refused.
        assert!(read(&file, MIN_BYTES).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_is_refused_as_a_picture_even_when_it_is_also_too_big() {
        let dir = fixture("png");
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.resize(9 * 1024, b'x');
        std::fs::write(dir.join("shot.png"), bytes).unwrap();
        let err = read(&dir.join("shot.png").display().to_string(), 8 * 1024).unwrap_err();
        assert!(err.contains("picture"), "{err}");
        assert!(!err.contains("capped"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_private_key_is_not_attached() {
        let dir = fixture("key");
        std::fs::write(
            dir.join("account.json"),
            "{\n  \"private_key\": \"-----BEGIN PRIVATE KEY-----\\nabc\\n-----END PRIVATE KEY-----\\n\"\n}\n",
        )
        .unwrap();
        let err = read(&dir.join("account.json").display().to_string(), MAX_BYTES).unwrap_err();
        assert!(err.contains("private key"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
