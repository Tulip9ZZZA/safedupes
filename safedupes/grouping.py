"""Duplicate detection and grouping for SafeDupes."""

from collections import defaultdict

from .models import DuplicateGroup, FileRecord
from .recommendations import recommend_keeper


def group_by_size(records: list[FileRecord]) -> dict[int, list[FileRecord]]:
    """Group file records by size.

    This is the first phase of duplicate detection - files with
    unique sizes cannot be duplicates.

    Args:
        records: List of file records

    Returns:
        Dictionary mapping size to list of records with that size
    """
    groups: dict[int, list[FileRecord]] = defaultdict(list)

    for record in records:
        if record.size >= 0:  # Include empty files
            groups[record.size].append(record)

    # Filter out groups with only one file (no possible duplicates)
    return {size: recs for size, recs in groups.items() if len(recs) > 1}


def group_by_digest(records: list[FileRecord]) -> dict[str, list[FileRecord]]:
    """Group file records by hash digest.

    This is the second phase - files with matching digests are
    exact duplicates (assuming cryptographic hash).

    Args:
        records: List of file records (should already have digests)

    Returns:
        Dictionary mapping digest to list of records with that digest
    """
    groups: dict[str, list[FileRecord]] = defaultdict(list)

    for record in records:
        if record.digest:  # Only include successfully hashed files
            groups[record.digest].append(record)

    # Filter out groups with only one file
    return {digest: recs for digest, recs in groups.items() if len(recs) > 1}


def find_duplicate_groups(
    records: list[FileRecord], min_group_size: int = 2
) -> list[DuplicateGroup]:
    """Find all duplicate groups in a list of file records.

    Uses two-phase detection:
    1. Group by size (files with unique sizes can't be duplicates)
    2. Group by SHA-256 digest within size groups

    Args:
        records: List of file records with computed hashes
        min_group_size: Minimum number of files to form a group

    Returns:
        List of DuplicateGroup objects
    """
    duplicate_groups: list[DuplicateGroup] = []

    # Phase 1: Group by size
    size_groups = group_by_size(records)

    # Phase 2: Within each size group, group by digest
    for size, sized_records in size_groups.items():
        digest_groups = group_by_digest(sized_records)

        for digest, grouped_records in digest_groups.items():
            if len(grouped_records) >= min_group_size:
                # Create duplicate group
                group = DuplicateGroup(
                    scan_id=grouped_records[0].scan_id,
                    digest=digest,
                    size=size,
                    count=len(grouped_records),
                    files=grouped_records,
                )

                # Recommend which file to keep
                keeper, reason = recommend_keeper(grouped_records)
                group.keeper_recommendation = keeper.path if keeper else None
                group.recommendation_reason = reason

                duplicate_groups.append(group)

    return duplicate_groups


def calculate_recoverable_bytes(groups: list[DuplicateGroup]) -> int:
    """Calculate total bytes recoverable by keeping one copy per group.

    Args:
        groups: List of duplicate groups

    Returns:
        Total bytes that could be recovered
    """
    return sum(group.recoverable_bytes for group in groups)


def format_bytes(size: int) -> str:
    """Format byte count in human-readable form.

    Args:
        size: Size in bytes

    Returns:
        Human-readable string (e.g., "1.5 GB")
    """
    value = float(size)
    for unit in ["B", "KB", "MB", "GB", "TB"]:
        if abs(value) < 1024.0:
            return f"{value:.1f} {unit}"
        value /= 1024.0
    return f"{value:.1f} PB"


def get_duplicate_summary(records: list[FileRecord]) -> dict[str, int | str]:
    """Get a summary of duplicate analysis.

    Args:
        records: List of file records

    Returns:
        Dictionary with summary statistics
    """
    groups = find_duplicate_groups(records)
    total_files = len(records)
    files_in_groups = sum(g.count for g in groups)
    recoverable = calculate_recoverable_bytes(groups)
    total_bytes = sum(r.size for r in records)

    return {
        "total_files": total_files,
        "files_with_duplicates": files_in_groups,
        "duplicate_groups": len(groups),
        "total_bytes": total_bytes,
        "recoverable_bytes": recoverable,
        "recoverable_formatted": format_bytes(recoverable),
    }
