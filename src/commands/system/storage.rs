//! `sivtr storage` command output.

use std::path::Path;

use anyhow::Result;
use sivtr_core::storage::{CacheEntry, StorageReport, VacuumReport};
use sivtr_core::workspace::home_dir;

use crate::cli::{
    StorageAction, StorageCommand, StoragePruneCacheArgs, StorageStatusArgs, StorageVacuumArgs,
};
use crate::output;

pub fn execute(command: &StorageCommand) -> Result<()> {
    match &command.action {
        StorageAction::Status(args) => status(args),
        StorageAction::Vacuum(args) => vacuum(args),
        StorageAction::PruneCache(args) => prune_cache(args),
    }
}

fn status(args: &StorageStatusArgs) -> Result<()> {
    let report = sivtr_core::storage::report(&home_dir())?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    print_report(&report);
    Ok(())
}

fn print_report(report: &StorageReport) {
    println!("sivtr home: {}", report.home);
    println!("total: {}", format_bytes(report.total_bytes));
    println!();

    println!("archive");
    print_size("database", report.archive.database_bytes, None);
    if report.archive.wal_bytes > 0 {
        print_size("wal", report.archive.wal_bytes, None);
    }
    if report.archive.available {
        print_size(
            "free pages",
            report.archive.reclaimable_bytes,
            Some("estimated reclaimable"),
        );
    } else {
        println!("  {:<14} {:>10}  (archive unavailable)", "free pages", "-");
    }
    println!();

    println!("cache");
    print_size(
        "legacy",
        report.cache.legacy_bytes,
        Some(&format!("{} files, reclaimable", report.cache.legacy_files)),
    );
    print_size("bm25 indexes", report.cache.bm25_bytes, Some("rebuildable"));
    print_size("listing", report.cache.listing_bytes, Some("rebuildable"));
    print_size("unclassified", report.cache.other_bytes, None);
    println!();

    println!("{:<16} {:>10}", "sets", format_bytes(report.sets_bytes));
    println!(
        "{:<16} {:>10}",
        "workspaces",
        format_bytes(report.workspaces_bytes)
    );
    println!("{:<16} {:>10}", "other", format_bytes(report.other_bytes));
    if report.legacy_archive_bytes > 0 {
        println!(
            "{:<16} {:>10}  (stale copy at the home root)",
            "legacy archive",
            format_bytes(report.legacy_archive_bytes)
        );
    }
    println!();

    println!(
        "reclaimable now: {}",
        format_bytes(report.reclaimable_bytes)
    );
    if report.archive.reclaimable_bytes > 0 {
        println!("  sivtr storage vacuum");
    }
    if report.cache.legacy_bytes > 0 {
        println!("  sivtr storage prune-cache --apply");
    }
    if report.cache.bm25_bytes > 0 {
        println!("  sivtr storage prune-cache --include-bm25 --apply");
    }
    println!();
    println!("provider-native session logs live outside this home and are not counted.");
}

fn print_size(label: &str, bytes: u64, note: Option<&str>) {
    match note {
        Some(note) => println!("  {label:<14} {:>10}  ({note})", format_bytes(bytes)),
        None => println!("  {:<14} {:>10}", label, format_bytes(bytes)),
    }
}

fn vacuum(args: &StorageVacuumArgs) -> Result<()> {
    let report: VacuumReport =
        sivtr_core::storage::vacuum(&sivtr_core::archive::db_path(), args.dry_run)?;
    if !report.exists {
        output::info("archive database does not exist; nothing to compact");
        return Ok(());
    }
    if !report.stats_available {
        output::warning("could not read archive page statistics; the database may be in use");
    }
    print_vacuum(&report);
    Ok(())
}

fn print_vacuum(report: &VacuumReport) {
    match report.after_bytes {
        Some(after) => {
            let freed = report.before_bytes.saturating_sub(after);
            output::success(format!(
                "compacted archive: {} -> {} (freed {})",
                format_bytes(report.before_bytes),
                format_bytes(after),
                format_bytes(freed)
            ));
        }
        _ => {
            println!("archive: {}", report.path);
            println!("database: {}", format_bytes(report.before_bytes));
            println!("reclaimable: {}", format_bytes(report.reclaimable_bytes));
            println!("dry run: run `sivtr storage vacuum` to compact");
        }
    }
}

fn prune_cache(args: &StoragePruneCacheArgs) -> Result<()> {
    let prune = sivtr_core::storage::prune_cache(&home_dir(), args.include_bm25, args.apply)?;
    if args.json {
        let report = serde_json::json!({
            "directory": &prune.directory,
            "include_bm25": args.include_bm25,
            "files": &prune.entries,
            "total_bytes": prune.total_bytes,
            "applied": prune.applied,
            "removed_files": prune.removed_files,
            "freed_bytes": prune.freed_bytes,
        });
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_cache(
            Path::new(&prune.directory),
            &prune.entries,
            prune.total_bytes,
        );
    }

    if prune.removed_files > 0 {
        output::success(format!(
            "removed {} cache files ({})",
            prune.removed_files,
            format_bytes(prune.freed_bytes)
        ));
    } else if args.apply {
        // Nothing to delete.
    } else if !prune.entries.is_empty() {
        output::hint("re-run with --apply to delete these files");
    }
    Ok(())
}

fn print_cache(cache_dir: &Path, entries: &[CacheEntry], total_bytes: u64) {
    if entries.is_empty() {
        output::info(format!(
            "no selected cache files in {}",
            cache_dir.display()
        ));
        return;
    }
    println!("cache: {}", cache_dir.display());
    println!(
        "{} cache files, {}",
        entries.len(),
        format_bytes(total_bytes)
    );
    for entry in entries.iter().take(10) {
        println!("  {:<34} {:>10}", entry.name, format_bytes(entry.bytes));
    }
    if entries.len() > 10 {
        println!("  ... and {} more", entries.len() - 10);
    }
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::format_bytes;

    #[test]
    fn byte_formatting_switches_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.0 GB");
    }
}
