use base64::engine::general_purpose::STANDARD;

use super::*;

/// A folder of this test alone, which does not exist yet.
fn scratch(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("keys-tests-{}-{name}", std::process::id()));
    let _absent = fs::remove_dir_all(&folder);
    folder
}

#[test]
fn a_set_is_written_once_and_kept_after() {
    let folder = scratch("once");
    assert!(write(&folder).unwrap());
    let mut names: Vec<String> = SERVERS
        .iter()
        .flat_map(|server| [format!("{server}.pem"), format!("{server}.key")])
        .collect();
    names.extend(
        [
            AUTHORITY_FILE,
            REQUEST_KEYS_FILE,
            REQUEST_PUBLIC_KEYS_FILE,
            ENGINE_KEY_FILE,
            ENGINE_PUBLIC_KEY_FILE,
        ]
        .map(String::from),
    );
    let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
    let before: Vec<String> = names.iter().map(|name| read(name)).collect();
    for name in &names {
        let mode = fs::metadata(folder.join(name))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, MODE, "{name}");
    }
    assert!(read(AUTHORITY_FILE).starts_with("-----BEGIN CERTIFICATE-----"));
    let key = KeyPair::from_pem(&read("vault.key")).unwrap();
    assert_eq!(key.algorithm(), &PKCS_ECDSA_P256_SHA256);
    assert!(!write(&folder).unwrap());
    let after: Vec<String> = names.iter().map(|name| read(name)).collect();
    assert_eq!(before, after);
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_folder_without_its_authority_gets_a_whole_new_set() {
    let folder = scratch("half");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("conductor.key"), "left by a stopped run").unwrap();
    assert!(write(&folder).unwrap());
    let key = fs::read_to_string(folder.join("conductor.key")).unwrap();
    assert!(KeyPair::from_pem(&key).is_ok());
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_authority_never_writes_its_private_key() {
    let folder = scratch("private");
    write(&folder).unwrap();
    let authority = fs::read_to_string(folder.join(AUTHORITY_FILE)).unwrap();
    assert!(!authority.contains("PRIVATE KEY"));
    let keys = fs::read_dir(&folder).unwrap().count();
    assert_eq!(keys, 2 * SERVERS.len() + 5);
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_set_made_before_the_engine_key_gets_only_that_key_once() {
    let folder = scratch("engine");
    assert!(write(&folder).unwrap());
    let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
    let authority = read(AUTHORITY_FILE);
    let request = read(REQUEST_KEYS_FILE);
    fs::remove_file(folder.join(ENGINE_KEY_FILE)).unwrap();
    fs::remove_file(folder.join(ENGINE_PUBLIC_KEY_FILE)).unwrap();
    assert!(write(&folder).unwrap());
    assert_eq!(
        (read(AUTHORITY_FILE), read(REQUEST_KEYS_FILE)),
        (authority, request)
    );
    let engine = read(ENGINE_KEY_FILE);
    let private = STANDARD.decode(engine.trim()).unwrap();
    let public = STANDARD
        .decode(read(ENGINE_PUBLIC_KEY_FILE).trim())
        .unwrap();
    assert_eq!(
        KeyPair::try_from(private.as_slice())
            .unwrap()
            .subject_public_key_info(),
        public
    );
    assert_ne!(engine, read(REQUEST_KEYS_FILE));
    assert!(!write(&folder).unwrap());
    assert_eq!(read(ENGINE_KEY_FILE), engine);
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn an_ed25519_key_is_in_pkcs8_v1_with_its_public_half_in_rfc_8410() {
    let keys = ed25519_key().unwrap();
    let private = STANDARD.decode(&keys.private).unwrap();
    assert_eq!(private.len(), PKCS8_V1.len() + ED25519_SEED_BYTES);
    assert!(private.starts_with(&PKCS8_V1));
    let public = STANDARD.decode(&keys.public).unwrap();
    let spki_prefix = [
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    ];
    assert_eq!(public.len(), spki_prefix.len() + 32);
    assert!(public.starts_with(&spki_prefix));
    let read = KeyPair::try_from(private.as_slice()).unwrap();
    assert_eq!(read.subject_public_key_info(), public);
    assert_ne!(ed25519_key().unwrap().private, keys.private);
}

#[test]
fn a_date_is_the_civil_day_so_many_days_after_1970() {
    for (days, civil) in [
        (0, (1970, 1, 1)),
        (59, (1970, 3, 1)),
        (11_016, (2000, 2, 29)),
        (20_809, (2026, 12, 22)),
        (-1, (1969, 12, 31)),
    ] {
        assert_eq!(date(days), civil, "{days}");
    }
}
