use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use cue_rfb::Fingerprint;

const HEADER: &str =
    "# The keys of the Macs screenctl logged in to: host, port, key fingerprint.\n";

// A host goes into the file as one field of a line, so it must not split or comment one out.
pub fn is_valid_host(host: &str) -> bool {
    !host.is_empty()
        && !host.starts_with('#')
        && !host.chars().any(|c| c.is_whitespace() || c.is_control())
}

pub fn default_path() -> io::Result<PathBuf> {
    let home = std::env::home_dir()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home directory"))?;
    Ok(home.join("Library/Application Support/Cue Screen/known-servers"))
}

#[derive(Debug, PartialEq, Eq)]
struct Entry {
    host: String,
    port: u16,
    key: Fingerprint,
}

pub struct KnownServers {
    path: PathBuf,
    entries: Vec<Entry>,
}

impl KnownServers {
    pub fn load(path: PathBuf) -> io::Result<Self> {
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };
        let mut entries = Vec::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let entry = parse_line(line).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "{} line {} is not host, port and key",
                        path.display(),
                        number + 1
                    ),
                )
            })?;
            entries.push(entry);
        }
        Ok(Self { path, entries })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn get(&self, host: &str, port: u16) -> Option<Fingerprint> {
        let host = normalized(host);
        self.entries
            .iter()
            .find(|e| e.host == host && e.port == port)
            .map(|e| e.key)
    }

    pub fn set(&mut self, host: &str, port: u16, key: Fingerprint) {
        assert!(is_valid_host(host), "the arguments admit only valid hosts");
        self.forget(host, port);
        self.entries.push(Entry {
            host: normalized(host),
            port,
            key,
        });
    }

    pub fn forget(&mut self, host: &str, port: u16) -> bool {
        let host = normalized(host);
        let before = self.entries.len();
        self.entries.retain(|e| !(e.host == host && e.port == port));
        self.entries.len() != before
    }

    // Written whole to a file of its own and moved over the old one, readable by the owner only.
    // The file is created afresh, so a leftover with other permissions or a link cannot take it.
    pub fn save(&self) -> io::Result<()> {
        let folder = self.path.parent().expect("the file is in a folder");
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
        let metadata = fs::symlink_metadata(folder)?;
        if !metadata.is_dir() {
            return Err(io::Error::other(format!(
                "{} is not a folder",
                folder.display()
            )));
        }
        if metadata.permissions().mode() & 0o077 != 0 {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
        }
        let mut text = String::from(HEADER);
        for entry in &self.entries {
            text.push_str(&format!("{} {} {}\n", entry.host, entry.port, entry.key));
        }
        let temporary = self.path.with_extension("new");
        match fs::remove_file(&temporary) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, &self.path)
    }
}

fn normalized(host: &str) -> String {
    host.trim_end_matches('.').to_ascii_lowercase()
}

fn parse_line(line: &str) -> Option<Entry> {
    let mut fields = line.split_whitespace();
    let host = fields.next()?;
    let port = fields.next()?.parse().ok()?;
    let key = fields.next()?.parse().ok()?;
    if fields.next().is_some() {
        return None;
    }
    Some(Entry {
        host: normalized(host),
        port,
        key,
    })
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("screenctl-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder.join("Cue Screen/known-servers")
    }

    #[test]
    fn keeps_one_key_per_host_and_port_in_a_private_file() {
        let path = scratch("pins");
        let first = Fingerprint::of_der(b"first");
        let second = Fingerprint::of_der(b"second");
        let mut known = KnownServers::load(path.clone()).unwrap();
        assert_eq!(known.get("mac.local", 5900), None);
        known.set("Mac.Local.", 5900, first);
        known.set("mac.local", 5901, second);
        known.save().unwrap();

        let mut known = KnownServers::load(path.clone()).unwrap();
        assert_eq!(known.get("MAC.local", 5900), Some(first));
        assert_eq!(known.get("mac.local", 5901), Some(second));
        known.set("mac.local", 5900, second);
        assert!(known.forget("mac.local", 5901));
        assert!(!known.forget("mac.local", 5901));
        known.save().unwrap();

        let known = KnownServers::load(path.clone()).unwrap();
        assert_eq!(known.get("mac.local", 5900), Some(second));
        assert_eq!(known.get("mac.local", 5901), None);
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn tightens_a_loose_folder_and_replaces_a_leftover_file() {
        let path = scratch("loose");
        let folder = path.parent().unwrap();
        fs::create_dir_all(folder).unwrap();
        fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
        let leftover = path.with_extension("new");
        fs::write(&leftover, "stale").unwrap();
        fs::set_permissions(&leftover, fs::Permissions::from_mode(0o644)).unwrap();
        let mut known = KnownServers::load(path.clone()).unwrap();
        known.set("mac.local", 5900, Fingerprint::of_der(b"key"));
        known.save().unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(folder), 0o700);
        assert_eq!(mode(&path), 0o600);
        assert!(!leftover.exists());
        fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }

    #[test]
    fn admits_only_hosts_that_fit_one_field() {
        assert!(is_valid_host("mac.local"));
        assert!(is_valid_host("fe80::1%en0"));
        for host in ["", "#mac", "mac local", "mac\nother", "mac\t", "mac\u{7f}"] {
            assert!(!is_valid_host(host), "{host:?}");
        }
    }

    #[test]
    fn refuses_a_damaged_file() {
        let path = scratch("damaged");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "mac.local 5900 not-a-key\n").unwrap();
        assert!(KnownServers::load(path.clone()).is_err());
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }
}
