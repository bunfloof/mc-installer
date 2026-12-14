// keep in sync with tests/sandbox.py, it builds the same wrapper. python gets an empty env so the server's own vars never reach it

use base64::Engine;

const PARTS: &[&str] = &[ // file-name order, a test checks nothing's missing
    include_str!("installer/00_prelude.py"),
    include_str!("installer/10_paths.py"),
    include_str!("installer/20_net.py"),
    include_str!("installer/30_archive.py"),
    include_str!("installer/40_java.py"),
    include_str!("installer/45_lists.py"),
    include_str!("installer/50_software.py"),
    include_str!("installer/55_detect.py"),
    include_str!("installer/60_start.py"),
    include_str!("installer/70_packs.py"),
    include_str!("installer/72_modcheck.py"),
    include_str!("installer/76_ftb.py"),
    include_str!("installer/90_main.py"),
];

const SCRIPT_END: &str = "MCI_SCRIPT_END";
const PLAN_END: &str = "MCI_PLAN_END";

pub fn installer_source() -> String {
    PARTS.join("\n")
}

pub fn wrapper(plan: &serde_json::Value) -> String { // base64 so a pack title or file name can't end the heredoc or get read by sh
    let encoded = base64::engine::general_purpose::STANDARD.encode(plan.to_string());
    let mut lines = String::with_capacity(encoded.len() + encoded.len() / 76 + 1);
    for chunk in encoded.as_bytes().chunks(76) {
        lines.push_str(std::str::from_utf8(chunk).unwrap_or_default()); // it's ascii, safe to cut anywhere
        lines.push('\n');
    }

    let source = installer_source();
    let mut script = String::with_capacity(source.len() + lines.len() + 512);
    script.push_str("#!/bin/sh\nset -e\numask 077\nmkdir -p /mci\n");
    script.push_str("cat > /mci/installer.py <<'");
    script.push_str(SCRIPT_END);
    script.push_str("'\n");
    script.push_str(&source);
    script.push('\n');
    script.push_str(SCRIPT_END);
    script.push_str("\ncat > /mci/plan <<'");
    script.push_str(PLAN_END);
    script.push_str("'\n");
    script.push_str(&lines);
    script.push_str(PLAN_END);
    script.push_str(
        "\nexec env -i PATH=\"$PATH\" MCI_PLAN_FILE=/mci/plan \
         INSTALL_STATUS_FILE=\"$INSTALL_STATUS_FILE\" INSTALL_PROGRESS_FILE=\"$INSTALL_PROGRESS_FILE\" \
         python3 -I /mci/installer.py\n",
    );

    script
}

pub fn installation_script(image: &str, plan: &serde_json::Value) -> wings_api::InstallationScript {
    wings_api::InstallationScript {
        container_image: image.into(),
        entrypoint: "/bin/sh".into(),
        script: wrapper(plan).into(),
        environment: Default::default(),
    }
}

pub fn new_plan_id() -> String { // 24 hex chars
    uuid::Uuid::new_v4().simple().to_string()[..24].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_of_the_script_is_included() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/installer");
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".py"))
            .collect();
        names.sort();

        assert_eq!(names.len(), PARTS.len(), "PARTS must list every file in src/installer: {names:?}");
        for (name, part) in names.iter().zip(PARTS) {
            let on_disk = std::fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/installer").join(name),
            )
            .unwrap();
            assert_eq!(&on_disk, part, "{name} is out of order in PARTS");
        }
    }

    #[test]
    fn the_script_cannot_end_its_own_here_document() {
        let source = installer_source();
        assert!(!source.contains(SCRIPT_END));
        assert!(!source.contains(PLAN_END));
    }

    #[test]
    fn hostile_text_in_a_plan_stays_data() {
        let plan = serde_json::json!({
            "version": 1,
            "title": "x\nMCI_PLAN_END\n$(reboot) `id` '; rm -rf /mnt/server #",
        });
        let script = wrapper(&plan);

        assert!(!script.contains("reboot")); // raw plan text never shows up in the script
        assert!(!script.contains("rm -rf"));
        assert_eq!(script.matches(PLAN_END).count(), 2);
        assert_eq!(script.matches(SCRIPT_END).count(), 2);

        let start = script.find("<<'MCI_PLAN_END'\n").unwrap() + "<<'MCI_PLAN_END'\n".len(); // and it decodes back to the exact plan
        let end = script.rfind("MCI_PLAN_END").unwrap();
        let packed: String = script[start..end].split_whitespace().collect();
        let decoded = base64::engine::general_purpose::STANDARD.decode(packed).unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&decoded).unwrap(), plan);
    }

    #[test]
    fn plan_ids_fit_the_script_s_rule() {
        let id = new_plan_id();
        assert_eq!(id.len(), 24);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}
