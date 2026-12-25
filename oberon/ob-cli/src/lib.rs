//! The developer tool of a game on Oberon (ED-013, ED-024).
//!
//! The engine brings the commands that only need what a game has declared anyway: its random streams and entity
//! kinds, content, events, sentences, script API, saves and key names. A game puts them together with commands of
//! its own in a [`Tool`] and has its developer tool: Playground's is `pg`. The engine's own binary, `ob`, is the
//! same tool for the sample game.
//!
//! A program has to be linked with the game it works on, so there is one tool per game and not one that loads
//! games.
#![forbid(unsafe_code)]

pub mod ai;
pub mod api;
pub mod args;
pub mod content;
pub mod events;
pub mod kernel;
pub mod replay;
pub mod strings;

use std::process::ExitCode;

/// What a command does with the arguments after its name. `Err` is a mistake in the call and exits with 2; a
/// check that fails prints why and returns [`ExitCode::FAILURE`].
type Run = Box<dyn Fn(&[String]) -> Result<ExitCode, String>>;

/// One command of a tool.
pub struct Command {
    path: &'static str,
    help: &'static str,
    run: Run,
}

impl Command {
    /// `path` is what the player of the command types: `content`, or `ai dialogue-test` for a subcommand a game
    /// adds to one of the engine's. In `help`, `{tool}` stands for the name of the tool.
    pub fn new(
        path: &'static str,
        help: &'static str,
        run: impl Fn(&[String]) -> Result<ExitCode, String> + 'static,
    ) -> Command {
        Command {
            path,
            help,
            run: Box::new(run),
        }
    }

    /// The arguments after the command's name, if `args` call it.
    fn matches<'a>(&self, args: &'a [String]) -> Option<&'a [String]> {
        let words = self.path.split(' ').count();
        let (name, rest) = args.split_at_checked(words)?;
        self.path.split(' ').eq(name).then_some(rest)
    }
}

/// The developer tool of one game.
pub struct Tool {
    name: &'static str,
    about: &'static str,
    version: &'static str,
    commands: Vec<Command>,
}

impl Tool {
    /// `about` is one line for the top of the help.
    pub fn new(name: &'static str, about: &'static str, version: &'static str) -> Tool {
        Tool {
            name,
            about,
            version,
            commands: Vec::new(),
        }
    }

    /// Adds commands. They are listed in the help in the order they were added.
    pub fn with(mut self, commands: Vec<Command>) -> Tool {
        self.commands.extend(commands);
        self
    }

    pub fn help(&self) -> String {
        let mut out = format!("{} - {}\n\nUSAGE:\n", self.name, self.about);
        for c in &self.commands {
            // The `"\` that opens a help text swallows the indentation of its first line.
            out.push_str("    ");
            out.push_str(&c.help.trim_start().replace("{tool}", self.name));
        }
        out.push_str(&format!("    {} version\n", self.name));
        out
    }

    /// Runs the command `args` name (the program's arguments, without the program itself).
    pub fn run(&self, args: &[String]) -> Result<ExitCode, String> {
        match args.first().map(String::as_str) {
            Some("version" | "--version" | "-V") => {
                println!("{} {}", self.name, self.version);
                return Ok(ExitCode::SUCCESS);
            }
            Some("help" | "--help" | "-h") | None => {
                print!("{}", self.help());
                return Ok(ExitCode::SUCCESS);
            }
            Some(_) => {}
        }
        // The longest name wins, so a game can add a subcommand to a command of the engine.
        let found = self
            .commands
            .iter()
            .filter_map(|c| Some((c, c.matches(args)?)))
            .min_by_key(|(_, rest)| rest.len());
        match found {
            Some((c, rest)) => (c.run)(rest),
            None => Err(format!(
                "unknown command '{}'\n\n{}",
                args.first().map_or("", String::as_str),
                self.help()
            )),
        }
    }

    /// The whole of a tool's `main`.
    pub fn main(&self) -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).collect();
        self.run(&args).unwrap_or_else(|msg| {
            eprintln!("error: {msg}");
            ExitCode::from(2)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool() -> Tool {
        let fails = |_: &[String]| Ok(ExitCode::FAILURE);
        Tool::new("t", "a test tool", "1.2.3").with(vec![
            Command::new("ai", "    {tool} ai\n", |args| {
                Err(format!("engine {args:?}"))
            }),
            Command::new("ai say", "    {tool} ai say\n", |args| {
                Err(format!("game {args:?}"))
            }),
            Command::new("check", "    {tool} check\n", fails),
        ])
    }

    fn run(args: &[&str]) -> Result<ExitCode, String> {
        tool().run(&args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn the_longest_name_wins_and_gets_the_rest_of_the_arguments() {
        assert_eq!(run(&["ai", "say", "hi"]).unwrap_err(), r#"game ["hi"]"#);
        assert_eq!(run(&["ai", "test"]).unwrap_err(), r#"engine ["test"]"#);
        assert_eq!(run(&["ai"]).unwrap_err(), "engine []");
        assert!(run(&["check"]).is_ok() && run(&["version"]).is_ok() && run(&[]).is_ok());
    }

    #[test]
    fn unknown_commands_show_the_help_under_the_name_of_the_tool() {
        let e = run(&["say"]).unwrap_err();
        assert!(e.starts_with("unknown command 'say'"), "{e}");
        assert!(
            e.contains("    t ai say\n    t check\n    t version\n"),
            "{e}"
        );
        assert!(!e.contains("{tool}"));
    }
}
