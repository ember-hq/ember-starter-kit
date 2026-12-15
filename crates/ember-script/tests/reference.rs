//! The API reference (v0.3 U2) matches the VM. Whether `API.md` is
//! current is checked by `crates/ember/tests/script_api.rs` (U4), which
//! sees the UI classes too.

use ember_script::LuaHost;
use ember_script::reference::{ENTRIES, Scope, TABLES};

#[test]
fn every_function_the_engine_registers_is_documented_and_no_other() {
    let host = LuaHost::new(|_| None).unwrap();
    let registered = host.registered();
    let mut missing = Vec::new();
    for (scope, name) in &registered {
        if let Scope::Table(t) = scope
            && !TABLES.iter().any(|(n, _)| n == t)
        {
            missing.push(format!("table `{t}` is not in TABLES"));
            continue;
        }
        if !ENTRIES.iter().any(|e| e.scope == *scope && e.name == name) {
            missing.push(format!("{scope:?} `{name}` has no entry"));
        }
    }
    for e in ENTRIES {
        if !registered.iter().any(|(s, n)| *s == e.scope && n == e.name) {
            missing.push(format!(
                "{:?} `{}` is documented but not registered",
                e.scope, e.name
            ));
        }
    }
    assert!(missing.is_empty(), "{missing:#?}");
}
