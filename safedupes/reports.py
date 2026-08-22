"""Report generation for SafeDupes CLI."""

import json

from rich.console import Console
from rich.table import Table

from .grouping import format_bytes
from .models import DuplicateGroup, Scan


def format_path(path: str, max_length: int = 50) -> str:
    """Format a path for display, truncating if needed."""
    if len(path) <= max_length:
        return path
    # Show beginning and end
    keep_start = max_length // 2 - 2
    keep_end = max_length // 2 - 2
    return f"{path[:keep_start]}...{path[-keep_end:]}"


def print_scan_summary(
    scan: Scan, groups: list[DuplicateGroup], console: Console | None = None
) -> None:
    """Print a summary of scan results.

    Args:
        scan: Scan object
        groups: List of duplicate groups found
        console: Rich console (creates one if not provided)
    """
    if console is None:
        console = Console()

    console.print("\n[bold]Scan Summary[/bold]\n")

    # Basic stats
    console.print(f"  Scan ID: {scan.id}")
    console.print(f"  Status: {scan.status.value}")
    console.print(f"  Roots scanned: {len(scan.roots)}")
    console.print(f"  Files inspected: {scan.files_scanned}")
    console.print(f"  Total bytes: {format_bytes(scan.total_bytes)}")

    # Duplicate stats
    console.print(f"\n  [bold]Duplicate Groups: {len(groups)}[/bold]")
    console.print(f"  Recoverable: {format_bytes(sum(g.recoverable_bytes for g in groups))}")

    if scan.error_message:
        console.print(f"\n  [yellow]Warnings:[/yellow] {scan.error_message}")


def print_groups_table(
    groups: list[DuplicateGroup], console: Console | None = None, limit: int = 20
) -> None:
    """Print duplicate groups in a table format.

    Args:
        groups: List of duplicate groups
        console: Rich console
        limit: Maximum groups to show
    """
    if console is None:
        console = Console()

    if not groups:
        console.print("\n[yellow]No duplicate groups found.[/yellow]")
        return

    table = Table(title="Duplicate Groups", show_header=True, header_style="bold")
    table.add_column("Group ID", style="dim", width=8)
    table.add_column("Filename", width=30)
    table.add_column("Size", justify="right")
    table.add_column("Count", justify="center")
    table.add_column("Recoverable", justify="right")
    table.add_column("Keeper", width=40)

    for group in groups[:limit]:
        keeper_display = ""
        if group.keeper_recommendation:
            keeper_display = format_path(group.keeper_recommendation, 40)

        table.add_row(
            group.id[:8],
            format_path(group.filename, 30),
            format_bytes(group.size),
            str(group.count),
            format_bytes(group.recoverable_bytes),
            keeper_display,
        )

    console.print(table)

    if len(groups) > limit:
        console.print(f"\n[dim]... and {len(groups) - limit} more groups[/dim]")


def print_group_detail(group: DuplicateGroup, console: Console | None = None) -> None:
    """Print detailed information about a single duplicate group.

    Args:
        group: Duplicate group
        console: Rich console
    """
    if console is None:
        console = Console()

    console.print(f"\n[bold]Group {group.id}[/bold]")
    console.print(f"  Hash: {group.digest[:16]}...")
    console.print(f"  Size: {format_bytes(group.size)} ({group.size} bytes)")
    console.print(f"  Count: {group.count} files")
    console.print(f"  Recoverable: {format_bytes(group.recoverable_bytes)}")

    if group.recommendation_reason:
        console.print(f"\n  [green]{group.recommendation_reason}[/green]")

    console.print("\n  Files:")
    for _index, file_rec in enumerate(group.files):
        marker = "→" if file_rec.path == group.keeper_recommendation else " "
        style = "green" if file_rec.path == group.keeper_recommendation else ""
        console.print(f"    {marker} [{style}]{file_rec.path}[/]")


def export_json(data: dict[str, object], output_file: str | None = None) -> str:
    """Export data as JSON.

    Args:
        data: Dictionary to export
        output_file: Output file path (optional, returns string if None)

    Returns:
        JSON string or written file path
    """
    json_str = json.dumps(data, indent=2, default=str)

    if output_file:
        with open(output_file, "w") as f:
            f.write(json_str)
        return output_file

    return json_str


def create_scan_report(scan: Scan, groups: list[DuplicateGroup]) -> dict[str, object]:
    """Create a report dictionary for a scan.

    Args:
        scan: Scan object
        groups: List of duplicate groups

    Returns:
        Report dictionary
    """
    return {
        "scan": scan.to_dict(),
        "summary": {
            "total_files": scan.files_scanned,
            "total_bytes": scan.total_bytes,
            "duplicate_groups": len(groups),
            "recoverable_bytes": sum(g.recoverable_bytes for g in groups),
            "recoverable_formatted": format_bytes(sum(g.recoverable_bytes for g in groups)),
        },
        "groups": [g.to_dict() for g in groups],
    }
