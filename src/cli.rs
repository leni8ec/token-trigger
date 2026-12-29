use crate::commands::{self, Ctx, ProfileAddArgs};
use crate::error::{AppError, AppResult, EXIT_USAGE};
use crate::help;
use crate::paths::Paths;
use clap::{Parser, Subcommand};
use serde_json::json;

#[derive(Parser, Debug)]
#[command(
    name = "tt",
    version,
    disable_help_flag = true,
    disable_version_flag = true,
    about = "Start subscription usage windows with a minimal request"
)]
struct Cli {
    #[arg(long, global = true, value_name = "PATH")]
    config: Option<String>,
    #[arg(long, global = true)]
    json: bool,
    #[arg(long = "no-color", global = true)]
    no_color: bool,
    #[arg(long, global = true)]
    verbose: bool,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    #[command(alias = "ls")]
    List {
        #[arg(value_name = "PROFILE")]
        profiles: Vec<String>,
    },
    Scan,
    Models {
        #[arg(long, value_name = "MODEL")]
        model: Option<String>,
        #[arg(long, value_name = "LEVEL")]
        effort: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(value_name = "ARG")]
        args: Vec<String>,
    },
    #[command(alias = "t")]
    Trigger {
        #[arg(value_name = "PROFILE")]
        profiles: Vec<String>,
        #[arg(long)]
        all: bool,
        #[arg(long, short = 'n')]
        dry_run: bool,
        #[arg(long, value_name = "SECONDS")]
        timeout: Option<u64>,
    },
    #[command(alias = "s")]
    Schedule {
        #[arg(long, value_name = "DURATION")]
        every: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(value_name = "ARG")]
        args: Vec<String>,
    },
    #[command(alias = "pl")]
    Profile {
        #[command(subcommand)]
        cmd: ProfileCmd,
    },
    #[command(alias = "d")]
    Doctor {
        #[arg(value_name = "PROFILE")]
        profiles: Vec<String>,
    },
    Auth {
        #[command(subcommand)]
        cmd: AuthCmd,
    },
    Purge {
        #[arg(long, short = 'y')]
        yes: bool,
    },
}

#[derive(Subcommand, Debug)]
enum ProfileCmd {
    List,
    Add {
        name: String,
        #[arg(long, value_name = "PROVIDER")]
        provider: Option<String>,
        #[arg(long = "auth-dir", value_name = "PATH")]
        auth_dir: Option<String>,
        #[arg(long, value_name = "MODEL")]
        model: Option<String>,
        #[arg(long, value_name = "LEVEL")]
        effort: Option<String>,
        #[arg(long, value_name = "TEXT")]
        prompt: Option<String>,
        #[arg(long = "cli-path", value_name = "PATH")]
        cli_path: Option<String>,
        #[arg(long = "extra-arg", value_name = "ARG")]
        extra_args: Vec<String>,
        #[arg(long)]
        experimental: bool,
    },
    Use {
        name: String,
    },
    Unuse {
        name: String,
    },
    Default {
        name: Option<String>,
    },
    Remove {
        name: String,
    },
}

#[derive(Subcommand, Debug)]
enum AuthCmd {
    Login { profile: String },
}

fn canonical_command(token: &str) -> Option<&'static str> {
    match token {
        "list" | "ls" => Some("list"),
        "scan" => Some("scan"),
        "models" => Some("models"),
        "trigger" | "t" => Some("trigger"),
        "schedule" | "s" => Some("schedule"),
        "profile" | "pl" => Some("profile"),
        "doctor" | "d" => Some("doctor"),
        "auth" => Some("auth"),
        "purge" => Some("purge"),
        _ => None,
    }
}

fn takes_value(flag: &str) -> bool {
    matches!(
        flag,
        "--config"
            | "--model"
            | "--effort"
            | "--provider"
            | "--auth-dir"
            | "--prompt"
            | "--cli-path"
            | "--extra-arg"
            | "--every"
            | "--timeout"
    )
}

/// Determine the command path for help output from raw arguments.
pub fn detect_help_path(args: &[String]) -> Vec<String> {
    let mut positionals: Vec<String> = Vec::new();
    let mut skip_next = false;
    for a in args.iter().skip(1) {
        if skip_next {
            skip_next = false;
            continue;
        }
        if a == "--help" || a == "-h" {
            continue;
        }
        if a.starts_with("--") {
            if let Some((flag, _value)) = a.split_once('=') {
                let _ = flag;
            } else if takes_value(a) {
                skip_next = true;
            }
            continue;
        }
        if a.starts_with('-') {
            continue;
        }
        positionals.push(a.clone());
    }
    let mut path: Vec<String> = Vec::new();
    if let Some(first) = positionals.first() {
        if let Some(cmd) = canonical_command(first) {
            path.push(cmd.to_string());
            if let Some(second) = positionals.get(1) {
                let sub = match cmd {
                    "profile" => matches!(
                        second.as_str(),
                        "list" | "add" | "use" | "unuse" | "default" | "remove"
                    ),
                    "auth" => second == "login",
                    "schedule" => matches!(second.as_str(), "remove" | "clear" | "fire"),
                    "models" => matches!(second.as_str(), "set" | "reset"),
                    _ => false,
                };
                if sub && !(cmd == "schedule" && second == "fire") {
                    path.push(second.clone());
                }
            }
        }
    }
    path
}

pub fn run(args: Vec<String>) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    if args.len() <= 1 {
        print!("{}", help::general_help());
        return 0;
    }
    if args.iter().skip(1).any(|a| a == "-v" || a == "--version") {
        println!("{}", help::version_line());
        return 0;
    }
    if args.iter().skip(1).any(|a| a == "-h" || a == "--help") {
        let path = detect_help_path(&args);
        print!("{}", help::help_for_path(&path));
        return 0;
    }

    let cli = match Cli::try_parse_from(&args) {
        Ok(c) => c,
        Err(e) => {
            if json {
                let err = json!({"error": {"class": "usage", "message": e.to_string().trim()}});
                println!("{err}");
            } else {
                eprintln!("Error: {}", e.to_string().trim());
            }
            return EXIT_USAGE;
        }
    };

    let paths = Paths::discover().with_config_override(cli.config.as_deref());
    let ctx = Ctx::new(paths, cli.json, cli.verbose);
    let result = dispatch(&ctx, cli.command);
    match result {
        Ok(code) => code,
        Err(e) => {
            let message = crate::runner::redact_secrets(&e.message);
            if ctx.json {
                let err = json!({"error": {"class": e.class, "message": message}});
                println!("{err}");
            } else {
                eprintln!("Error: {message}");
            }
            e.exit_code
        }
    }
}

fn dispatch(ctx: &Ctx, command: Commands) -> AppResult<i32> {
    match command {
        Commands::List { profiles } => commands::cmd_list(ctx, &profiles),
        Commands::Scan => commands::cmd_scan(ctx),
        Commands::Models {
            model,
            effort,
            all,
            args,
        } => commands::cmd_models(ctx, &args, model.as_deref(), effort.as_deref(), all),
        Commands::Trigger {
            profiles,
            all,
            dry_run,
            timeout,
        } => commands::cmd_trigger(ctx, &profiles, all, dry_run, timeout),
        Commands::Schedule { every, all, args } => {
            commands::cmd_schedule(ctx, &args, every.as_deref(), all)
        }
        Commands::Profile { cmd } => match cmd {
            ProfileCmd::List => commands::cmd_profile_list(ctx),
            ProfileCmd::Add {
                name,
                provider,
                auth_dir,
                model,
                effort,
                prompt,
                cli_path,
                extra_args,
                experimental,
            } => commands::cmd_profile_add(
                ctx,
                ProfileAddArgs {
                    name,
                    provider,
                    auth_dir,
                    model,
                    effort,
                    prompt,
                    cli_path,
                    extra_args,
                    experimental,
                },
            ),
            ProfileCmd::Use { name } => commands::cmd_profile_use(ctx, &name),
            ProfileCmd::Unuse { name } => commands::cmd_profile_unuse(ctx, &name),
            ProfileCmd::Default { name } => commands::cmd_profile_default(ctx, name.as_deref()),
            ProfileCmd::Remove { name } => commands::cmd_profile_remove(ctx, &name),
        },
        Commands::Doctor { profiles } => commands::cmd_doctor(ctx, &profiles),
        Commands::Auth { cmd } => match cmd {
            AuthCmd::Login { profile } => commands::cmd_auth_login(ctx, &profile),
        },
        Commands::Purge { yes } => commands::cmd_purge(ctx, yes),
    }
}

#[allow(dead_code)]
fn _suppress(_: AppError) {}
