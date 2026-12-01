//! 解析进程参数，并在需要时启动图形终端。

use clap::{
    Arg, ArgAction, ArgMatches, Command, CommandFactory, FromArgMatches, Parser, error::ErrorKind,
};
use std::{ffi::OsString, path::PathBuf, process::ExitCode};

use crate::{
    logging::{Level, Logger},
    profile::Selection,
};

/// 一次命令行启动的参数。
#[derive(Parser)]
#[command(
    name = "moe",
    version,
    about = "Open a native terminal",
    args_conflicts_with_subcommands = true
)]
struct Args {
    /// Shell 可以是 PATH 中的程序名，也可以是可执行文件路径。
    #[arg(long, value_name = "PROGRAM", help = "Shell executable name or path")]
    shell: Option<PathBuf>,
    /// 使用配置文件中的 Shell 启动模板。
    #[arg(
        long,
        value_name = "ID",
        conflicts_with = "shell",
        help = "Shell profile ID for the first tab"
    )]
    profile: Option<String>,
    /// 控制本次运行写到 stderr 的最低日志等级。
    #[arg(
        long,
        value_enum,
        default_value = "warn",
        help = "Minimum diagnostic log level"
    )]
    log_level: Level,
    /// 双横线后的每一项都按原有边界传给 Shell。
    #[arg(
        last = true,
        value_name = "SHELL_ARG",
        help = "Arguments passed to the shell"
    )]
    shell_args: Vec<OsString>,
}

/// 解析程序名和参数，帮助、版本及参数错误均在创建会话前处理。
pub(crate) fn run(args: impl IntoIterator<Item = OsString>) -> ExitCode {
    let args = match Args::command()
        .subcommand(config_command())
        .try_get_matches_from(args)
    {
        Ok(args) => args,
        Err(error) => {
            let code = match error.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => ExitCode::SUCCESS,
                _ => ExitCode::from(2),
            };
            return if error.print().is_ok() {
                code
            } else {
                ExitCode::FAILURE
            };
        }
    };
    if let Some(matches) = args.subcommand_matches("config") {
        return match run_config(matches) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("moe config: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let args = Args::from_arg_matches(&args).expect("由同一份 Clap 命令解析");
    let selection = match (args.shell, args.profile) {
        (Some(program), _) => Selection::Shell(program),
        (None, Some(id)) => Selection::Profile(id),
        (None, None) => Selection::Default,
    };
    if crate::app::run(selection, args.shell_args, Logger::new(args.log_level)) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// 从配置字段目录生成子命令，字段的注释和数值范围共用。
fn config_command() -> Command {
    use crate::config::Settings;

    let defaults = Settings::default();
    let mut command = Command::new("config")
        .about("Query or change user settings")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(Command::new("defaults").about("Show the default TOML reference"));
    for field in Settings::fields() {
        let Some(cli) = &field.cli else { continue };
        let default = defaults
            .value(field)
            .map_or_else(|| "auto".to_owned(), |value| value.to_string());
        let mut help = format!("{}\n\n默认值 {default}", field.description);
        if let Some(range) = field.range {
            help.push_str(&format!("\n允许范围 {range}"));
        }
        command = command.subcommand(
            Command::new(cli.name)
                .about(field.brief)
                .long_about(help)
                .arg(
                    Arg::new("value")
                        .value_name("VALUE")
                        .allow_negative_numbers(true)
                        .help("Write an override. Omit to query the effective value"),
                )
                .arg(
                    Arg::new("reset")
                        .long("reset")
                        .action(ArgAction::SetTrue)
                        .conflicts_with("value")
                        .help("Remove the user override"),
                ),
        );
    }
    command
}

/// 配置命令可以在无图形环境中独立运行。
fn run_config(matches: &ArgMatches) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        app::paths::AppPaths,
        config::{ConfigError, Settings},
    };

    let (name, operation) = matches.subcommand().expect("Clap 要求配置子命令");
    if name == "defaults" {
        print!("{}", Settings::reference());
        return Ok(());
    }
    let (field, cli) = Settings::fields()
        .find_map(|field| {
            field
                .cli
                .as_ref()
                .filter(|cli| cli.name == name)
                .map(|cli| (field, cli))
        })
        .expect("Clap 子命令来自同一配置目录");
    let path = AppPaths::discover()
        .config_path()
        .ok_or(ConfigError::Unavailable)?;
    let settings = if let Some(value) = operation.get_one::<String>("value") {
        let value = (cli.parse)(value)
            .map_err(|error| format!("{}.{}: {error}", field.section, field.key))?;
        Settings::update(&path, field, Some(value))?
    } else if operation.get_flag("reset") {
        Settings::update(&path, field, None)?
    } else {
        Settings::read(&path)?
    };
    println!(
        "{}",
        settings
            .value(field)
            .map_or_else(|| "auto".to_owned(), |value| value.to_string())
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_arguments_keep_spaces_unicode_empty_values_and_option_prefixes() {
        let args = Args::try_parse_from([
            "moe",
            "--shell",
            "目录/测试 Shell",
            "--",
            "-NoLogo",
            "甲 乙",
            "",
            "--help",
        ])
        .expect("解析 Shell 及其参数");
        assert_eq!(args.shell, Some(PathBuf::from("目录/测试 Shell")));
        assert_eq!(args.shell_args, ["-NoLogo", "甲 乙", "", "--help"]);
    }

    #[test]
    fn shell_arguments_can_be_given_to_the_default_shell() {
        let args = Args::try_parse_from(["moe", "--", "-i"]).expect("为默认 Shell 解析参数");
        assert_eq!(args.shell, None);
        assert_eq!(args.shell_args, ["-i"]);
    }
}
