//! The built-in module catalogue (`methods::modules::CATALOG`) is the single
//! source of truth; its copies are generated or checked here:
//!
//! * `export_bindings_module_catalog` writes
//!   `packages/protocol/src/generated/moduleCatalog.json` (runs with
//!   `cargo test -p orkestr-protocol export_bindings`); the desktop UI test
//!   `apps/desktop/src/modules/catalog.generated.test.ts` compares its area map
//!   with that file;
//! * `installer_nsis_matches_the_catalog` compares the modules page of the NSIS
//!   installer template (sections, defaults, the dependency cascade, the seed
//!   writer, descriptions) with the catalogue.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use orkestr_protocol::methods::modules::{CATALOG, CONFIG_VERSION, CORE_AREAS};
use serde_json::json;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// The catalogue as JSON (pure).
fn catalog_json() -> serde_json::Value {
    let modules: Vec<_> = CATALOG
        .iter()
        .map(|m| {
            json!({
                "id": m.id,
                "areas": m.areas,
                "methods": m.methods,
                "requires": m.requires,
                "defaultEnabled": m.default_enabled,
            })
        })
        .collect();
    json!({
        "//": "Generated from crates/protocol/src/methods/modules.rs (CATALOG) by `cargo test -p orkestr-protocol export_bindings`. Do not edit.",
        "version": CONFIG_VERSION,
        "coreAreas": CORE_AREAS,
        "modules": modules,
    })
}

#[test]
fn export_bindings_module_catalog() {
    let dir = repo().join("packages").join("protocol").join("src").join("generated");
    std::fs::create_dir_all(&dir).expect("create the generated dir");
    let mut text = serde_json::to_string_pretty(&catalog_json()).expect("serialize the catalogue");
    text.push('\n');
    let path = dir.join("moduleCatalog.json");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
        std::fs::write(&path, text).expect("write moduleCatalog.json");
    }
}

/// `SecOrkX` → module id, from the seed writer (`OrkSeedEntry ${SecOrkX} "id"`).
fn seed_entries(nsi: &str) -> Vec<(String, String)> {
    nsi.lines()
        .filter_map(|l| {
            let rest = l.trim().strip_prefix("!insertmacro OrkSeedEntry ${")?;
            let (sec, rest) = rest.split_once('}')?;
            let id = rest.trim().strip_prefix('"')?.split('"').next()?;
            Some((sec.to_owned(), id.to_owned()))
        })
        .collect()
}

/// Sections of the modules group: `SecOrkX` → selected by default.
fn sections(nsi: &str) -> Vec<(String, bool)> {
    let start = nsi.find("SectionGroup /e \"$(orkModGroup)\"").expect("modules section group");
    let end = start + nsi[start..].find("SectionGroupEnd").expect("end of the section group");
    nsi[start..end]
        .lines()
        .filter_map(|l| {
            let rest = l.trim().strip_prefix("Section ")?;
            let (off, rest) = match rest.strip_prefix("/o ") {
                Some(r) => (true, r),
                None => (false, rest),
            };
            let sec = rest.split_whitespace().last()?;
            Some((sec.to_owned(), !off))
        })
        .collect()
}

/// `(A, B)` section pairs of `OrkRequire ${A} $PrevA ${B} $PrevB`, with a check
/// that the previous-state variables are declared and snapshotted.
fn requires(nsi: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for l in nsi.lines() {
        let Some(rest) = l.trim().strip_prefix("!insertmacro OrkRequire ") else { continue };
        let parts: Vec<&str> = rest.split_whitespace().collect();
        assert_eq!(parts.len(), 4, "malformed OrkRequire: {l}");
        let sec = |s: &str| s.trim_start_matches("${").trim_end_matches('}').to_owned();
        for (s, prev) in [(parts[0], parts[1]), (parts[2], parts[3])] {
            let var = prev.trim_start_matches('$');
            assert!(nsi.contains(&format!("Var {var}")), "OrkRequire: `Var {var}` is not declared");
            let snap = format!("!insertmacro OrkSelState {s} {prev}");
            assert!(nsi.contains(&snap), "OrkestrSnapshotSelection must contain `{snap}`");
        }
        out.push((sec(parts[0]), sec(parts[2])));
    }
    out
}

/// The English text of a `LangString`.
fn lang<'a>(nsi: &'a str, name: &str, lang: &str) -> Option<&'a str> {
    let prefix = format!("LangString {name} ${{LANG_{lang}}} \"");
    nsi.lines().find_map(|l| l.trim().strip_prefix(prefix.as_str())?.strip_suffix('"'))
}

#[test]
fn installer_nsis_matches_the_catalog() {
    let path = repo().join("apps").join("desktop").join("src-tauri").join("windows").join("installer.nsi");
    let nsi = std::fs::read_to_string(&path).expect("read installer.nsi").replace("\r\n", "\n");

    // 1. The seed writer lists every module once, in catalogue order.
    let seed = seed_entries(&nsi);
    let ids: Vec<&str> = seed.iter().map(|(_, id)| id.as_str()).collect();
    let want: Vec<&str> = CATALOG.iter().map(|m| m.id).collect();
    assert_eq!(ids, want, "installer.nsi: OrkSeedEntry ids / order differ from the catalogue");
    let id_of: BTreeMap<&str, &str> = seed.iter().map(|(s, id)| (s.as_str(), id.as_str())).collect();

    // 2. One section per module, same order, default = `defaultEnabled`.
    let secs = sections(&nsi);
    let sec_ids: Vec<&str> = secs
        .iter()
        .map(|(s, _)| *id_of.get(s.as_str()).unwrap_or_else(|| panic!("section {s} has no seed entry")))
        .collect();
    assert_eq!(sec_ids, want, "installer.nsi: module sections differ from the catalogue");
    for ((sec, on), m) in secs.iter().zip(CATALOG) {
        assert_eq!(*on, m.default_enabled, "installer.nsi: default of {sec} ({}) differs from the catalogue", m.id);
    }

    // 3. The dependency cascade = the catalogue's `requires`.
    let got: BTreeSet<(String, String)> = requires(&nsi)
        .into_iter()
        .map(|(a, b)| {
            let id = |s: &str| (*id_of.get(s).unwrap_or_else(|| panic!("OrkRequire: unknown section {s}"))).to_owned();
            (id(&a), id(&b))
        })
        .collect();
    let want_req: BTreeSet<(String, String)> =
        CATALOG.iter().flat_map(|m| m.requires.iter().map(|r| (m.id.to_owned(), (*r).to_owned()))).collect();
    assert_eq!(got, want_req, "installer.nsi: OrkRequire pairs (module, required) differ from the catalogue");

    // 4. Names and descriptions in en + ru; "Requires" only where the catalogue says so.
    for (sec, _) in &secs {
        let id = id_of[sec.as_str()];
        let suffix = sec.strip_prefix("SecOrk").expect("SecOrk prefix");
        let desc = format!("orkDesc{suffix}");
        assert!(
            nsi.contains(&format!("MUI_DESCRIPTION_TEXT ${{{sec}}} $({desc})")),
            "installer.nsi: no description of {sec}"
        );
        for l in ["ENGLISH", "RUSSIAN"] {
            assert!(lang(&nsi, &format!("orkMod{suffix}"), l).is_some(), "installer.nsi: orkMod{suffix} missing ({l})");
            assert!(lang(&nsi, &desc, l).is_some(), "installer.nsi: {desc} missing ({l})");
        }
        let en = lang(&nsi, &desc, "ENGLISH").unwrap_or_default();
        let needs = !CATALOG.iter().find(|m| m.id == id).expect("catalogue entry").requires.is_empty();
        assert_eq!(en.contains("Requires"), needs, "installer.nsi: {desc} says `Requires` but the catalogue disagrees");
    }
}

#[test]
fn the_generated_json_has_every_module() {
    let v = catalog_json();
    let modules = v["modules"].as_array().expect("modules");
    assert_eq!(modules.len(), CATALOG.len());
    assert!(modules.iter().any(|m| m["id"] == "cluster" && m["requires"] == json!(["remote"])));
    assert_eq!(v["version"], 1);
}
