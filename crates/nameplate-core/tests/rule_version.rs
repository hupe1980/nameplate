//! The Regelstand names the `metering` release the build links: a bump that forgets it
//! would leave every cached Frist claiming a rule it was not computed by.

#[test]
fn the_regelstand_names_the_linked_metering() {
    let lock = include_str!("../../../Cargo.lock");
    let linked = lock
        .split("[[package]]")
        .find(|p| p.contains("\nname = \"metering\"\n"))
        .and_then(|p| p.lines().find_map(|l| l.strip_prefix("version = \"")))
        .and_then(|v| v.strip_suffix('"'))
        .expect("metering in Cargo.lock");
    let named = nameplate_core::derivation::RULE_VERSION.metering;
    assert!(
        linked.starts_with(&format!("{named}.")),
        "RULE_VERSION.metering = {named}, Cargo.lock links {linked}"
    );
}
