use super::{download_cloud_file, list_cloud_files, upload_all_blocking, webdav, CloudBackupKind, CloudRestore};
use gm_core::{backup, database::GameEntry, resolve::{ResolvedKind, ResolvedPath}, trainers::install};
use std::{collections::{BTreeMap, BTreeSet}, fs, io::{BufRead, BufReader, Read, Write}, net::{TcpListener, TcpStream}, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}}};

#[test]
fn webdav_backs_up_compressed_saves_and_trainers_and_restores_both() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let remote_files = Arc::new(Mutex::new(BTreeMap::<String, Vec<u8>>::new()));
    let deny_listing = Arc::new(AtomicBool::new(false));
    let quota_full = Arc::new(AtomicBool::new(false));
    let upload_attempts = Arc::new(AtomicUsize::new(0));
    let files = Arc::clone(&remote_files);
    let refuse_listing = Arc::clone(&deny_listing);
    let refuse_upload = Arc::clone(&quota_full);
    let puts = Arc::clone(&upload_attempts);
    let server = std::thread::spawn(move || {
        let mut folders = BTreeSet::new();
        for socket in listener.incoming() {
            let mut socket = socket.unwrap();
            let mut request = BufReader::new(&mut socket);
            let mut line = String::new();
            if request.read_line(&mut line).unwrap() == 0 {
                break;
            }
            let mut parts = line.split_whitespace();
            let method = parts.next().unwrap().to_owned();
            let path = parts.next().unwrap().trim_end_matches('/').to_owned();
            let mut length = 0;
            loop {
                line.clear();
                request.read_line(&mut line).unwrap();
                if line.trim().is_empty() { break; }
                if let Some((name, value)) = line.split_once(':') {
                    if name.eq_ignore_ascii_case("content-length") { length = value.trim().parse().unwrap(); }
                }
            }
            let mut body = vec![0; length];
            request.read_exact(&mut body).unwrap();
            let mut files = files.lock().unwrap();
            let (status, body) = match method.as_str() {
                "MKCOL" => (if folders.insert(path) { "201 Created" } else { "405 Exists" }, Vec::new()),
                "PUT" => {
                    puts.fetch_add(1, Ordering::Relaxed);
                    if refuse_upload.load(Ordering::Relaxed) {
                        ("507 Insufficient Storage", Vec::new())
                    } else {
                        files.insert(path, body);
                        ("201 Created", Vec::new())
                    }
                }
                "GET" => ("200 OK", files[&path].clone()),
                "PROPFIND" if refuse_listing.load(Ordering::Relaxed) => ("403 Forbidden", Vec::new()),
                "PROPFIND" if !folders.contains(&path) => ("404 Not Found", Vec::new()),
                "PROPFIND" => {
                    let child = |candidate: &str| candidate.rsplit_once('/').is_some_and(|(parent, _)| parent == path);
                    let response = |href: &str, prop: &str| format!(
                        "<d:response><d:href>{}</d:href><d:propstat><d:prop>{prop}</d:prop></d:propstat></d:response>",
                        href.replace('&', "&amp;")
                    );
                    let directory = "<d:resourcetype><d:collection/></d:resourcetype>";
                    let mut xml = format!(r#"<d:multistatus xmlns:d="DAV:">{}"#, response(&path, directory));
                    for folder in folders.iter().filter(|folder| child(folder)) { xml.push_str(&response(folder, directory)); }
                    for (file, data) in files.iter().filter(|(file, _)| child(file)) {
                        xml.push_str(&response(file, &format!("<d:getcontentlength>{}</d:getcontentlength>",data.len())));
                    }
                    xml.push_str("</d:multistatus>");
                    ("207 Multi-Status", xml.into_bytes())
                }
                _ => panic!("unexpected method {method}"),
            };
            write!(socket, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            socket.write_all(&body).unwrap();
        }
    });
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path();
    let backups = folder.join("Backups");
    let trainers = folder.join("Trainers");
    let source = folder.join("slot.sav");
    fs::write(&source, b"SM save").unwrap();
    let game = GameEntry {
        title: "测试 & # 100%".into(), pcgw_id: 42, install_folder: None, steam_id: None,
        gog_id: None, platforms: vec![], zh_cn: None, zh_hant: None, paths: Default::default(),
    };
    let resolved = ResolvedPath {
        template: source.to_string_lossy().into_owned(), final_template: source.to_string_lossy().into_owned(),
        resolved: source.to_string_lossy().into_owned(), kind: ResolvedKind::File, content_kind: "saves".into(),
    };
    backup::backup_game(&game, &[resolved], &backups, 3, true).unwrap();
    let trainer = folder.join("trainer.exe");
    fs::write(&trainer, b"MZ trainer fixture").unwrap();
    let meta = install::TrainerInstallMeta {
        trainer_id: "fixture".into(), source_id: "source".into(), game_name: game.title,
        zh_name: None, file: "Patch v1.0.exe".into(), download_url: String::new(), page_url: String::new(),
        date_added: None, game_version: None, options_count: None, size_bytes: None,
    };
    install::install_package(&trainer, &meta, &trainers, &folder.join("unused")).unwrap();

    let cfg = webdav::Config { url: format!("http://{address}/dav"), username: None, password: None };
    assert!(list_cloud_files(&cfg).unwrap().is_empty(), "cloud directory may not exist yet");
    deny_listing.store(true, Ordering::Relaxed);
    assert!(upload_all_blocking(&cfg, &backups, &trainers).is_err());
    assert_eq!(upload_attempts.load(Ordering::Relaxed), 0, "a failed cloud listing must not allow any upload");
    deny_listing.store(false, Ordering::Relaxed);
    quota_full.store(true, Ordering::Relaxed);
    let stopped = upload_all_blocking(&cfg, &backups, &trainers).unwrap();
    assert!(stopped.stopped.unwrap().contains("507"));
    assert_eq!(upload_attempts.load(Ordering::Relaxed), 1, "a rejected upload must stop the rest of the batch");
    quota_full.store(false, Ordering::Relaxed);

    let uploaded = upload_all_blocking(&cfg, &backups, &trainers).unwrap();
    assert_eq!((uploaded.uploaded, uploaded.failed), (2, 0), "{:?}", uploaded.errors);
    let repeat = upload_all_blocking(&cfg, &backups, &trainers).unwrap();
    assert_eq!((repeat.uploaded, repeat.skipped, repeat.failed), (0, 2, 0));
    let items = list_cloud_files(&cfg).unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.iter().any(|entry| entry.remote.path.starts_with("Saves/")));
    assert!(items.iter().any(|entry| entry.remote.path.starts_with("Trainers/")));
    let restored_backups = folder.join("RestoredBackups");
    let restored_trainers = folder.join("RestoredTrainers");
    for entry in items {
        let restore = || download_cloud_file(&cfg, &entry.remote.path, entry.kind, &restored_backups, &restored_trainers).unwrap();
        match restore() {
            CloudRestore::Save(_) => assert_eq!(backup::list_backups(&restored_backups, 42).unwrap().unwrap().backups.len(), 1),
            CloudRestore::Trainer(info) => {
                assert!(info.restored);
                let package = install::scan_installed(&restored_trainers).pop().unwrap();
                let exe = std::path::Path::new(&package.folder).join(package.manifest.primary_exe.unwrap());
                assert_eq!(fs::read(&exe).unwrap(), b"MZ trainer fixture");
                fs::write(&exe, b"MZ local changes").unwrap();
                assert!(matches!(restore(), CloudRestore::Trainer(info) if !info.restored));
                assert_eq!(fs::read(&exe).unwrap(), b"MZ local changes");
            }
        }
    }

    let (new_path, old_path) = {
        let mut files = remote_files.lock().unwrap();
        let (path, data) = files.iter().find(|(path, _)| path.starts_with("/dav/GameManageCenter/Saves/")).unwrap();
        let new_path = path.clone();
        let old_path = new_path.replacen("/Saves/", "/", 1);
        let data = data.clone();
        files.insert(old_path.clone(), data);
        (new_path, old_path)
    };
    assert_eq!(list_cloud_files(&cfg).unwrap().len(), 2, "a legacy duplicate must only appear once");
    {
        let mut files = remote_files.lock().unwrap();
        assert!(files.remove(&new_path).is_some());
        assert!(files.contains_key(&old_path));
    }
    let legacy = list_cloud_files(&cfg).unwrap().into_iter().find(|entry| matches!(entry.kind, CloudBackupKind::Save)).unwrap();
    assert!(!legacy.remote.path.contains('/'));
    assert!(matches!(download_cloud_file(&cfg, &legacy.remote.path, legacy.kind, &folder.join("Legacy"), &restored_trainers),
        Ok(CloudRestore::Save(_))));
    let before = upload_attempts.load(Ordering::Relaxed);
    let repeat = upload_all_blocking(&cfg, &backups, &trainers).unwrap();
    assert_eq!((repeat.uploaded, repeat.skipped, repeat.failed, repeat.bytes), (0, 2, 0, 0));
    assert_eq!(upload_attempts.load(Ordering::Relaxed), before, "legacy backups must prevent a new PUT");

    TcpStream::connect(address).unwrap().shutdown(std::net::Shutdown::Write).unwrap();
    server.join().unwrap();
}
