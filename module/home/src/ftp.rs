// Copyright (C) 2026  David Darras
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! Sends files to a console that runs an FTP server (ftpd), with curl.
//!
//! A list on the computer keeps what each console got: the next send has only the files that changed, and removes on the
//! console the files that are not there any more.

use crate::update;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The number of files of one start of curl: it keeps its connection for all of them.
const BATCH: usize = 40;

/// The folders of the studio that belong to the console: the plugin writes them there, they are never sent or removed.
const CONSOLE_OWNS: [&str; 2] = ["plugin/", "saves/"];

/// The address `ip:port` from what the user wrote.
pub(crate) fn address(text: &str) -> Result<String, String> {
    let text = text.trim();
    let text = text.strip_prefix("ftp://").unwrap_or(text).trim_end_matches('/');
    let wrong = || "Write the address that the FTP server of the console shows, like 192.168.1.94:5000.".to_string();
    let (host, port) = text.rsplit_once(':').ok_or_else(wrong)?;
    let host_is_right = !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    if !host_is_right || port.parse::<u16>().map_or(true, |port| port == 0) {
        return Err(wrong());
    }
    Ok(text.to_string())
}

/// One file to have on the console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    local: PathBuf,
    /// The path from the root of the SD card, with `/`.
    remote: String,
    /// The size and the time of the file: another value means another file.
    stamp: String,
}

fn entry(local: PathBuf, remote: String) -> Option<Entry> {
    let data = std::fs::metadata(&local).ok()?;
    let time = data.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_nanos());
    Some(Entry { local, remote, stamp: format!("{} {time}", data.len()) })
}

fn walk(folder: &Path, start: &str, found: &mut Vec<(PathBuf, String)>) {
    for item in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let relative = format!("{start}{}", item.file_name().to_string_lossy());
        let path = item.path();
        if path.is_dir() {
            walk(&path, &format!("{relative}/"), found);
        } else {
            found.push((path, relative));
        }
    }
}

/// The files of a game: the folder of the studio goes to `gen6-studio/<game>`, the romfs of the mod to `luma/titles/<game>/romfs`.
pub(crate) fn files_of(studio_root: &Path, romfs: &Path, title_id: &str) -> Vec<Entry> {
    let mut studio = Vec::new();
    walk(studio_root, "", &mut studio);
    studio.retain(|(_, relative)| !relative.starts_with('.') && !CONSOLE_OWNS.iter().any(|folder| relative.starts_with(folder)));
    let mut mods = Vec::new();
    walk(romfs, "", &mut mods);
    let studio = studio.into_iter().map(|(path, relative)| (path, format!("gen6-studio/{title_id}/{relative}")));
    let mods = mods.into_iter().map(|(path, relative)| (path, format!("luma/titles/{title_id}/romfs/{relative}")));
    let mut files: Vec<Entry> = studio.chain(mods).filter_map(|(path, remote)| entry(path, remote)).collect();
    // The file that tells the plugin to read again goes last: the others are there then.
    files.sort_by_key(|file| (file.remote.ends_with("/reload.bin"), file.remote.clone()));
    files
}

/// What a console has: the path on the card, then the stamp of the file that went there.
type Sent = BTreeMap<String, String>;

fn read_list(list: &Path) -> Sent {
    let text = std::fs::read_to_string(list).unwrap_or_default();
    text.lines().filter_map(|line| line.split_once('\t')).map(|(remote, stamp)| (remote.to_string(), stamp.to_string())).collect()
}

fn write_list(list: &Path, sent: &Sent) -> Result<(), String> {
    let text: String = sent.iter().map(|(remote, stamp)| format!("{remote}\t{stamp}\n")).collect();
    let folder = list.parent().ok_or("The list has no folder.")?;
    std::fs::create_dir_all(folder).and_then(|()| std::fs::write(list, text)).map_err(|e| format!("{}: {e}", list.display()))
}

/// A path as a part of an address.
fn encoded(path: &str) -> String {
    path.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'/' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// A value of a file of options of curl.
fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Starts curl with the options of a text.
fn curl(options: &str) -> Result<(), String> {
    let folder = std::env::temp_dir();
    let file = folder.join(format!("gen6_ftp_{}_{:?}.txt", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    std::fs::write(&file, options).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut command = update::quiet("curl");
    command.args(["--silent", "--show-error", "--connect-timeout", "15", "--fail-early", "--config"]).arg(&file);
    let result = update::output_of(command, &folder).map(|_| ());
    let _ = std::fs::remove_file(&file);
    result.map_err(|why| format!("The console did not answer. Start its FTP server (ftpd) and check the address. {why}"))
}

fn upload(address: &str, files: &[&Entry]) -> Result<(), String> {
    let mut options = String::from("ftp-create-dirs\n");
    for file in files {
        let local = file.local.to_string_lossy();
        let url = format!("ftp://{address}/{}", encoded(&file.remote));
        options.push_str(&format!("upload-file = {}\nurl = {}\n", quoted(&local), quoted(&url)));
    }
    curl(&options)
}

/// Removes files on the console. A file that is not there is no problem.
fn remove(address: &str, files: &[String]) -> Result<(), String> {
    let mut options: String = files.iter().map(|remote| format!("quote = {}\n", quoted(&format!("*DELE /{remote}")))).collect();
    let none = if cfg!(windows) { "NUL" } else { "/dev/null" };
    options.push_str(&format!("list-only\noutput = {}\nurl = {}\n", quoted(none), quoted(&format!("ftp://{address}/"))));
    curl(&options)
}

/// Sends the plugin, then the files that the console does not have yet. `list` keeps what the console got. `all`: every file
/// goes again (the card of the console changed). `say` gets one line for each step.
pub(crate) fn send(address: &str, plugin: (&Path, &str), files: &[Entry], list: &Path, all: bool, say: &dyn Fn(String)) -> Result<(), String> {
    let mut sent = read_list(list);
    let gone: Vec<String> = sent.keys().filter(|remote| !files.iter().any(|file| &file.remote == *remote)).cloned().collect();
    let plugin = entry(plugin.0.to_path_buf(), plugin.1.to_string()).ok_or("The plugin file is not there.")?;
    say(format!("Sending the plugin to {address}..."));
    upload(address, &[&plugin])?;
    if !gone.is_empty() {
        say(format!("Removing {} files that the studio does not have any more...", gone.len()));
        for batch in gone.chunks(BATCH) {
            remove(address, batch)?;
            batch.iter().for_each(|remote| {
                sent.remove(remote);
            });
            write_list(list, &sent)?;
        }
    }
    let changed: Vec<&Entry> = files.iter().filter(|file| all || sent.get(&file.remote) != Some(&file.stamp)).collect();
    say(format!("{} files to send.", changed.len()));
    let mut done = 0;
    for batch in changed.chunks(BATCH) {
        upload(address, batch)?;
        for file in batch {
            sent.insert(file.remote.clone(), file.stamp.clone());
        }
        write_list(list, &sent)?;
        done += batch.len();
        say(format!("Sent {done} of {}.", changed.len()));
    }
    say("The console has all the files. Close the FTP server, then start the game.".to_string());
    Ok(())
}

#[cfg(test)]
mod test {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};

    /// A small FTP server: it writes down each file that it gets and each one that it removes.
    fn serve(control: TcpStream, log: Arc<Mutex<Vec<String>>>) {
        let mut reader = BufReader::new(control.try_clone().unwrap());
        let mut control = control;
        let mut data: Option<TcpListener> = None;
        let mut say = move |text: &str| control.write_all(format!("{text}\r\n").as_bytes()).is_ok();
        say("220 ready");
        let mut line = String::new();
        while reader.read_line(&mut line).is_ok_and(|count| count > 0) {
            let (command, argument) = line.trim_end().split_once(' ').unwrap_or((line.trim_end(), ""));
            match command {
                "USER" => say("230 in"),
                "PWD" => say("257 \"/\""),
                "CWD" | "DELE" => {
                    if command == "DELE" {
                        log.lock().unwrap().push(format!("DELE {argument}"));
                    }
                    say("250 ok")
                }
                "TYPE" => say("200 ok"),
                "EPSV" => {
                    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                    let port = listener.local_addr().unwrap().port();
                    data = Some(listener);
                    say(&format!("229 ok (|||{port}|)"))
                }
                "STOR" => {
                    say("150 send");
                    let mut bytes = Vec::new();
                    data.take().unwrap().accept().unwrap().0.read_to_end(&mut bytes).unwrap();
                    log.lock().unwrap().push(format!("STOR {argument} {}", String::from_utf8_lossy(&bytes)));
                    say("226 done")
                }
                "NLST" | "LIST" => {
                    say("150 list");
                    drop(data.take().unwrap().accept());
                    say("226 done")
                }
                "QUIT" => say("221 bye"),
                _ => say("502 no"),
            };
            line.clear();
        }
    }

    #[test]
    fn the_console_gets_what_changed_and_loses_what_is_gone() {
        let folder = std::env::temp_dir().join(format!("gen6_ftp_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let (studio, romfs) = (folder.join("studio"), folder.join("romfs"));
        for (path, text) in [("studio/reload.bin", "r"), ("studio/move/data/1.bin", "move"), ("studio/plugin/menu.ini", "own"), ("romfs/a/0/1", "mod")] {
            std::fs::create_dir_all(folder.join(path).parent().unwrap()).unwrap();
            std::fs::write(folder.join(path), text).unwrap();
        }
        let plugin = folder.join("plugin.3gx");
        std::fs::write(&plugin, "3GX$").unwrap();

        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap().to_string();
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        std::thread::spawn(move || {
            for control in server.incoming().flatten() {
                let log = seen.clone();
                std::thread::spawn(move || serve(control, log));
            }
        });
        let list = folder.join("sent.txt");
        let run = |all: bool| {
            let files = files_of(&studio, &romfs, "0004000000055D00");
            send(&address, (&plugin, "luma/plugins/X/p.3gx"), &files, &list, all, &|_| {}).unwrap();
            std::mem::take(&mut *log.lock().unwrap())
        };

        let first = run(false);
        assert_eq!(first, ["STOR p.3gx 3GX$", "STOR 1.bin move", "STOR 1 mod", "STOR reload.bin r"], "{first:?}");
        assert_eq!(run(false), ["STOR p.3gx 3GX$"]);
        std::fs::remove_file(studio.join("move/data/1.bin")).unwrap();
        assert_eq!(run(false), ["STOR p.3gx 3GX$", "DELE /gen6-studio/0004000000055D00/move/data/1.bin"]);
        assert_eq!(run(true).len(), 3);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn only_an_address_with_a_port_is_taken() {
        assert_eq!(address(" ftp://192.168.1.94:5000/ "), Ok("192.168.1.94:5000".to_string()));
        for wrong in ["", "192.168.1.94", "192.168.1.94:0", "a b:21", ":5000"] {
            assert!(address(wrong).is_err(), "{wrong}");
        }
    }
}
