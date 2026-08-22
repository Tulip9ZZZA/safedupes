"""Keeper recommendation logic for SafeDupes.

Determines which file in a duplicate group should be kept based on:
1. Shortest path (prefer files closer to root)
2. Oldest modification time (prefer original over copies)
3. Most "canonical" filename (no "(1)", "copy", etc.)
"""

from pathlib import Path

from .models import FileRecord


def score_filename(filename: str) -> int:
    """Score a filename for canonicity. Higher is better.

    Penalizes filenames that look like copies:
    - Contains "(1)", "(2)", etc.
    - Contains "copy"
    - Contains "backup"

    Args:
        filename: Just the filename (not full path)

    Returns:
        Score (higher = more canonical)
    """
    name_lower = filename.lower()
    score = 0

    # Penalize copy indicators
    if "(1)" in name_lower or "(2)" in name_lower or "(3)" in name_lower:
        score -= 10
    if "copy" in name_lower:
        score -= 5
    if "backup" in name_lower:
        score -= 5
    if "duplicate" in name_lower:
        score -= 5

    # Bonus for shorter names (often more original)
    name_without_ext = Path(filename).stem
    score += max(0, 20 - len(name_without_ext))

    return score


def score_path_depth(path: str) -> int:
    """Score based on path depth. Shallower paths score higher.

    Args:
        path: Full file path

    Returns:
        Score (higher = shallower path)
    """
    parts = Path(path).parts
    # Invert: fewer parts = higher score
    return max(0, 100 - len(parts) * 5)


def recommend_keeper(files: list[FileRecord]) -> tuple[FileRecord | None, str]:
    """Recommend which file to keep from a duplicate group.

    Scoring criteria (in order):
    1. Prefer files without errors
    2. Prefer shortest path depth
    3. Prefer oldest modification time (likely original)
    4. Prefer canonical filename (no "copy", "(1)", etc.)

    Args:
        files: List of duplicate file records

    Returns:
        Tuple of (recommended file, reason string)
    """
    if not files:
        return None, "No files in group"

    if len(files) == 1:
        return files[0], "Only file in group"

    # Filter out files with errors first
    valid_files = [f for f in files if not f.error_message]
    if not valid_files:
        # All have errors, use all files anyway
        valid_files = files

    # Score each file
    scored: list[tuple[int, FileRecord, list[str]]] = []

    for f in valid_files:
        score = 0
        reasons = []

        # Path depth score
        depth_score = score_path_depth(f.path)
        score += depth_score
        if depth_score > 50:
            reasons.append("shallow path")

        # Modification time score (older = likely original)
        # Normalize by using rank among the group
        mtime_rank = sum(1 for other in valid_files if other.mtime < f.mtime)
        mtime_score = mtime_rank * 20
        score += mtime_score
        if mtime_rank == len(valid_files) - 1:
            reasons.append("oldest file")

        # Filename canonicity score
        name_score = score_filename(f.filename)
        score += name_score
        if name_score >= 15:
            reasons.append("canonical name")

        scored.append((score, f, reasons))

    # Sort by score descending
    scored.sort(key=lambda x: x[0], reverse=True)

    best = scored[0]
    keeper = best[1]

    # Build explanation
    if best[2]:
        reason = f"Recommended: {'; '.join(best[2])}"
    else:
        reason = "Recommended: best overall match"

    return keeper, reason
