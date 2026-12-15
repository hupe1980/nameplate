//! What ships: the image is built from pinned inputs and runs without a shell as a
//! non-root user; the demo publishes nothing beyond this machine.

const DOCKERFILE: &str = include_str!("../../../Dockerfile");
const RELEASE: &str = include_str!("../../../.github/workflows/release.yml");
const DEMO: &str = include_str!("../../../deploy/demo/compose.yaml");

/// Every base image by digest, every action by commit, the dependency graph locked, and
/// the image published with SBOM, provenance and a Sigstore attestation
/// (009-zusammenspiel/SR-007).
#[test]
fn the_image_is_built_from_pinned_inputs_and_attested() {
    let froms: Vec<&str> = DOCKERFILE.lines().filter(|l| l.starts_with("FROM ")).collect();
    assert!(froms.len() >= 3, "{froms:?}");
    for from in froms {
        assert!(from.contains("@sha256:"), "not pinned by digest: {from}");
    }
    assert!(DOCKERFILE.contains("cargo build --locked"), "the build must be --locked");
    let uses: Vec<&str> = RELEASE.lines().filter_map(|l| l.trim().strip_prefix("- uses: ")).collect();
    assert!(uses.len() >= 5, "{uses:?}");
    for u in uses {
        let commit = u.split_once('@').map(|(_, r)| r.split_whitespace().next().unwrap_or_default());
        assert!(
            commit.is_some_and(|c| c.len() == 40 && c.bytes().all(|b| b.is_ascii_hexdigit())),
            "not pinned by commit: {u}"
        );
    }
    for needed in ["sbom: true", "provenance: mode=max", "actions/attest-build-provenance@"] {
        assert!(RELEASE.contains(needed), "release.yml lacks {needed}");
    }
}

/// The runtime stage is distroless (no shell) and runs as nonroot, 65532
/// (009-zusammenspiel/SR-008).
#[test]
fn the_image_has_no_shell_and_no_root() {
    let runtime = DOCKERFILE.rsplit("\nFROM ").next().expect("a runtime stage");
    assert!(runtime.starts_with("gcr.io/distroless/cc-debian12:nonroot@"), "{runtime}");
    assert!(runtime.contains("\nUSER nonroot:nonroot\n"), "the runtime user");
    assert!(!runtime.contains("\nRUN "), "nothing runs in the runtime stage: it has no shell");
    assert!(runtime.contains("CMD [\"/usr/local/bin/nameplated\", \"healthcheck\"]"), "exec form, no shell");
}

/// Every published port of the demo is on 127.0.0.1, and its keys say they are the demo's
/// (009-zusammenspiel/SR-009).
#[test]
fn the_demo_publishes_on_this_machine_only() {
    let mut ports = 0;
    let mut in_ports = false;
    for line in DEMO.lines() {
        let t = line.trim();
        if t == "ports:" {
            in_ports = true;
            continue;
        }
        if in_ports && t.starts_with("- ") {
            ports += 1;
            let port = t.trim_start_matches("- ").trim_matches('"');
            assert!(port.starts_with("127.0.0.1:"), "published beyond this machine: {port}");
        } else {
            in_ports = false;
        }
    }
    assert!(ports >= 3, "the desk, the hooks and fieldlink are published");
    assert!(DEMO.contains("every key and password here is public"), "the demo says its keys are public");
}

/// Every image the demo pulls is pinned by digest; nameplate's own is built from this checkout
/// or pulled by its release tag (010-nachweis/SR-004).
#[test]
fn the_demo_pulls_by_digest() {
    let images: Vec<&str> = DEMO.lines().filter_map(|l| l.trim().strip_prefix("image: ")).collect();
    assert!(images.len() >= 4, "{images:?}");
    for image in images {
        if image.starts_with("ghcr.io/hupe1980/nameplate-nameplated:") {
            continue;
        }
        assert!(image.contains("@sha256:"), "not pinned by digest: {image}");
    }
}
