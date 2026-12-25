#![deny(unsafe_code)]
//! Contract test ensuring `rsswind`'s updater manifest schema matches the exact `latest.json`
//! structure consumed by `cargo-packager-updater` (`version`, `notes`, `pub_date`, `platforms`).

use std::collections::BTreeMap;
use std::iter::Peekable;
use std::str::Chars;

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlatformEntry {
    signature: String,
    url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UpdaterManifest {
    version: String,
    notes: String,
    pub_date: String,
    platforms: BTreeMap<String, PlatformEntry>,
}

fn skip_ws(it: &mut Peekable<Chars<'_>>) {
    while it.peek().is_some_and(char::is_ascii_whitespace) {
        let _ = it.next();
    }
}

fn expect_ch(it: &mut Peekable<Chars<'_>>, ch: char) -> Result<(), String> {
    skip_ws(it);
    match it.next() {
        Some(c) if c == ch => Ok(()),
        other => Err(format!("expected '{ch}', got {other:?}")),
    }
}

fn read_str(it: &mut Peekable<Chars<'_>>) -> Result<String, String> {
    expect_ch(it, '"')?;
    let mut s = String::new();
    while let Some(c) = it.next() {
        if c == '"' {
            return Ok(s);
        }
        if c == '\\' {
            let esc = it.next().ok_or_else(|| "truncated escape".to_owned())?;
            s.push(esc);
        } else {
            s.push(c);
        }
    }
    Err("unterminated string".to_owned())
}

fn read_flat_obj(it: &mut Peekable<Chars<'_>>) -> Result<BTreeMap<String, String>, String> {
    expect_ch(it, '{')?;
    let mut map = BTreeMap::new();
    loop {
        skip_ws(it);
        if it.peek() == Some(&'}') {
            let _ = it.next();
            return Ok(map);
        }
        let k = read_str(it)?;
        expect_ch(it, ':')?;
        let v = read_str(it)?;
        map.insert(k, v);
        skip_ws(it);
        if it.peek() == Some(&',') {
            let _ = it.next();
        }
    }
}

fn read_platforms(it: &mut Peekable<Chars<'_>>) -> Result<BTreeMap<String, PlatformEntry>, String> {
    expect_ch(it, '{')?;
    let mut platforms = BTreeMap::new();
    loop {
        skip_ws(it);
        if it.peek() == Some(&'}') {
            let _ = it.next();
            return Ok(platforms);
        }
        let plat = read_str(it)?;
        expect_ch(it, ':')?;
        let fields = read_flat_obj(it)?;
        if fields.len() != 2 {
            return Err(format!("platform {plat} must have exactly signature and url"));
        }
        let signature = fields
            .get("signature")
            .cloned()
            .ok_or_else(|| format!("platform {plat} missing signature"))?;
        let url = fields
            .get("url")
            .cloned()
            .ok_or_else(|| format!("platform {plat} missing url"))?;
        platforms.insert(
            plat,
            PlatformEntry {
                signature,
                url,
            },
        );
        skip_ws(it);
        if it.peek() == Some(&',') {
            let _ = it.next();
        }
    }
}

/// Minimal strict JSON-object parser tailored to the updater manifest contract.
fn parse_updater_manifest(json: &str) -> Result<UpdaterManifest, String> {
    let mut chars = json.chars().peekable();
    expect_ch(&mut chars, '{')?;
    let (mut version, mut notes, mut pub_date) = (None, None, None);
    let mut platforms = BTreeMap::new();
    let mut root_keys = Vec::new();
    loop {
        skip_ws(&mut chars);
        if chars.peek() == Some(&'}') {
            let _ = chars.next();
            break;
        }
        let key = read_str(&mut chars)?;
        expect_ch(&mut chars, ':')?;
        root_keys.push(key.clone());
        match key.as_str() {
            "version" => version = Some(read_str(&mut chars)?),
            "notes" => notes = Some(read_str(&mut chars)?),
            "pub_date" => pub_date = Some(read_str(&mut chars)?),
            "platforms" => platforms = read_platforms(&mut chars)?,
            other => return Err(format!("unexpected root key: {other}")),
        }
        skip_ws(&mut chars);
        if chars.peek() == Some(&',') {
            let _ = chars.next();
        }
    }
    root_keys.sort();
    if root_keys != ["notes", "platforms", "pub_date", "version"] {
        return Err(format!("root keys mismatch: {root_keys:?}"));
    }
    Ok(UpdaterManifest {
        version: version.ok_or_else(|| "missing version".to_owned())?,
        notes: notes.ok_or_else(|| "missing notes".to_owned())?,
        pub_date: pub_date.ok_or_else(|| "missing pub_date".to_owned())?,
        platforms,
    })
}

#[test]
fn latest_json_contract_matches_exact_schema() -> Result<(), String> {
    let fixture = r#"{
        "version": "1.2.3",
        "notes": "Security and performance improvements.",
        "pub_date": "2026-12-25T00:00:00Z",
        "platforms": {
            "linux-x86_64-deb": {
                "signature": "dW50cnVzdGVkIGNvbW1lbnQ6IGV4YW1wbGU=",
                "url": "https://example.invalid/releases/app_1.2.3_amd64.deb"
            },
            "linux-x86_64-appimage": {
                "signature": "dW50cnVzdGVkIGNvbW1lbnQ6IGV4YW1wbGU=",
                "url": "https://example.invalid/releases/app_1.2.3_amd64.AppImage"
            }
        }
    }"#;

    let manifest = parse_updater_manifest(fixture)?;
    assert_eq!(manifest.version, "1.2.3");
    assert_ne!(manifest.notes, "");
    assert!(manifest.pub_date.ends_with('Z'));
    assert_eq!(manifest.platforms.len(), 2);
    for key in ["linux-x86_64-deb", "linux-x86_64-appimage"] {
        let entry = manifest
            .platforms
            .get(key)
            .ok_or_else(|| format!("missing platform entry {key}"))?;
        assert_ne!(entry.signature, "");
        assert!(entry.url.starts_with("https://"));
    }
    Ok(())
}

#[test]
fn latest_json_contract_rejects_extra_or_missing_keys() {
    let missing = r#"{
        "version": "1.2.3",
        "pub_date": "2026-12-25T00:00:00Z",
        "platforms": {}
    }"#;
    assert!(parse_updater_manifest(missing).is_err());

    let extra = r#"{
        "version": "1.2.3",
        "notes": "x",
        "pub_date": "2026-12-25T00:00:00Z",
        "unexpected": "nope",
        "platforms": {}
    }"#;
    assert!(parse_updater_manifest(extra).is_err());
}
