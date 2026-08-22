"""Typer command-line interface for SafeDupes."""

from dataclasses import replace
from pathlib import Path

import typer
from rich.console import Console

from .config import default_config
from .database import Database
from .grouping import calculate_recoverable_bytes, find_duplicate_groups
from .manifests import (
    create_manifest,
    get_restore_preview,
    load_manifest,
    restore_from_manifest,
    verify_quarantined_file,
)
from .models import DuplicateGroup, QuarantineStatus
from .quarantine import quarantine_group
from .reports import create_scan_report, export_json, print_groups_table, print_scan_summary
from .scanner import scan_with_hashing

app = typer.Typer(
    name="safedupes",
    help="Reclaim storage without losing control of your files.",
    add_completion=False,
)
console = Console()


def _find_group(db: Database, group_id: str) -> DuplicateGroup | None:
    """Return one persisted group by ID without trusting a caller-provided path."""

    for scan in db.get_scans(limit=100):
        for group in db.get_duplicate_groups_for_scan(scan.id):
            if group.id == group_id:
                return group
    return None


@app.command()
def scan(
    paths: list[str] = typer.Argument(..., help="Directories to scan for exact duplicates"),
    verbose: bool = typer.Option(False, "-v", "--verbose", help="Show duplicate group details"),
) -> None:
    """Scan only the folders you explicitly name; scanning never moves files."""

    config = default_config
    config.ensure_directories()
    invalid_paths = [path for path in paths if not Path(path).is_dir()]
    if invalid_paths:
        typer.echo(f"Not a readable directory: {invalid_paths[0]}", err=True)
        raise typer.Exit(code=2)
    typer.echo(f"Scanning {len(paths)} selected path(s). No files will be moved.")
    try:
        scan_result, records = scan_with_hashing(paths, config)
        groups = find_duplicate_groups(records)
        scan_result.duplicate_groups = len(groups)
        scan_result.recoverable_bytes = calculate_recoverable_bytes(groups)
        database = Database(config=config)
        database.save_scan(scan_result)
        database.save_file_records(records)
        database.save_duplicate_groups(groups)
        print_scan_summary(scan_result, groups, console)
        if verbose and groups:
            print_groups_table(groups, console)
    except (OSError, ValueError) as error:
        typer.echo(f"Scan failed: {error}", err=True)
        raise typer.Exit(code=1) from error


@app.command()
def report(
    scan_id: str | None = typer.Option(None, "--scan-id", help="Specific scan ID"),
    format_: str = typer.Option("table", "--format", "-f", help="Output format: table or json"),
    output: str | None = typer.Option(None, "-o", "--output", help="Output path for JSON"),
) -> None:
    """Show or export a persisted scan report."""

    database = Database(config=default_config)
    active_scan = (
        database.get_scan(scan_id) if scan_id else next(iter(database.get_scans(limit=1)), None)
    )
    if active_scan is None:
        typer.echo("No matching scan found. Run 'safedupes scan' first.", err=True)
        raise typer.Exit(code=1)
    groups = database.get_duplicate_groups_for_scan(active_scan.id)
    if format_ == "json":
        payload = export_json(create_scan_report(active_scan, groups), output)
        typer.echo(f"Report written to {output}" if output else payload)
        return
    if format_ != "table":
        typer.echo("Format must be 'table' or 'json'.", err=True)
        raise typer.Exit(code=2)
    print_scan_summary(active_scan, groups, console)
    print_groups_table(groups, console)


@app.command()
def groups(scan_id: str | None = typer.Option(None, "--scan-id", help="Specific scan ID")) -> None:
    """List the exact duplicate groups for a persisted scan."""

    database = Database(config=default_config)
    active_scan = (
        database.get_scan(scan_id) if scan_id else next(iter(database.get_scans(limit=1)), None)
    )
    if active_scan is None:
        typer.echo("No matching scan found.", err=True)
        raise typer.Exit(code=1)
    print_groups_table(database.get_duplicate_groups_for_scan(active_scan.id), console, limit=50)


@app.command()
def quarantine(
    group_id: str = typer.Argument(..., help="Duplicate group ID to review"),
    keep: str | None = typer.Option(None, "--keep", "-k", help="Path of the copy to retain"),
    execute: bool = typer.Option(
        False, "--execute", help="Actually move reviewed copies to quarantine"
    ),
) -> None:
    """Preview a quarantine by default; only ``--execute`` moves reviewed copies."""

    config = default_config
    config.ensure_directories()
    database = Database(config=config)
    group = _find_group(database, group_id)
    if group is None:
        typer.echo(f"Group not found: {group_id}", err=True)
        raise typer.Exit(code=1)
    dry_run = not execute
    actions = quarantine_group(group, keep, config, dry_run=dry_run)
    successful = [item for item in actions if item.status == QuarantineStatus.SUCCESS]
    failed = [item for item in actions if item.status == QuarantineStatus.FAILED]
    mode = "preview only" if dry_run else "executed"
    typer.echo(f"Quarantine {mode}: {len(successful)} ready/successful, {len(failed)} failed")
    for item in actions:
        label = "OK" if item.status == QuarantineStatus.SUCCESS else "FAILED"
        typer.echo(f"  [{label}] {item.original_path}")
        if item.error_message:
            typer.echo(f"         {item.error_message}")
    if execute and successful:
        manifest_path = create_manifest(successful, config.manifest_root)
        for item in successful:
            database.save_quarantine_action(item)
        typer.echo(f"Manifest created: {manifest_path}")
    elif dry_run:
        typer.echo("No files were moved. Re-run with --execute only after reviewing this preview.")


@app.command()
def restore(
    manifest_path: str = typer.Argument(..., help="Path to a SafeDupes quarantine manifest"),
    execute: bool = typer.Option(False, "--execute", help="Actually restore non-conflicting files"),
) -> None:
    """Preview or restore files without ever overwriting an existing destination."""

    preview = get_restore_preview(manifest_path)
    if "error" in preview:
        typer.echo(f"Could not load manifest: {preview['error']}", err=True)
        raise typer.Exit(code=1)
    conflicts = preview.get("conflicts", [])
    typer.echo(f"Manifest: {manifest_path}")
    typer.echo(f"Restorable files: {len(preview.get('files', []))}")
    typer.echo(f"Destination conflicts: {len(conflicts)}")
    if conflicts:
        typer.echo("Conflicts are skipped. SafeDupes never overwrites an existing file.")
    if not execute:
        typer.echo("No files were moved. Re-run with --execute to restore non-conflicting files.")
        return
    result = restore_from_manifest(manifest_path, dry_run=False, config=default_config)
    Database(config=default_config).save_restore_action(result)
    typer.echo(
        f"Restore complete: {result.files_restored} restored, {result.conflicts_detected} conflicts, "
        f"{result.files_failed} failed."
    )


@app.command()
def verify(
    manifest_path: str = typer.Argument(..., help="Path to a SafeDupes quarantine manifest"),
) -> None:
    """Verify that quarantined files still match their manifest fingerprints."""

    try:
        manifest = load_manifest(manifest_path)
    except OSError as error:
        typer.echo(f"Could not load manifest: {error}", err=True)
        raise typer.Exit(code=1) from error
    all_valid = True
    for entry in manifest["actions"]:
        if not isinstance(entry, dict):
            all_valid = False
            continue
        path = str(entry.get("quarantine_path", ""))
        valid = verify_quarantined_file(
            path, str(entry.get("digest", "")), int(entry.get("size", 0)), default_config
        )
        typer.echo(f"  [{'OK' if valid else 'FAILED'}] {Path(path).name}")
        all_valid = all_valid and valid
    if not all_valid:
        raise typer.Exit(code=1)


@app.command()
def doctor() -> None:
    """Check local directories and the no-network runtime configuration."""

    config = default_config
    try:
        config.ensure_directories()
        Database(config=config)
        test_file = config.quarantine_root / ".safedupes_write_check"
        test_file.touch(exist_ok=False)
        test_file.unlink()
    except OSError as error:
        typer.echo(f"Configuration check failed: {error}", err=True)
        raise typer.Exit(code=1) from error
    typer.echo("SafeDupes local configuration is ready.")
    typer.echo(f"  Database: {config.database_path}")
    typer.echo(f"  Quarantine: {config.quarantine_root}")
    typer.echo(f"  Web: http://{config.web_host}:{config.web_port}")


@app.command()
def web(
    host: str | None = typer.Option(
        None, "--host", help="Host to bind to; localhost is the default"
    ),
    port: int | None = typer.Option(None, "--port", help="Port to bind to"),
    demo: bool = typer.Option(False, "--demo", help="Clearly labelled demonstration data only"),
    reload: bool = typer.Option(False, "--reload", help="Enable development auto-reload"),
) -> None:
    """Start the SafeDupes interface locally; it never binds publicly by default."""

    config = replace(
        default_config,
        web_host=host or default_config.web_host,
        web_port=port or default_config.web_port,
        demo_mode=demo or default_config.demo_mode,
    )
    config.ensure_directories()
    typer.echo(f"Opening SafeDupes at http://{config.web_host}:{config.web_port}")
    typer.echo(
        "Demo data is clearly labelled and never accesses real files."
        if config.demo_mode
        else "Local file mode."
    )
    import uvicorn

    from .web import create_app

    uvicorn.run(
        create_app(config),
        host=config.web_host,
        port=config.web_port,
        reload=reload,
        log_level="info",
    )


if __name__ == "__main__":
    app()
