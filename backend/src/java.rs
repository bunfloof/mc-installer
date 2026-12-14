use indexmap::IndexMap;
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;
use utoipa::ToSchema;

pub fn java_for_minecraft(version: &str) -> u32 { // mirrors java_for_minecraft in installer/40_java.py, keep them in sync
    let mut parts = version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<u32>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);

    if major != 1 {
        return if major == 0 { 21 } else { 25 }; // 25.x/26.x year versions after 1.21. garbage input lands here too and gets the newest java
    }

    match (minor, patch) {
        (0..=16, _) => 8,
        (17, _) => 17,
        (18..=19, _) => 17,
        (20, 0..=4) => 17,
        _ => 21,
    }
}

static JAVA_IN_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:java|jdk|jre|temurin|openjdk|graalvm|zulu|corretto)[\s_\-:]*(\d{1,2})(?:\D|$)").unwrap()
});

pub fn image_java(label: &str, image: &str) -> Option<u32> { // reads the image address first, label if that fails
    [image, label].into_iter().find_map(|text| {
        JAVA_IN_NAME
            .captures(text)
            .and_then(|found| found[1].parse::<u32>().ok())
            .filter(|release| (7..=99).contains(release))
    })
}

#[derive(ToSchema, Serialize, Clone, Debug, PartialEq, Eq)]
pub struct ImageOption {
    /// The image name as the server type has it ("Java 21").
    pub name: String,
    pub image: String,
    /// Java release, if the name or address says.
    pub java: Option<u32>,
}

pub fn image_options<'a>(
    images: impl IntoIterator<Item = (&'a compact_str::CompactString, &'a compact_str::CompactString)>,
) -> Vec<ImageOption> {
    images
        .into_iter()
        .map(|(name, image)| ImageOption {
            name: name.to_string(),
            image: image.to_string(),
            java: image_java(name, image),
        })
        .collect()
}

pub fn best_image(options: &[ImageOption], wanted: u32) -> Option<&ImageOption> { // exact match or the nearest newer one. java 8 era only takes exact, old mc hates newer java
    if let Some(exact) = options.iter().find(|option| option.java == Some(wanted)) {
        return Some(exact);
    }
    if wanted <= 8 {
        return None;
    }

    options
        .iter()
        .filter(|option| option.java.is_some_and(|java| java > wanted))
        .min_by_key(|option| option.java)
}

pub fn images_of(images: &IndexMap<compact_str::CompactString, compact_str::CompactString>) -> Vec<ImageOption> {
    image_options(images.iter())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_per_minecraft_version() {
        for (version, java) in [
            ("1.7.10", 8),
            ("1.12.2", 8),
            ("1.16.5", 8),
            ("1.17.1", 17),
            ("1.18.2", 17),
            ("1.20.1", 17),
            ("1.20.4", 17),
            ("1.20.5", 21),
            ("1.20.6", 21),
            ("1.21", 21),
            ("1.21.4", 21),
            ("1.21.11", 21),
            ("26.1", 25),
            ("26.4", 25),
            ("", 21),
        ] {
            assert_eq!(java_for_minecraft(version), java, "{version}");
        }
    }

    #[test]
    fn java_in_image_names() {
        assert_eq!(image_java("Java 21", "ghcr.io/pterodactyl/yolks:java_21"), Some(21));
        assert_eq!(image_java("", "ghcr.io/ptero-eggs/yolks:java_8"), Some(8));
        assert_eq!(image_java("Java 17", "registry.example.com/custom:latest"), Some(17));
        assert_eq!(image_java("", "eclipse-temurin:25-jre"), Some(25));
        assert_eq!(image_java("GraalVM JDK 21", "example/graal"), Some(21));
        assert_eq!(image_java("Node 20", "ghcr.io/example/nodejs:20"), None);
    }

    #[test]
    fn picks_the_right_image() {
        let options = vec![
            ImageOption { name: "Java 8".into(), image: "y:java_8".into(), java: Some(8) },
            ImageOption { name: "Java 17".into(), image: "y:java_17".into(), java: Some(17) },
            ImageOption { name: "Java 21".into(), image: "y:java_21".into(), java: Some(21) },
            ImageOption { name: "Custom".into(), image: "x:latest".into(), java: None },
        ];

        assert_eq!(best_image(&options, 17).unwrap().image, "y:java_17");
        assert_eq!(best_image(&options, 16).unwrap().image, "y:java_17");
        assert_eq!(best_image(&options, 11).unwrap().image, "y:java_17");
        assert!(best_image(&options, 25).is_none());
        assert!(best_image(&options[1..], 8).is_none());
    }
}
