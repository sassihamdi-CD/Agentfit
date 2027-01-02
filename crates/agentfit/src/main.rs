//! AgentFit CLI — local Ollama + OpenCode configuration doctor.

mod tui;

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, CommandFactory, Parser, Subcommand};

use agentfit_core::fix::{apply_plan, build_plan};
use agentfit_core::report::json as jreport;
use agentfit_core::report::text as treport;
use agentfit_core::{
    DoctorRequest, ProbeOptions, ThinkMode, run_doctor, run_test_command_with_options,
};

const EXIT_OK: u8 = 0;
/// Findings at high/critical severity, or a failed tool probe.
const EXIT_PROBLEMS: u8 = 2;
/// Fatal usage/runtime error.
const EXIT_ERROR: u8 = 1;
/// Tool probe was inconclusive (e.g. generation truncated by token limit).
const EXIT_INCONCLUSIVE: u8 = 3;

/// Clap value parser for `--think off|on|auto`.
fn parse_think_mode(value: &str) -> Result<ThinkMode, String> {
    ThinkMode::parse(value)
}

/// Clap value parser for a positive `--max-tokens`.
fn parse_max_tokens(value: &str) -> Result<u32, String> {
    let n: u32 = value
        .parse()
        .map_err(|_| format!("invalid max-tokens '{value}': expected a positive integer"))?;
    if n == 0 {
        return Err("max-tokens must be greater than zero".to_string());
    }
    Ok(n)
}

#[derive(Parser)]
#[command(
    name = "agentfit",
    version,
    about = "Diagnose local Ollama + OpenCode configuration mismatches",
    long_about = "AgentFit inspects Ollama and OpenCode configuration locally, compares native \
                  model context with allocated and configured context, tests tool calling, and \
                  proposes safe config repairs. No telemetry, no external APIs."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Args, Debug)]
struct CommonArgs {
    /// Path to a specific OpenCode config file (skips precedence discovery).
    #[arg(long, value_name = "PATH")]
    config: Option<PathBuf>,

    /// Ollama base URL or host (e.g. http://127.0.0.1:11434 or :11434).
    #[arg(long, value_name = "URL")]
    ollama_url: Option<String>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Diagnose environment, Ollama and OpenCode configuration.
    Doctor(DoctorArgs),
    /// Run a harmless synthetic tool-call test against one Ollama model.
    Test(TestArgs),
    /// Show or apply safe OpenCode configuration repairs.
    Fix(FixArgs),
}

#[derive(Args, Debug)]
struct DoctorArgs {
    #[command(flatten)]
    common: CommonArgs,

    /// Emit the stable JSON report instead of human text.
    #[arg(long)]
    json: bool,

    /// Also run the synthetic tool-call probe against the default Ollama model.
    #[arg(long)]
    test_tools: bool,

    /// Model to use for the tool probe (implies --test-tools).
    #[arg(long, value_name = "MODEL")]
    test_model: Option<String>,

    /// Per-request timeout in seconds for inventory calls.
    #[arg(long, default_value_t = 15, value_name = "SECS")]
    timeout: u64,

    /// Timeout for the tool-call probe in seconds (model loading can be slow).
    #[arg(long, default_value_t = 120, value_name = "SECS")]
    tool_timeout: u64,

    /// Include redacted raw request/response bodies for the tool probe.
    #[arg(short = 'v', long)]
    verbose: bool,
}

#[derive(Args, Debug)]
struct TestArgs {
    /// Ollama model name/tag to probe, e.g. qwen2.5-coder:7b-instruct.
    model: String,

    #[command(flatten)]
    common: CommonArgs,

    /// Emit JSON instead of human text.
    #[arg(long)]
    json: bool,

    /// Probe timeout in seconds (model loading can be slow).
    #[arg(long, default_value_t = 120, value_name = "SECS")]
    timeout: u64,

    /// Maximum generated tokens for the probe (Ollama options.num_predict).
    #[arg(
        long,
        default_value_t = agentfit_core::ollama::types::DEFAULT_PROBE_MAX_TOKENS,
        value_parser = parse_max_tokens,
        value_name = "N"
    )]
    max_tokens: u32,

    /// Ollama thinking mode: off sends think=false, on sends think=true,
    /// auto omits the field.
    #[arg(
        long,
        default_value = "off",
        value_parser = parse_think_mode,
        value_name = "off|on|auto"
    )]
    think: ThinkMode,

    /// Print the redacted raw request and raw model response.
    #[arg(short = 'v', long)]
    verbose: bool,
}

#[derive(Args, Debug)]
struct FixArgs {
    #[command(flatten)]
    common: CommonArgs,

    /// Show exact proposed changes without writing anything (default).
    #[arg(long, conflicts_with = "apply")]
    dry_run: bool,

    /// Apply the proposed changes after confirmation (or with --yes).
    #[arg(long)]
    apply: bool,

    /// Skip the interactive confirmation prompt (for scripts; implies approval).
    #[arg(long)]
    yes: bool,

    /// Emit JSON plan/result instead of human text.
    #[arg(long)]
    json: bool,

    /// Per-request timeout in seconds for inventory calls.
    #[arg(long, default_value_t = 15, value_name = "SECS")]
    timeout: u64,
}

fn build_request(common: &CommonArgs, timeout_secs: u64) -> Result<DoctorRequest, String> {
    let mut req = DoctorRequest::from_env().map_err(|e| e.to_string())?;
    if common.config.is_some() {
        req.config_path = common.config.clone();
    }
    if common.ollama_url.is_some() {
        req.ollama_url = common.ollama_url.clone();
    }
    req.request_timeout_secs = timeout_secs;
    Ok(req)
}

async fn run_doctor_cmd(args: DoctorArgs) -> ExitCode {
    let mut req = match build_request(&args.common, args.timeout) {
        Ok(req) => req,
        Err(e) => {
            eprintln!("agentfit: {e}");
            return ExitCode::from(EXIT_ERROR);
        }
    };
    req.test_tools = args.test_tools || args.test_model.is_some();
    req.test_model = args.test_model;
    req.tool_timeout_secs = args.tool_timeout;
    req.verbose = args.verbose;

    let report = match run_doctor(req).await {
        Ok(report) => report,
        Err(e) => {
            eprintln!("agentfit: doctor failed: {e}");
            return ExitCode::from(EXIT_ERROR);
        }
    };

    if args.json {
        println!("{}", jreport::render_doctor_json(&report));
    } else {
        print!("{}", treport::render_doctor_text(&report));
    }

    if report.summary.critical > 0 || report.summary.high > 0 {
        ExitCode::from(EXIT_PROBLEMS)
    } else {
        ExitCode::from(EXIT_OK)
    }
}

async fn run_test_cmd(args: TestArgs) -> ExitCode {
    let options = match ProbeOptions::validated(args.max_tokens, args.think) {
        Ok(options) => options,
        Err(e) => {
            eprintln!("agentfit: {e}");
            return ExitCode::from(EXIT_ERROR);
        }
    };

    let report = match run_test_command_with_options(
        &args.model,
        args.common.ollama_url.as_deref(),
        args.timeout,
        args.verbose,
        options,
    )
    .await
    {
        Ok(report) => report,
        Err(e) => {
            eprintln!("agentfit: test failed: {e}");
            return ExitCode::from(EXIT_ERROR);
        }
    };

    if args.json {
        println!("{}", jreport::render_test_json(&report));
    } else {
        print!("{}", treport::render_test_text(&report));
    }

    if report.ok {
        ExitCode::from(EXIT_OK)
    } else if report.verdict() == agentfit_core::ProbeOutcome::Inconclusive {
        // Truncated generation: the probe could not determine capability.
        ExitCode::from(EXIT_INCONCLUSIVE)
    } else {
        ExitCode::from(EXIT_PROBLEMS)
    }
}

async fn run_fix_cmd(args: FixArgs) -> ExitCode {
    // Fix planning needs the same collected facts as doctor, but never runs
    // the tool probe.
    let req = match build_request(&args.common, args.timeout) {
        Ok(mut req) => {
            req.test_tools = false;
            req
        }
        Err(e) => {
            eprintln!("agentfit: {e}");
            return ExitCode::from(EXIT_ERROR);
        }
    };

    let report = match run_doctor(req).await {
        Ok(report) => report,
        Err(e) => {
            eprintln!("agentfit: fix planning failed: {e}");
            return ExitCode::from(EXIT_ERROR);
        }
    };

    let plan = build_plan(&report);

    // Default mode is dry-run unless --apply is given.
    if !args.apply {
        if args.json {
            println!("{}", jreport::render_fix_plan_json(&plan));
        } else {
            print!("{}", treport::render_fix_text(&plan, None));
        }
        return ExitCode::from(EXIT_OK);
    }

    // --apply: show the exact plan first.
    if args.json {
        // For JSON consumers, emit the plan then the apply result as one doc.
        let result = if args.yes || confirm_interactive(&plan) {
            apply_plan(&plan)
        } else {
            eprintln!("Aborted: no changes written.");
            return ExitCode::from(EXIT_OK);
        };
        let payload = serde_json::json!({
            "plan": plan,
            "apply": result,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        );
        return if result.errors.is_empty() {
            ExitCode::from(EXIT_OK)
        } else {
            ExitCode::from(EXIT_ERROR)
        };
    }

    print!("{}", treport::render_fix_text(&plan, None));

    if plan.is_empty() {
        return ExitCode::from(EXIT_OK);
    }

    if !args.yes && !confirm_interactive(&plan) {
        println!("Aborted: no changes written.");
        return ExitCode::from(EXIT_OK);
    }

    let result = apply_plan(&plan);
    print!("{}", treport::render_fix_text(&plan, Some(&result)));

    if result.errors.is_empty() {
        ExitCode::from(EXIT_OK)
    } else {
        ExitCode::from(EXIT_ERROR)
    }
}

/// Ask for explicit approval. Returns false on EOF/non-yes input.
fn confirm_interactive(plan: &agentfit_core::fix::FixPlan) -> bool {
    print!(
        "\nApply {} change(s) to {} file(s)? Backups will be created. Type 'yes' to continue: ",
        plan.total_changes,
        plan.files.len()
    );
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let stdin = std::io::stdin();
    let mut handle = stdin.lock();
    if handle.read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim().to_ascii_lowercase().as_str(), "yes" | "y")
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Doctor(args)) => run_doctor_cmd(args).await,
        Some(Command::Test(args)) => run_test_cmd(args).await,
        Some(Command::Fix(args)) => run_fix_cmd(args).await,
        None => {
            if tui::is_interactive() {
                match tui::run() {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(e) => {
                        eprintln!("agentfit interactive error: {e}");
                        ExitCode::from(EXIT_ERROR)
                    }
                }
            } else {
                // Piped/CI invocation: never enter raw mode or the alt screen.
                // Print standard help so existing automation stays safe.
                let _ = Cli::command().print_help();
                println!();
                ExitCode::SUCCESS
            }
        }
    }
}
