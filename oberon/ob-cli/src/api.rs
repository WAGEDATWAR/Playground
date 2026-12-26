//! `api`: the reference of the functions scripts can call.

use crate::Command;
use ob_api::Api;
use std::process::ExitCode;

/// `api docs` and `api version`.
pub fn commands(api: &'static Api) -> Vec<Command> {
    vec![Command::new(
        "api",
        "\
    {tool} api docs [--luau]     The generated API reference, or editor definitions for Luau.
    {tool} api version           The API version.
",
        move |args| api_cmd(api, args),
    )]
}

fn api_cmd(api: &Api, args: &[String]) -> Result<ExitCode, String> {
    match args.split_first() {
        Some((c, rest)) if c == "docs" => docs(api, rest),
        Some((c, _)) if c == "version" => {
            println!("{}.{}", ob_api::API_VERSION.0, ob_api::API_VERSION.1);
            Ok(ExitCode::SUCCESS)
        }
        Some((other, _)) => Err(format!("unknown api command '{other}' (try docs, version)")),
        None => Err("api needs a command: docs, version".into()),
    }
}

/// Prints the API reference, or with `--luau` the definitions for editors.
pub fn docs(api: &Api, args: &[String]) -> Result<ExitCode, String> {
    match args {
        [] => print!("{}", api.render_docs()),
        [flag] if flag == "--luau" => print!("{}", api.render_luau_defs()),
        _ => return Err("usage: api docs [--luau]".into()),
    }
    Ok(ExitCode::SUCCESS)
}
