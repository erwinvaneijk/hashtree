// SPDX-License-Identifier: EUPL-1.2
use std::collections::BTreeSet;
use std::collections::HashSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use chrono::Local;

use crate::algorithm::Algorithm;
use crate::cli::{
    AlgorithmSelection, Cli, Command as CliCommand, CommonArgs, CreateArgs, VerifyArgs,
};
use crate::encoding::DigestEncoding;
use crate::error::{AppError, AppResult};
use crate::hashing::{generate_digests, hash_file};
use crate::model::DirHasherResult;
use crate::persistence::{load_result, persist_result};
use crate::report::{pretty_print_result, print_digest_entry};
use crate::style::PersistenceStyle;
use crate::util::is_same_file;
use crate::verify::{index_result_refs, normalized_path_string};
use crate::{DEFAULT_ALGORITHM, VERSION};

#[derive(Debug, Clone)]
struct SharedCommandOptions {
    style: PersistenceStyle,
    algorithms: Vec<Algorithm>,
    encoding: DigestEncoding,
    verbose: bool,
    jobs: Option<usize>,
    paths: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
struct CreateCommand {
    shared: SharedCommandOptions,
    output: PathBuf,
    force: bool,
    compact_json: bool,
}

#[derive(Debug, Clone)]
struct VerifyCommand {
    shared: SharedCommandOptions,
    input: PathBuf,
    ignore_case: bool,
}

#[derive(Debug, Clone)]
enum AppCommand {
    Create(CreateCommand),
    Verify(VerifyCommand),
}

impl AppCommand {
    fn from_cli(cli: Cli) -> AppResult<Self> {
        match cli.command {
            CliCommand::Create(args) => Ok(Self::Create(resolve_create(args)?)),
            CliCommand::Verify(args) => Ok(Self::Verify(resolve_verify(args)?)),
        }
    }
}

fn resolve_create(args: CreateArgs) -> AppResult<CreateCommand> {
    Ok(CreateCommand {
        shared: resolve_common(args.common)?,
        output: args.output,
        force: args.force,
        compact_json: args.compact_json,
    })
}

fn resolve_verify(args: VerifyArgs) -> AppResult<VerifyCommand> {
    Ok(VerifyCommand {
        shared: resolve_common(args.common)?,
        input: args.input,
        ignore_case: args.ignore_case,
    })
}

fn resolve_common(common: CommonArgs) -> AppResult<SharedCommandOptions> {
    if let Some(0) = common.jobs {
        return Err(AppError::InvalidJobCount);
    }

    let mut algorithms = selected_algorithms(&common.algorithm_selection);
    if algorithms.is_empty() {
        algorithms.push(Algorithm::from_name(DEFAULT_ALGORITHM));
    }

    Ok(SharedCommandOptions {
        style: PersistenceStyle::parse(&common.style)?,
        algorithms,
        encoding: DigestEncoding::from_base64_flag(common.base64),
        verbose: common.verbose,
        // --single is a pool of one thread.
        jobs: if common.single { Some(1) } else { common.jobs },
        paths: common.paths,
    })
}

pub fn run(cli: Cli) -> ExitCode {
    let start = std::time::Instant::now();
    eprintln!("Version: {VERSION}");

    let command = match AppCommand::from_cli(cli) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(error.exit_code());
        }
    };

    let status = match command {
        AppCommand::Create(command) => match write_mode(&command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::from(error.exit_code())
            }
        },
        AppCommand::Verify(command) => match verify_mode(&command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::from(error.exit_code())
            }
        },
    };

    eprintln!("Done: {:.3}", start.elapsed().as_secs_f64());
    status
}

fn selected_algorithms(selection: &AlgorithmSelection) -> Vec<Algorithm> {
    let mut names = BTreeSet::new();

    if selection.all || selection.sha256 {
        names.insert(Algorithm::Sha256);
    }
    if selection.all || selection.sha1 {
        names.insert(Algorithm::Sha1);
    }
    if selection.all || selection.sha384 {
        names.insert(Algorithm::Sha384);
    }
    if selection.all || selection.sha512 {
        names.insert(Algorithm::Sha512);
    }
    if selection.all || selection.sha3_256 {
        names.insert(Algorithm::Sha3_256);
    }
    if selection.all || selection.sha3_384 {
        names.insert(Algorithm::Sha3_384);
    }
    if selection.all || selection.sha3_512 {
        names.insert(Algorithm::Sha3_512);
    }
    if selection.all || selection.md5 {
        names.insert(Algorithm::Md5);
    }
    if selection.all || selection.ripemd160 {
        names.insert(Algorithm::Ripemd160);
    }

    names.into_iter().collect()
}

fn write_mode(command: &CreateCommand) -> AppResult<()> {
    if matches!(command.shared.style, PersistenceStyle::Xml) {
        return Err(AppError::XmlNotSupported);
    }

    if command.output.exists() && !command.force {
        return Err(AppError::OutputExists(command.output.clone()));
    }

    let (digests, failure_count) = generate_digests(
        &command.shared.paths,
        &command.shared.algorithms,
        command.shared.jobs,
        command.shared.verbose,
    )?;
    persist_result(
        &command.output,
        command.shared.style,
        &digests,
        !command.compact_json,
        command.shared.encoding,
    )?;

    let summary_algorithms = digests
        .content
        .values()
        .next()
        .map(|digest| digest.algorithms_enum())
        .unwrap_or_else(|| command.shared.algorithms.clone());

    let output_hash = hash_file(&command.output, &summary_algorithms).map_err(|source| {
        AppError::HashOutputFile {
            path: command.output.clone(),
            source,
        }
    })?;
    let mut summary = DirHasherResult::default();
    summary
        .content
        .insert(command.output.to_string_lossy().to_string(), output_hash);

    let username = std::env::var("USER").unwrap_or_else(|_| "unknown".to_string());
    let mut stderr = io::stderr().lock();
    writeln!(&mut stderr, "Generated with hashtree (rust) by {username}")?;
    pretty_print_result(&summary, &mut stderr, command.shared.encoding)?;

    if failure_count > 0 {
        return Err(AppError::IncompleteManifest(failure_count));
    }
    Ok(())
}

fn verify_mode(command: &VerifyCommand) -> AppResult<()> {
    if matches!(command.shared.style, PersistenceStyle::Xml) {
        return Err(AppError::XmlNotSupported);
    }

    let verification = load_result(&command.input, command.shared.style)?;
    let verification_index = index_result_refs(&verification, command.ignore_case);

    // Files that cannot be read are left out, so they are reported as missing below.
    let (measured, _failure_count) = generate_digests(
        &command.shared.paths,
        &command.shared.algorithms,
        command.shared.jobs,
        command.shared.verbose,
    )?;
    let verify_eval = evaluate_verification(measured, command.ignore_case, &verification_index);

    let verification_not_matching_count =
        verification_index.len() - verify_eval.verification_match_keys.len();
    let difference_count = verify_eval.seen_missing_entries.len() + verification_not_matching_count;

    let mut out = io::stdout().lock();
    writeln!(out, "*** {} ***", Local::now().to_rfc2822())?;

    if difference_count == 0 {
        writeln!(out, "*** PASSED VERIFICATION ***")?;
        return Ok(());
    }

    if difference_count == 1
        && let Some(path) = single_difference_path(
            &verify_eval,
            &verification_index,
            verification_not_matching_count,
        )
        && is_same_file(Path::new(&path), &command.input)
    {
        writeln!(out, "*** PASSED VERIFICATION ***")?;
        writeln!(out, "Printing info on {}", command.input.display())?;
        if let Some((single_path, single_digests)) = verify_eval.single_printable_entry_for(&path) {
            let mut single = DirHasherResult::default();
            single.content.insert(single_path, single_digests);
            pretty_print_result(&single, &mut out, command.shared.encoding)?;
        } else if let Some(entry) = verification_index.values().find(|entry| entry.path == path) {
            let mut single = DirHasherResult::default();
            single
                .content
                .insert(entry.path.to_string(), entry.digests.clone());
            pretty_print_result(&single, &mut out, command.shared.encoding)?;
        }
        return Ok(());
    }

    writeln!(out, "There are differences.")?;

    writeln!(
        out,
        "These entries are seen, but missing in the {} list",
        command.input.display()
    )?;
    let mut seen_missing_entries = verify_eval.seen_missing_entries;
    seen_missing_entries.sort_by(|left, right| left.0.cmp(&right.0));
    for (path, digests) in seen_missing_entries {
        print_digest_entry(&path, &digests, &mut out, command.shared.encoding)?;
    }

    writeln!(
        out,
        "These entries are in the {} list, but not in the directory and/or files.",
        command.input.display()
    )?;
    let mut listed_missing_paths: Vec<&String> = verification_index
        .keys()
        .filter(|key| !verify_eval.verification_match_keys.contains(*key))
        .collect();
    listed_missing_paths.sort();
    for key in listed_missing_paths {
        if let Some(entry) = verification_index.get(key) {
            print_digest_entry(entry.path, entry.digests, &mut out, command.shared.encoding)?;
        }
    }

    Err(AppError::VerificationFailed)
}

struct VerifyEval {
    verification_match_keys: HashSet<String>,
    /// Measured files that do not match their manifest entry, or have none.
    seen_missing_entries: Vec<(String, crate::model::DigestResult)>,
}

impl VerifyEval {
    fn single_printable_entry_for(
        &self,
        path: &str,
    ) -> Option<(String, crate::model::DigestResult)> {
        self.seen_missing_entries
            .iter()
            .find(|(candidate_path, _)| candidate_path == path)
            .map(|(entry_path, digests)| (entry_path.clone(), digests.clone()))
    }
}

/// Split the measured digests into manifest keys that match and files that do not.
fn evaluate_verification(
    measured: DirHasherResult,
    ignore_case: bool,
    verification_index: &crate::verify::IndexedRefResult<'_>,
) -> VerifyEval {
    let mut verify_eval = VerifyEval {
        verification_match_keys: HashSet::with_capacity(verification_index.len()),
        seen_missing_entries: Vec::new(),
    };

    for (path, digest) in measured.content {
        let key = normalized_path_string(Path::new(&path), ignore_case);
        // `matches` compares only the algorithms both sides have, so it is symmetric.
        let matches = verification_index
            .get(&key)
            .is_some_and(|entry| digest.matches(entry.digests));
        if matches {
            verify_eval.verification_match_keys.insert(key);
        } else {
            verify_eval.seen_missing_entries.push((path, digest));
        }
    }

    verify_eval
}

fn single_difference_path(
    verify_eval: &VerifyEval,
    verification_index: &crate::verify::IndexedRefResult<'_>,
    verification_not_matching_count: usize,
) -> Option<String> {
    match (
        verify_eval.seen_missing_entries.len(),
        verification_not_matching_count,
    ) {
        (1, 0) => verify_eval
            .seen_missing_entries
            .first()
            .map(|(path, _)| path.clone()),
        (0, 1) => verification_index.iter().find_map(|(key, entry)| {
            (!verify_eval.verification_match_keys.contains(key)).then(|| entry.path.to_string())
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::algorithm::Algorithm;
    use crate::cli::AlgorithmSelection;

    use super::selected_algorithms;

    #[test]
    fn selected_algorithms_returns_expected_set() {
        let selection = AlgorithmSelection {
            sha256: true,
            md5: true,
            ..AlgorithmSelection::default()
        };

        let algorithms = selected_algorithms(&selection);
        assert_eq!(algorithms, vec![Algorithm::Md5, Algorithm::Sha256]);
    }

    #[test]
    fn selected_algorithms_all_includes_all_supported() {
        let selection = AlgorithmSelection {
            all: true,
            ..AlgorithmSelection::default()
        };

        let algorithms = selected_algorithms(&selection);
        assert_eq!(
            algorithms,
            vec![
                Algorithm::Md5,
                Algorithm::Sha1,
                Algorithm::Sha256,
                Algorithm::Sha384,
                Algorithm::Sha512,
                Algorithm::Sha3_256,
                Algorithm::Sha3_384,
                Algorithm::Sha3_512,
                Algorithm::Ripemd160,
            ]
        );
    }
}
