// which files does the start cmd start? an install has to leave exactly those or the customer ends up switching eggs. eggs do it differently: java -jar <var>, @unix_args.txt if it exists, or the jar name from .serverjar

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::LazyLock};
use utoipa::ToSchema;

pub const DEFAULT_JAR: &str = "server.jar"; // when the start cmd lets us pick

#[derive(ToSchema, Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ArgsFile {
    /// Never looks at `unix_args.txt`.
    Never,
    /// Uses `unix_args.txt` if it exists, otherwise the jar.
    IfPresent,
    /// Only ever uses `unix_args.txt`.
    Always,
}

#[derive(ToSchema, Serialize, Clone, Debug, PartialEq, Eq)]
pub struct StartPlan {
    /// The jar it runs with `-jar`, if any.
    pub jar: Option<String>,
    /// The server variable holding the jar name, if it comes from one.
    pub jar_variable: Option<String>,
    #[schema(inline)]
    pub args_file: ArgsFile,
    /// Reads the jar name from `.serverjar`.
    pub serverjar_file: bool,
}

#[derive(ToSchema, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", tag = "problem")]
pub enum StartProblem {
    /// Doesn't start Java at all (not a Minecraft Java egg).
    NotJava,
    /// Names a jar we can't write: has a folder in it, weird characters, or an empty variable.
    JarName { variable: Option<String>, value: String },
    /// Starts Java in some way we don't recognise.
    Unrecognised,
    /// An admin picked which eggs the installer is for and this isn't one.
    NotOffered,
}

/// A start command the egg itself offers.
#[derive(ToSchema, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Standard {
    /// Its name in the egg.
    pub name: String,
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision { // files to leave for the cmd the server will start with, plus the standard cmd to reset to if that's not the current one
    pub plan: StartPlan,
    pub reset: Option<Standard>,
}

static JAVA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?:^|[\s;&|(`"'/])java(?:\s|$)"#).unwrap());
static JAR_ARGUMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-jar\s+(\S+)").unwrap());
static ARGS_TEST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"-[fes]\s+\S*unix_args\.txt").unwrap());
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\{\{\s*([A-Za-z_][A-Za-z0-9_]*)\s*\}\}|\$\{([A-Za-z_][A-Za-z0-9_]*)\}|\$([A-Za-z_][A-Za-z0-9_]*))$")
        .unwrap()
});
static JAR_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._\-]{0,60}\.jar$").unwrap());

pub fn runs_java(command: &str) -> bool { // eggs that don't (bots, other games) aren't minecraft servers no matter what's in the folder
    JAVA.is_match(command)
}

pub fn acceptable_jar_name(name: &str) -> bool {
    JAR_NAME.is_match(name)
}

static ARGS_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"([^\s"'`;|&()=]*)unix_args\.txt"#).unwrap());

pub fn fixed_path(command: &str) -> bool { // java @libraries/net/.../47.2.0/unix_args.txt style lines copied from one forge version, those break on the next install
    ARGS_PATH.captures_iter(command).any(|found| {
        let folder = found[1].trim_start_matches('@');
        let folder = folder.strip_prefix("/home/container/").unwrap_or(folder);

        folder.trim_start_matches("./").contains('/')
    })
}

pub fn decide( // egg's own cmd or a custom one we can serve stays, anything else (start script, fixed path, jar in a folder) resets to the first standard cmd we can serve. egg has none = whatever the current cmd gets
    current: &str,
    standard: &[Standard],
    variables: &HashMap<String, String>,
) -> Result<Decision, StartProblem> {
    let now = analyse(current, variables);
    let own = standard.iter().any(|offered| offered.command.trim() == current.trim());

    if own || (now.is_ok() && !fixed_path(current)) {
        return now.map(|plan| Decision { plan, reset: None });
    }

    let mut problem = None;
    for offered in standard {
        match analyse(&offered.command, variables) {
            Ok(plan) => {
                return Ok(Decision {
                    plan,
                    reset: Some(offered.clone()),
                });
            }
            Err(StartProblem::NotJava) => {}
            Err(other) => { // java egg whose jar variable needs changing, that's what to tell them
                problem.get_or_insert(other);
            }
        }
    }

    match now {
        Ok(plan) => Ok(Decision { plan, reset: None }),
        Err(own_problem) => Err(problem.unwrap_or(own_problem)),
    }
}

pub fn analyse(command: &str, variables: &HashMap<String, String>) -> Result<StartPlan, StartProblem> { // command = the egg's cmd with placeholders, variables = server vars by env name
    if !JAVA.is_match(command) {
        return Err(StartProblem::NotJava);
    }

    let serverjar_file = command.contains(".serverjar");
    let args_file = if !command.contains("unix_args.txt") {
        ArgsFile::Never
    } else if ARGS_TEST.is_match(command) {
        ArgsFile::IfPresent
    } else {
        ArgsFile::Always
    };

    let mut jar = None;
    let mut jar_variable = None;
    for capture in JAR_ARGUMENT.captures_iter(command) {
        let token = capture[1].trim_matches(|c| matches!(c, '"' | '\'' | '\\' | ')' | ';')); // often sits inside a quoted printf, strip quotes/escapes around it

        if token.starts_with('`') || token.starts_with("$(") {
            if serverjar_file { // name gets worked out at start, e.g. cat .serverjar
                jar = Some(DEFAULT_JAR.to_string());
                break;
            }
            continue;
        }

        if let Some(found) = PLACEHOLDER.captures(token) {
            let name = found
                .get(1)
                .or_else(|| found.get(2))
                .or_else(|| found.get(3))
                .map(|m| m.as_str().to_string())
                .unwrap_or_default();
            let value = variables.get(&name).map(|v| v.trim().to_string()).unwrap_or_default();

            if !acceptable_jar_name(&value) {
                return Err(StartProblem::JarName {
                    variable: Some(name),
                    value,
                });
            }
            jar = Some(value);
            jar_variable = Some(name);
            break;
        }

        if !acceptable_jar_name(token) {
            return Err(StartProblem::JarName {
                variable: None,
                value: token.to_string(),
            });
        }
        jar = Some(token.to_string());
        break;
    }

    if jar.is_none() && args_file == ArgsFile::Never {
        return Err(StartProblem::Unrecognised);
    }

    Ok(StartPlan {
        jar,
        jar_variable,
        args_file,
        serverjar_file,
    })
}

impl StartPlan {
    pub fn to_plan(&self) -> serde_json::Value { // start part of the plan for the script
        serde_json::json!({
            "jar": self.jar,
            "args_file": self.args_file,
            "serverjar_file": self.serverjar_file,
        })
    }

    pub fn own_files(&self) -> Vec<String> { // files we write ourselves every install, shown as "replaced" so they never need ticking
        let mut files = Vec::new();

        if let Some(jar) = &self.jar {
            files.push(jar.clone());
        }
        if self.args_file != ArgsFile::Never {
            files.push("unix_args.txt".to_string());
        }
        if self.serverjar_file {
            files.push(".serverjar".to_string());
        }

        files
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variables(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    // start cmds below are copied from the production panel (2026-12-10)

    #[test]
    fn vanilla_and_paper() {
        let plan = analyse(
            "java -Xms128M -XX:MaxRAMPercentage=95.0 -jar {{SERVER_JARFILE}}",
            &variables(&[("SERVER_JARFILE", "server.jar")]),
        )
        .unwrap();

        assert_eq!(plan.jar.as_deref(), Some("server.jar"));
        assert_eq!(plan.jar_variable.as_deref(), Some("SERVER_JARFILE"));
        assert_eq!(plan.args_file, ArgsFile::Never);
        assert!(!plan.serverjar_file);
        assert_eq!(plan.own_files(), vec!["server.jar"]);
    }

    #[test]
    fn forge() {
        let plan = analyse(
            r#"java -Xms128M -XX:MaxRAMPercentage=95.0 -Dterminal.jline=false -Dterminal.ansi=true $( [[  ! -f unix_args.txt ]] && printf %s "-jar {{SERVER_JARFILE}}" || printf %s "@unix_args.txt" )"#,
            &variables(&[("SERVER_JARFILE", "forge-server.jar")]),
        )
        .unwrap();

        assert_eq!(plan.jar.as_deref(), Some("forge-server.jar"));
        assert_eq!(plan.args_file, ArgsFile::IfPresent);
        assert_eq!(plan.own_files(), vec!["forge-server.jar", "unix_args.txt"]);
    }

    #[test]
    fn curseforge_generic() {
        let plan = analyse(
            r#"java $([[ -f user_jvm_args.txt ]] && printf %s "@user_jvm_args.txt") -Xms128M -Xmx{{SERVER_MEMORY}}M -Dterminal.jline=false -Dterminal.ansi=true $([[ ! -f unix_args.txt ]] && printf %s "-jar `cat .serverjar`" || printf %s "@unix_args.txt")"#,
            &variables(&[("SERVER_MEMORY", "4096")]),
        )
        .unwrap();

        assert_eq!(plan.jar.as_deref(), Some("server.jar"));
        assert_eq!(plan.jar_variable, None);
        assert_eq!(plan.args_file, ArgsFile::IfPresent);
        assert!(plan.serverjar_file);
    }

    #[test]
    fn neoforge_only_starts_through_the_argument_file() {
        let plan = analyse(
            "java -Xms128M -XX:MaxRAMPercentage=95.0 -Dterminal.jline=false -Dterminal.ansi=true @unix_args.txt",
            &variables(&[]),
        )
        .unwrap();

        assert_eq!(plan.jar, None);
        assert_eq!(plan.args_file, ArgsFile::Always);
        assert_eq!(plan.own_files(), vec!["unix_args.txt"]);
    }

    #[test]
    fn generic_java_and_literal_names() {
        let plan = analyse(
            "java -Xms128M -Xmx{{SERVER_MEMORY}}M -jar {{JARFILE}}",
            &variables(&[("JARFILE", "app.jar")]),
        )
        .unwrap();
        assert_eq!(plan.jar.as_deref(), Some("app.jar"));

        let plan = analyse("/usr/bin/java -jar server.jar nogui", &variables(&[])).unwrap();
        assert_eq!(plan.jar.as_deref(), Some("server.jar"));
        assert_eq!(plan.jar_variable, None);

        let plan = analyse("java -jar ${SERVER_JARFILE}", &variables(&[("SERVER_JARFILE", "a.jar")])).unwrap();
        assert_eq!(plan.jar.as_deref(), Some("a.jar"));
    }

    #[test]
    fn refuses_what_it_cannot_serve() {
        assert_eq!(
            analyse("./bedrock_server", &variables(&[])),
            Err(StartProblem::NotJava)
        );
        assert_eq!(
            analyse("node index.js # not javascript", &variables(&[])),
            Err(StartProblem::NotJava)
        );
        assert_eq!(
            analyse("java -cp . Main", &variables(&[])),
            Err(StartProblem::Unrecognised)
        );
        assert_eq!(
            analyse("java -jar {{SERVER_JARFILE}}", &variables(&[("SERVER_JARFILE", "../other/server.jar")])),
            Err(StartProblem::JarName {
                variable: Some("SERVER_JARFILE".into()),
                value: "../other/server.jar".into()
            })
        );
        assert_eq!(
            analyse("java -jar {{SERVER_JARFILE}}", &variables(&[])),
            Err(StartProblem::JarName {
                variable: Some("SERVER_JARFILE".into()),
                value: String::new()
            })
        );
        assert!(matches!(
            analyse("java -jar bin/server.jar", &variables(&[])),
            Err(StartProblem::JarName { variable: None, .. })
        ));
    }

    fn standard(commands: &[&str]) -> Vec<Standard> {
        commands
            .iter()
            .enumerate()
            .map(|(index, command)| Standard {
                name: format!("Command {}", index + 1),
                command: command.to_string(),
            })
            .collect()
    }

    const PAPER: &str = "java -Xms128M -XX:MaxRAMPercentage=95.0 -jar {{SERVER_JARFILE}}";
    const CURSEFORGE: &str = r#"java $([[ -f user_jvm_args.txt ]] && printf %s "@user_jvm_args.txt") $([[ ! -f unix_args.txt ]] && printf %s "-jar `cat .serverjar`" || printf %s "@unix_args.txt")"#;

    #[test]
    fn fixed_paths() {
        assert!(fixed_path("java @user_jvm_args.txt @libraries/net/minecraftforge/forge/1.20.1-47.2.0/unix_args.txt nogui"));
        assert!(fixed_path("java -Xmx8G @./libraries/net/neoforged/neoforge/21.1.77/unix_args.txt"));
        assert!(fixed_path(r#"java "@libraries/net/minecraftforge/forge/1.19.2-43.3.0/unix_args.txt" "$@""#));
        assert!(!fixed_path("java @unix_args.txt"));
        assert!(!fixed_path("java @./unix_args.txt nogui"));
        assert!(!fixed_path("java @/home/container/unix_args.txt"));
        assert!(!fixed_path(CURSEFORGE));
        assert!(!fixed_path(PAPER));
    }

    #[test]
    fn standard_commands_and_usable_own_lines_are_left_alone() {
        let jar = variables(&[("SERVER_JARFILE", "server.jar")]);

        let decision = decide(PAPER, &standard(&[PAPER]), &jar).unwrap(); // egg's own cmd
        assert_eq!(decision.reset, None);
        assert_eq!(decision.plan.jar.as_deref(), Some("server.jar"));

        let decision = decide("java -Xmx6G -jar paper.jar nogui", &standard(&[PAPER]), &jar).unwrap(); // customer's own line that we can serve
        assert_eq!(decision.reset, None);
        assert_eq!(decision.plan.jar.as_deref(), Some("paper.jar"));

        let decision = decide(CURSEFORGE, &standard(&[PAPER, CURSEFORGE]), &jar).unwrap(); // second egg cmd is just as standard as the first
        assert_eq!(decision.reset, None);
        assert!(decision.plan.serverjar_file);

        assert!(matches!( // egg's own cmd but the jar name needs changing: tell them, don't reset
            decide(PAPER, &standard(&[PAPER]), &variables(&[("SERVER_JARFILE", "bin/server.jar")])),
            Err(StartProblem::JarName { variable: Some(_), .. })
        ));
    }

    #[test]
    fn scripts_and_fixed_paths_go_back_to_the_standard_command() {
        let jar = variables(&[("SERVER_JARFILE", "server.jar")]);

        for own in [
            "./run.sh",
            "bash start-server.sh",
            "sh ./startserver.sh nogui",
            "java @user_jvm_args.txt @libraries/net/minecraftforge/forge/1.20.1-47.2.0/unix_args.txt nogui",
            "java -jar forge/forge-1.12.2.jar",
            "java -cp . Main",
        ] {
            let decision = decide(own, &standard(&[PAPER]), &jar).unwrap();
            let reset = decision.reset.unwrap_or_else(|| panic!("{own} was left as it is"));
            assert_eq!(reset.command, PAPER);
            assert_eq!(reset.name, "Command 1");
            assert_eq!(decision.plan.jar.as_deref(), Some("server.jar"));
        }

        let decision = decide("./run.sh", &standard(&["./start.sh", "java -cp . Main", CURSEFORGE, PAPER]), &jar).unwrap(); // first standard cmd we can serve wins
        assert_eq!(decision.reset.unwrap().command, CURSEFORGE);
        assert_eq!(decision.plan.args_file, ArgsFile::IfPresent);
    }

    #[test]
    fn servers_that_are_not_minecraft_are_refused() {
        let none = variables(&[]);

        assert_eq!( // another game or a bot, nothing to go back to
            decide("./bedrock_server", &standard(&["./bedrock_server"]), &none),
            Err(StartProblem::NotJava)
        );
        assert_eq!(
            decide("python bot.py", &standard(&["node {{MAIN_FILE}}"]), &none),
            Err(StartProblem::NotJava)
        );
        assert_eq!(decide("./run.sh", &[], &none), Err(StartProblem::NotJava));

        assert_eq!( // start script on a java egg with an unusable jar var, say that
            decide("./run.sh", &standard(&[PAPER]), &variables(&[("SERVER_JARFILE", "")])),
            Err(StartProblem::JarName {
                variable: Some("SERVER_JARFILE".into()),
                value: String::new()
            })
        );

        let decision = decide( // fixed path and the egg has nothing we can serve, same as before
            "java @libraries/net/neoforged/neoforge/21.1.77/unix_args.txt",
            &standard(&["./start.sh"]),
            &none,
        )
        .unwrap();
        assert_eq!(decision.reset, None);
        assert_eq!(decision.plan.args_file, ArgsFile::Always);
    }

    #[test]
    fn which_commands_run_java() {
        assert!(runs_java("java -Xms128M -jar {{SERVER_JARFILE}}"));
        assert!(runs_java("exec /usr/bin/java @unix_args.txt"));
        assert!(runs_java("[ -f unix_args.txt ] && java @unix_args.txt || java -jar server.jar"));
        assert!(!runs_java("node {{SERVER_JARFILE}}"));
        assert!(!runs_java("./javaish --run"));
        assert!(!runs_java(""));
    }
}
