//! The third-party software a BoxCraft package carries, read from its bundled QEMU's
//! `share/doc/boxcraft-qemu` folder, which the packaging writes.
use serde::Serialize;
use std::path::{Path, PathBuf};

pub const NO_BUNDLE: &str = "No QEMU is bundled with this copy of BoxCraft. It runs the QEMU installed on this computer, \
     if any, which keeps its own licence and source. BoxCraft itself is MIT OR Apache-2.0.";

#[derive(Debug, Serialize)]
pub struct ThirdParty {
    /// Absent when this package has no QEMU bundle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle: Option<Bundle>,
    pub note: String,
}

#[derive(Debug, Serialize)]
pub struct Bundle {
    pub folder: PathBuf,
    pub components: Vec<Component>,
    /// Where the corresponding source is and the written offer for it.
    pub source_offer: String,
    /// File names in the bundle's `licenses` folder, for [`license_text`].
    pub licenses: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Component {
    pub name: String,
    pub version: String,
    pub license: String,
    pub source: String,
}

/// The notices of the running package.
pub fn third_party() -> ThirdParty {
    third_party_in(boxcraft_model::tools::bundle_dir().map(|dir| dir.join(DOC)).as_deref())
}

const DOC: &str = "share/doc/boxcraft-qemu";
const MAX: u64 = 4 << 20;

fn read(path: &Path) -> Option<String> {
    (std::fs::metadata(path).ok()?.len() <= MAX).then(|| std::fs::read_to_string(path).ok()).flatten()
}

/// [`third_party`] for a given notices folder, so tests can use a synthetic one.
pub fn third_party_in(doc: Option<&Path>) -> ThirdParty {
    let bundle = doc.and_then(|doc| {
        let components = read(&doc.join("COMPONENTS"))?
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .filter_map(|line| {
                let mut part = line.split('\t').map(str::trim);
                Some(Component {
                    name: part.next()?.into(),
                    version: part.next()?.into(),
                    license: part.next()?.into(),
                    source: part.next().unwrap_or("").into(),
                })
            })
            .collect();
        let mut licenses: Vec<String> = std::fs::read_dir(doc.join("licenses"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        licenses.sort();
        Some(Bundle { folder: doc.to_path_buf(), components, source_offer: read(&doc.join("SOURCE-OFFER"))?, licenses })
    });
    let note = match bundle {
        Some(_) => "This copy of BoxCraft includes QEMU and the firmware and libraries below as separate programs, each \
                    under its own licence. BoxCraft starts them and never links them. BoxCraft itself is MIT OR Apache-2.0."
            .into(),
        None => NO_BUNDLE.into(),
    };
    ThirdParty { bundle, note }
}

/// One licence text from the bundle, by a file name [`Bundle::licenses`] lists.
pub fn license_text(bundle: &Bundle, name: &str) -> Result<String, String> {
    if !bundle.licenses.iter().any(|known| known == name) {
        return Err(format!("No licence file named {name}. Run licenses to list them."));
    }
    read(&bundle.folder.join("licenses").join(name)).ok_or_else(|| format!("Cannot read the licence file {name}"))
}

#[cfg(test)]
mod tests {
    use super::{Component, NO_BUNDLE, license_text, third_party_in};
    use std::fs;

    #[test]
    fn without_a_bundle_the_notice_says_so_plainly() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(third_party_in(None).bundle.is_none());
        let missing = third_party_in(Some(tmp.path()));
        assert!(missing.bundle.is_none());
        assert_eq!(missing.note, NO_BUNDLE);
        assert!(NO_BUNDLE.contains("No QEMU is bundled"));
    }

    #[test]
    fn a_bundle_lists_its_components_offer_and_licence_files() {
        let tmp = tempfile::tempdir().unwrap();
        let doc = tmp.path();
        fs::create_dir_all(doc.join("licenses/nested")).unwrap();
        fs::write(
            doc.join("COMPONENTS"),
            "# name\tversion\tlicence\tsource\nQEMU\t11.1.4\tGPL-2.0-only\tupstream\n\nbad line\n",
        )
        .unwrap();
        fs::write(doc.join("SOURCE-OFFER"), "offer").unwrap();
        fs::write(doc.join("licenses/QEMU-COPYING"), "GPL text").unwrap();
        let found = third_party_in(Some(doc)).bundle.unwrap();
        assert_eq!(
            found.components,
            [Component {
                name: "QEMU".into(),
                version: "11.1.4".into(),
                license: "GPL-2.0-only".into(),
                source: "upstream".into()
            }]
        );
        assert_eq!(found.source_offer, "offer");
        assert_eq!(found.licenses, ["QEMU-COPYING"]);
        assert_eq!(license_text(&found, "QEMU-COPYING").unwrap(), "GPL text");
        assert!(license_text(&found, "../SOURCE-OFFER").is_err());
        assert!(license_text(&found, "nested").is_err());
    }
}
