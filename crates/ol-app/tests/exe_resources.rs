#![forbid(unsafe_code)]

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const RT_VERSION: u32 = 16;
const RT_MANIFEST: u32 = 24;

struct Exe {
    bytes: Vec<u8>,
    sections: Vec<(u32, u32, u32)>,
    resources: u32,
}

impl Exe {
    fn read() -> Self {
        let bytes = std::fs::read(env!("CARGO_BIN_EXE_OneLaunch")).unwrap();
        let pe = u32_at(&bytes, 0x3c) as usize;
        assert_eq!(&bytes[pe..pe + 4], b"PE\0\0");
        let coff = pe + 4;
        let sections = usize::from(u16_at(&bytes, coff + 2));
        let optional = coff + 20;
        assert_eq!(u16_at(&bytes, optional), 0x20b, "a 64-bit exe");
        let resources = u32_at(&bytes, optional + 112 + 2 * 8);
        let table = optional + usize::from(u16_at(&bytes, coff + 16));
        let sections = (0..sections)
            .map(|at| {
                let header = table + at * 40;
                (
                    u32_at(&bytes, header + 12),
                    u32_at(&bytes, header + 8).max(u32_at(&bytes, header + 16)),
                    u32_at(&bytes, header + 20),
                )
            })
            .collect();
        Self {
            bytes,
            sections,
            resources,
        }
    }

    fn offset(&self, rva: u32) -> usize {
        let (start, _, raw) = self
            .sections
            .iter()
            .find(|(start, size, _)| (*start..start + size).contains(&rva))
            .expect("the address is in a section");
        (rva - start + raw) as usize
    }

    // The entries of a resource directory, in the order Windows keeps them: named ones first, then by id.
    fn entries(&self, directory: u32) -> Vec<(u32, u32)> {
        let at = self.offset(self.resources) + directory as usize;
        let count =
            usize::from(u16_at(&self.bytes, at + 12)) + usize::from(u16_at(&self.bytes, at + 14));
        (0..count)
            .map(|entry| {
                let entry = at + 16 + entry * 8;
                (u32_at(&self.bytes, entry), u32_at(&self.bytes, entry + 4))
            })
            .collect()
    }

    // Each resource of a type: its name or id and its bytes, of the first language.
    fn of_type(&self, kind: u32) -> Vec<(u32, &[u8])> {
        let Some((_, names)) = self.entries(0).into_iter().find(|(id, _)| *id == kind) else {
            return Vec::new();
        };
        self.entries(names & 0x7fff_ffff)
            .into_iter()
            .map(|(name, languages)| {
                let (_, data) = self.entries(languages & 0x7fff_ffff)[0];
                let data = self.offset(self.resources) + data as usize;
                let at = self.offset(u32_at(&self.bytes, data));
                let size = u32_at(&self.bytes, data + 4) as usize;
                (name, &self.bytes[at..at + size])
            })
            .collect()
    }
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

// A String of the version resource: its key, the padding after it, and its value, each ending in a NUL.
fn value_of(version: &[u8], key: &str) -> Option<String> {
    let mut wanted = utf16(key);
    wanted.extend([0, 0]);
    let mut at = version
        .windows(wanted.len())
        .position(|window| window == wanted)?
        + wanted.len();
    while u16_at(version, at) == 0 {
        at += 2;
    }
    let value: Vec<u16> = (at..version.len())
        .step_by(2)
        .map(|at| u16_at(version, at))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16(&value).ok()
}

#[test]
fn the_exe_carries_one_manifest_that_runs_it_as_the_user_on_windows_10_and_11() {
    let exe = Exe::read();
    let manifests = exe.of_type(RT_MANIFEST);
    assert_eq!(manifests.len(), 1);
    assert_eq!(manifests[0].0, 1);
    let manifest = String::from_utf8_lossy(manifests[0].1);
    assert!(
        manifest.contains(r#"<requestedExecutionLevel level="asInvoker""#),
        "{manifest}"
    );
    assert!(manifest.contains(r#"<supportedOS Id="{"#), "{manifest}");
    assert_eq!(manifest.matches("<requestedExecutionLevel").count(), 1);
}

// The shortcuts and the uninstall entry take the icon at index 0: the first icon group, which is the app's own.
#[test]
fn the_first_icon_group_is_the_apps_icon() {
    let exe = Exe::read();
    let groups = exe.of_type(RT_GROUP_ICON);
    assert_eq!(groups.len(), 1);
    let group = groups[0].1;
    let ico = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../oracle/assets/icons/app.ico"
    ))
    .unwrap();
    let images = usize::from(u16_at(&ico, 4));
    assert_eq!(usize::from(u16_at(group, 4)), images);
    let icons = exe.of_type(RT_ICON);
    for image in 0..images {
        let entry = 6 + image * 16;
        let size = u32_at(&ico, entry + 8) as usize;
        let at = u32_at(&ico, entry + 12) as usize;
        let id = u32::from(u16_at(group, 6 + image * 14 + 12));
        let (_, embedded) = icons.iter().find(|(name, _)| *name == id).unwrap();
        assert_eq!(*embedded, &ico[at..at + size], "image {image}");
    }
}

#[test]
fn the_version_resource_names_the_app_as_the_electron_build_did() {
    let exe = Exe::read();
    let versions = exe.of_type(RT_VERSION);
    assert_eq!(versions.len(), 1);
    let version = versions[0].1;
    for (name, value) in [
        ("ProductName", "One Launch"),
        ("FileDescription", "One Launch"),
        ("ProductVersion", "1.0.0-beta.4"),
        ("FileVersion", "1.0.0.0"),
        ("CompanyName", "rjf2016"),
        ("LegalCopyright", "Copyright © 2026 rjf2016"),
        ("InternalName", "OneLaunch"),
        ("OriginalFilename", "OneLaunch"),
    ] {
        assert_eq!(value_of(version, name).as_deref(), Some(value), "{name}");
    }
    assert_eq!(env!("CARGO_PKG_VERSION"), "1.0.0-beta.4");
}
