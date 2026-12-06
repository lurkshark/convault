use std::{
    ffi::{OsStr, OsString},
    process::ExitCode,
};

const OVERVIEW: &str = "\
Convault (Context Vault) is a local vault for agents to share evidence, guidance,
and work across sessions. Agents use their own tools to observe and act.
Checked Python programs use the vault through a matching Monty worker.

Start with cv help setup to configure an agent and verify its first read.
Use cv help ctx for the checked Python API.

Usage
  cv COMMAND [ARGS]
  cv help [COMMAND | TOPIC]
  cv COMMAND --help

Setup       doctor, init, info
Programs    exec, run
Transfer    export, ingest
Recovery    backup, restore
Diagnostics probe

Topics      setup, ctx
";

const SETUP: &str = r#"Set up an agent with Convault

Convault stores Sources, Observations, Concerns, Assessments, Goals, Tasks
and shared guidance in a local SQLite vault. The agent runner supplies its
own provider tools, credentials, scheduling and authority for external actions.

Check the installation from the shell the agent will use. This example runs
the checked read in a temporary vault and cleans it up when the shell exits.

```sh
(
  set -eu
  cv doctor
  scratch=$(mktemp -d)
  trap 'rm -rf "$scratch"' EXIT
  cv init --vault "$scratch/vault"
  printf '%s\n' 'import ctx' 'ctx.read_guidance()' > "$scratch/read.py"
  printf '%s\n' '{}' > "$scratch/args.json"
  cv exec --vault "$scratch/vault" --actor setup-check --allow read \
    --file "$scratch/read.py" --args "$scratch/args.json"
)
```

The final report should have status "completed", value.ok true and
value.value.revision 1. See cv doctor --help if the worker check fails.

Configure the runner
  Give the runner the installed CLI and an absolute, persistent directory
  to pass as --vault. Use cv info --vault DIR to inspect an existing vault
  or cv init --vault DIR to create one. For example, use
  $HOME/.local/share/context-vault/default.
  Choose a stable --actor for each agent identity. Keep it consistent across
  sessions and retries.
  Set --allow to the comma-separated grants the role needs. The grants are
  independent.
    read    Inspect guidance, records, history and work state.
    work    Capture evidence, plan, claim and settle work.
    policy  Maintain Sources, Concerns and shared guidance.
  Start readers with read. Add work for agents that update evidence or work.
  Give policy only to the actors responsible for vault configuration.

Read guidance at the beginning of a session with ctx.read_guidance().
See cv help ctx for checked program signatures, including
ctx.revise_guidance for policy authors and ctx.read_text for Markdown views.

For planning or coordination, see cv run --help for planner.inbox,
worker.next and coordinator.brief.
"#;

const CTX: &str = "\
Checked Python programs import ctx. Use cv exec to run a local program or
cv run to run a saved script. The JSON from --args is bound as args.

Check the execution status first. A callback reply uses ok to indicate
success, value for its result, and error.code and error.message for a domain
failure. Mutations can also return a receipt. The execution report lists
receipts and any unresolved request IDs.

See the API contract for argument object shapes and operation semantics.
https://github.com/lurkshark/convault/blob/main/handoff/docs/03-api-and-execution.md

";

pub(super) fn dispatch(args: &[OsString]) -> Option<ExitCode> {
    let topic = match args {
        [arg] if arg == "help" || is_help_flag(arg) => None,
        [cmd, flag] if cmd == "help" && is_help_flag(flag) => None,
        [cmd, topic] if cmd == "help" => Some(topic),
        [cmd, flag] if is_help_flag(flag) => Some(cmd),
        [cmd, ..] if cmd == "help" => return Some(usage()),
        _ => return None,
    };

    match topic {
        None => print!("{OVERVIEW}"),
        Some(topic) => match topic.to_str() {
            Some("setup") => print!("{SETUP}"),
            Some("ctx") => print!("{CTX}{}", include_str!("../execute/ctx.pyi")),
            _ => {
                let Some(page) = topic.to_str().and_then(command_help) else {
                    eprintln!("Unknown help topic {topic:?}. Run cv --help for available topics.");
                    return Some(ExitCode::FAILURE);
                };
                println!("{page}");
            }
        },
    }
    Some(ExitCode::SUCCESS)
}

pub(super) fn usage() -> ExitCode {
    eprintln!("Usage\n  cv COMMAND [ARGS]\nRun cv --help for commands and setup.");
    ExitCode::FAILURE
}

fn is_help_flag(flag: &OsStr) -> bool {
    flag == "--help" || flag == "-h"
}

fn command_help(command: &str) -> Option<&'static str> {
    Some(match command {
        "doctor" => {
            "\
Check the installed Monty worker. Reports CLI version, build target, linked
SQLite version, and worker path, version and SHA-256 as JSON.

Usage
  cv doctor [--worker /absolute/path]

The worker is selected from --worker, MONTY_BINARY, or beside the resolved
CLI executable, in that order. Overrides must be absolute. An invalid
override returns a diagnostic. WORKER_NOT_FOUND means the selected file
is missing. WORKER_MISMATCH means the selected worker is incompatible."
        }
        "probe" => {
            "\
Run the synthetic Monty callback round trip with an explicit worker path.

Usage
  cv probe /absolute/path/to/monty"
        }
        "init" => {
            "\
Initialize a local vault directory or reopen an existing vault. Prints
vault metadata as JSON. Runs without Monty.

Usage
  cv init --vault DIR"
        }
        "info" => {
            "\
Report an initialized vault's ID, instance epoch, schema and SQLite settings
as JSON. Runs without Monty.

Usage
  cv info --vault DIR"
        }
        "exec" => {
            "\
Run a local checked Python program in a fresh Monty session. The JSON file
binds args. Use import ctx to call the vault API within the supplied grants.
The CLI prints a JSON execution report.

Usage
  cv exec --vault DIR --actor ACTOR --allow GRANTS --file PYTHON_FILE
          --args JSON_FILE [--worker /absolute/path]

GRANTS is a comma-separated list of read, work and policy. See cv help ctx
for the guest API and cv help setup for a runnable first example."
        }
        "run" => {
            "\
Run a saved or builtin script in a fresh Monty session. The caller's grants
are intersected with the script's ceiling. Select a stored revision with
--revision or omit it to use the latest. The report includes the revision used.

Usage
  cv run ALIAS --vault DIR --actor ACTOR --allow GRANTS --args JSON_FILE
         [--revision REVISION] [--worker /absolute/path]

Builtins
  planner.inbox       Read a planner's next change page with read.
  worker.next         Claim and load eligible context with read,work.
  coordinator.brief   Inspect source coverage, work and queues with read.

See the workflow examples for arguments and use cv help ctx for the guest API.
https://github.com/lurkshark/convault#claim-work-and-recover-an-interrupted-call"
        }
        "export" => {
            "\
Export exact local references as a Markdown knowledge pack with read.
The JSON selection supplies an items array of exact ItemRefs and can include
additional history, guidance and saved scripts.

Usage
  cv export --vault DIR --actor ACTOR --allow read --args JSON_FILE
            --output NEW_DIR"
        }
        "ingest" => {
            "\
Ingest one file under an explicit local root. Use a relative file path and
select the operation. JSON args supply the fields required by that mode.

Usage
  cv ingest --vault DIR --actor ACTOR --allow GRANTS --root DIR
            --file RELATIVE_PATH --operation MODE --args JSON_FILE

Modes using work are observation, assessment and script. Modes using
policy are source, concern and guidance."
        }
        "backup" => {
            "\
Create a SQLite backup of a vault for operational recovery.

Usage
  cv backup --vault DIR --output FILE"
        }
        "restore" => {
            "\
Restore a backup into a new vault directory and rotate its instance epoch.
Reconcile affected Goals and Tasks before resuming their work.

Usage
  cv restore --vault NEW_DIR --from FILE"
        }
        _ => return None,
    })
}
