//! The CLI adapter over the operation catalogue: every command group, leaf,
//! shortcut and dispatch comes from [`profilarr_catalog::visit`].

use std::future::Future;
use std::pin::Pin;

use clap::{ArgMatches, Args, Command, FromArgMatches};
use profilarr_catalog::cli::{CliOperation, GROUPS, Report, Touched, ctrl_c};
use profilarr_catalog::{Operation, Policy, Visitor, visit};
use profilarr_core::models::DatabaseId;
use profilarr_core::{Error, ProfilarrClient};

use crate::error::CliError;
use crate::outcome::Outcome;
use crate::output::{Noun, Receipt};

/// A parsed catalogue command, ready to run.
pub(crate) trait Invocation {
    /// The command's group and leaf name.
    fn path(&self) -> (&'static str, &'static str);

    /// The operation's one-line help.
    fn about(&self) -> &'static str;

    /// The operation's safety policy.
    fn policy(&self) -> Policy;

    /// Rejects arguments that cannot work, before any configuration loads.
    fn check(&self) -> Result<(), CliError>;

    /// Runs the operation and builds what the run reports.
    fn run<'a>(
        self: Box<Self>,
        client: &'a ProfilarrClient,
    ) -> Pin<Box<dyn Future<Output = Result<Outcome, CliError>> + 'a>>;
}

struct Parsed<O: CliOperation> {
    args: O::Args,
}

impl<O: CliOperation> Invocation for Parsed<O> {
    fn path(&self) -> (&'static str, &'static str) {
        let face = O::SPEC.adapters.cli();
        (face.group, face.name)
    }

    fn about(&self) -> &'static str {
        O::SPEC.about
    }

    fn policy(&self) -> Policy {
        O::SPEC.policy
    }

    fn check(&self) -> Result<(), CliError> {
        Ok(O::check(&O::params(&self.args))?)
    }

    fn run<'a>(
        self: Box<Self>,
        client: &'a ProfilarrClient,
    ) -> Pin<Box<dyn Future<Output = Result<Outcome, CliError>> + 'a>> {
        Box::pin(run::<O>(self.args, client))
    }
}

async fn run<O: CliOperation>(
    args: O::Args,
    client: &ProfilarrClient,
) -> Result<Outcome, CliError> {
    let output = match O::call(client, O::params(&args)).await {
        Ok(output) => output,
        Err(error) => {
            let note = O::MAY_HAVE_RUN.filter(|_| error.outcome_unknown());
            let error = CliError::from(error);
            return Err(match note {
                Some(note) => error.note(note),
                None => error,
            });
        }
    };
    let operation = O::SPEC.adapters.cli().name;
    match O::report(&args, &output)? {
        Report::Show => Outcome::shown(output, O::SPEC.view),
        Report::Failed(message) => {
            Ok(Outcome::shown(output, O::SPEC.view)?.failing(CliError::check_failed(message)))
        }
        Report::Receipt(touched) => Ok(Outcome::receipt(receipt(operation, touched))),
        Report::Queued { job_id, wait } => {
            let job_id =
                job_id.ok_or_else(|| CliError::runtime("Profilarr did not return the job id"))?;
            let receipt = Receipt::ids(operation, Noun::JOB, [job_id.get()]);
            match wait {
                Some(options) => {
                    let jobs = client.jobs();
                    let waited = tokio::select! {
                        biased;
                        () = ctrl_c() => {
                            return Ok(Outcome::receipt(receipt.queued())
                                .failing(CliError::wait_interrupted(job_id)));
                        }
                        waited = jobs.wait(job_id, options) => waited,
                    };
                    match waited {
                        Ok(_job) => Ok(Outcome::receipt(receipt)),
                        Err(error @ (Error::JobFailed { .. } | Error::JobCancelled { .. })) => {
                            Err(CliError::from(error))
                        }
                        // The wait ended, not the job.
                        Err(error) => Ok(Outcome::receipt(receipt.queued())
                            .failing(CliError::job_unsettled(job_id, &error))),
                    }
                }
                None => {
                    Ok(Outcome::receipt(receipt.queued()).failing(CliError::job_queued(job_id)))
                }
            }
        }
    }
}

fn receipt(operation: &'static str, touched: Touched) -> Receipt {
    match touched {
        Touched::Databases(ids) => Receipt::ids(
            operation,
            Noun::DATABASE,
            ids.into_iter().map(DatabaseId::get),
        ),
        Touched::Backups(names) => Receipt::ids(operation, Noun::BACKUP, names),
        Touched::Singleton => Receipt::singleton(operation),
    }
}

/// A catalogue sentence as a clap one-line help, which has no full stop.
fn summary(sentence: &'static str) -> &'static str {
    sentence.strip_suffix('.').unwrap_or(sentence)
}

/// Builds one leaf command from an operation's face and arguments.
fn leaf<O: CliOperation>(name: &'static str) -> Command {
    let mut command = O::Args::augment_args(Command::new(name))
        .about(summary(O::SPEC.about))
        .long_about(O::SPEC.long_about);
    if let Some(examples) = O::EXAMPLES {
        command = command.after_long_help(examples);
    }
    command
}

/// Adds the shortcut commands and the command groups, in catalogue order.
pub(crate) fn augment(command: Command) -> Command {
    struct Tree {
        shortcuts: Vec<Command>,
        leaves: Vec<Vec<Command>>,
    }
    impl Visitor for Tree {
        fn cli<O: CliOperation>(&mut self) {
            let face = O::SPEC.adapters.cli();
            if let Some(shortcut) = face.shortcut {
                self.shortcuts
                    .push(leaf::<O>(shortcut.name).about(summary(shortcut.about)));
            }
            if let Some(index) = GROUPS.iter().position(|group| group.name == face.group)
                && let Some(leaves) = self.leaves.get_mut(index)
            {
                leaves.push(leaf::<O>(face.name));
            }
        }
    }
    let mut tree = Tree {
        shortcuts: Vec::new(),
        leaves: GROUPS.iter().map(|_group| Vec::new()).collect(),
    };
    visit(&mut tree);
    let groups = GROUPS.iter().zip(tree.leaves).map(|(group, leaves)| {
        Command::new(group.name)
            .about(summary(group.about))
            .subcommand_required(true)
            .arg_required_else_help(true)
            .subcommands(leaves)
    });
    command.subcommands(tree.shortcuts).subcommands(groups)
}

/// Whether `name` is a shortcut or a command group.
pub(crate) fn has_command(name: &str) -> bool {
    struct Shortcut<'a>(&'a str, bool);
    impl Visitor for Shortcut<'_> {
        fn operation<O: Operation>(&mut self) {
            self.1 |= O::SPEC
                .adapters
                .cli()
                .shortcut
                .is_some_and(|shortcut| shortcut.name == self.0);
        }
    }
    let mut shortcut = Shortcut(name, false);
    visit(&mut shortcut);
    shortcut.1 || GROUPS.iter().any(|group| group.name == name)
}

/// Parses the matched catalogue command, given the top-level matches.
///
/// # Errors
///
/// Returns clap's error when no catalogue command matched or its arguments
/// do not parse.
pub(crate) fn invocation(matches: &ArgMatches) -> Result<Box<dyn Invocation>, clap::Error> {
    struct Find<'a> {
        top: &'a str,
        leaf: Option<(&'a str, &'a ArgMatches)>,
        matches: &'a ArgMatches,
        found: Option<Result<Box<dyn Invocation>, clap::Error>>,
    }
    impl Visitor for Find<'_> {
        fn cli<O: CliOperation>(&mut self) {
            if self.found.is_some() {
                return;
            }
            let face = O::SPEC.adapters.cli();
            let matches = if face
                .shortcut
                .is_some_and(|shortcut| shortcut.name == self.top)
            {
                self.matches
            } else {
                match self.leaf {
                    Some((leaf, matches)) if face.group == self.top && face.name == leaf => matches,
                    _ => return,
                }
            };
            self.found = Some(
                O::Args::from_arg_matches(matches)
                    .map(|args| Box::new(Parsed::<O> { args }) as Box<dyn Invocation>),
            );
        }
    }
    let Some((top, matches)) = matches.subcommand() else {
        return Err(clap::Error::new(clap::error::ErrorKind::MissingSubcommand));
    };
    let mut find = Find {
        top,
        leaf: matches.subcommand(),
        matches,
        found: None,
    };
    visit(&mut find);
    find.found
        .unwrap_or_else(|| Err(clap::Error::new(clap::error::ErrorKind::InvalidSubcommand)))
}
