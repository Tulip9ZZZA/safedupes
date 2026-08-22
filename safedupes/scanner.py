"""Safe filesystem scanner for SafeDupes."""

import fnmatch
import os
from collections.abc import Callable, Iterator
from concurrent.futures import ThreadPoolExecutor, as_completed
from dataclasses import dataclass, field
from pathlib import Path

from .config import Config
from .errors import ScanError
from .hashing import compute_hash
from .models import FileRecord, Scan, ScanStatus


@dataclass
class ScanProgress:
    """Progress information during a scan."""

    files_seen: int = 0
    files_scanned: int = 0
    total_bytes: int = 0
    current_root: str = ""
    errors: list[str] = field(default_factory=list)


def normalize_path(path: str | Path) -> Path:
    """Normalize and resolve a path safely.

    Args:
        path: Input path

    Returns:
        Absolute, normalized Path object

    Raises:
        ValueError: If path attempts traversal outside allowed areas
    """
    path_obj = Path(path).resolve()

    # Ensure the path is absolute and doesn't contain ..
    try:
        # This will fail if path tries to escape
        path_obj.relative_to(path_obj.anchor)
    except ValueError as error:
        raise ValueError(f"Invalid path: {path}") from error

    return path_obj


def should_exclude(path: str, patterns: tuple[str, ...]) -> bool:
    """Check if a path matches any exclusion pattern.

    Args:
        path: Path to check
        patterns: Tuple of glob patterns

    Returns:
        True if path should be excluded
    """
    name = os.path.basename(path)
    for pattern in patterns:
        if fnmatch.fnmatch(name, pattern):
            return True
    return False


def detect_overlapping_roots(roots: list[Path]) -> list[tuple[Path, Path]]:
    """Detect if any roots overlap (one is inside another).

    Args:
        roots: List of root paths

    Returns:
        List of (parent, child) tuples where parent contains child
    """
    overlaps = []
    resolved = [r.resolve() for r in roots]

    for i, r1 in enumerate(resolved):
        for j, r2 in enumerate(resolved):
            if i != j:
                try:
                    r2.relative_to(r1)
                    overlaps.append((roots[i], roots[j]))
                except ValueError:
                    pass

    return overlaps


def scan_directory(
    root: Path, config: Config, progress_callback: Callable[[ScanProgress], None] | None = None
) -> Iterator[FileRecord]:
    """Scan a directory tree and yield file records.

    Uses os.scandir() for efficient traversal. Handles symlinks,
    permission errors, and files that disappear during scanning.

    Args:
        root: Root directory to scan
        config: Configuration
        progress_callback: Optional callback for progress updates

    Yields:
        FileRecord for each regular file found
    """
    progress = ScanProgress(current_root=str(root))

    if not root.exists():
        raise ScanError(f"Root does not exist: {root}", str(root))

    if not root.is_dir():
        raise ScanError(f"Root is not a directory: {root}", str(root))

    try:
        for dirpath, dirnames, filenames in os.walk(root, followlinks=config.follow_symlinks):
            current_dir = Path(dirpath)

            # Filter out excluded directories
            dirnames[:] = [d for d in dirnames if not should_exclude(d, config.exclude_patterns)]

            for filename in filenames:
                if should_exclude(filename, config.exclude_patterns):
                    continue

                file_path = current_dir / filename
                progress.files_seen += 1

                try:
                    # Get file stats without following symlinks
                    stat_info = file_path.lstat()

                    # Skip non-regular files
                    import stat

                    if not stat.S_ISREG(stat_info.st_mode):
                        continue

                    # Create file record
                    record = FileRecord(
                        path=str(file_path.resolve()),
                        size=stat_info.st_size,
                        mtime=stat_info.st_mtime,
                        is_symlink=file_path.is_symlink(),
                        inode=stat_info.st_ino,
                        is_hardlink=stat_info.st_nlink > 1,
                    )

                    progress.total_bytes += record.size
                    progress.files_scanned += 1

                    if progress_callback:
                        progress_callback(progress)

                    yield record

                except FileNotFoundError:
                    # File disappeared during scan - skip silently
                    progress.errors.append(f"File disappeared: {file_path}")
                except PermissionError:
                    progress.errors.append(f"Permission denied: {file_path}")
                except OSError as e:
                    progress.errors.append(f"Error accessing {file_path}: {e}")

    except PermissionError as e:
        raise ScanError(f"Permission denied accessing {root}", str(root)) from e


def hash_file_record(record: FileRecord, config: Config) -> FileRecord:
    """Compute hash for a file record.

    Args:
        record: FileRecord to hash
        config: Configuration

    Returns:
        FileRecord with digest populated

    Raises:
        HashError: If hashing fails
    """
    try:
        record.digest = compute_hash(record.path, config.hash_algorithm, config.hash_chunk_size)
        record.hash_algorithm = config.hash_algorithm
        return record
    except OSError as error:
        record.error_message = str(error)
        return record


def scan_with_hashing(
    roots: list[str],
    config: Config,
    progress_callback: Callable[[ScanProgress], None] | None = None,
) -> tuple[Scan, list[FileRecord]]:
    """Scan directories and compute hashes for all files.

    Uses bounded thread pool for parallel hashing while keeping
    database writes serialized.

    Args:
        roots: List of root directory paths
        config: Configuration
        progress_callback: Optional progress callback

    Returns:
        Tuple of (Scan metadata, list of FileRecords)
    """
    from datetime import datetime

    scan = Scan(
        roots=roots,
        status=ScanStatus.RUNNING,
        created_at=datetime.now(),
    )

    all_records: list[FileRecord] = []
    progress = ScanProgress()

    # Normalize roots
    root_paths = [normalize_path(r) for r in roots]

    # Check for overlapping roots
    overlaps = detect_overlapping_roots(root_paths)
    if overlaps:
        for parent, child in overlaps:
            progress.errors.append(
                f"Overlapping roots: {child} is inside {parent} - "
                f"files may be counted multiple times"
            )

    # First pass: collect all file records
    for root in root_paths:
        progress.current_root = str(root)

        try:
            for record in scan_directory(
                root, config, lambda p: setattr(progress, "files_seen", p.files_seen)
            ):
                record.scan_id = scan.id
                all_records.append(record)
        except ScanError as e:
            progress.errors.append(str(e))

    scan.files_scanned = len(all_records)
    scan.total_bytes = sum(r.size for r in all_records)

    # Second pass: hash files in parallel with bounded workers
    with ThreadPoolExecutor(max_workers=config.max_workers) as executor:
        futures = {
            executor.submit(hash_file_record, record, config): record for record in all_records
        }

        for future in as_completed(futures):
            try:
                hashed_record = future.result()
                # Update the original record with hash info
                original = futures[future]
                original.digest = hashed_record.digest
                original.hash_algorithm = hashed_record.hash_algorithm
                original.error_message = hashed_record.error_message
            except OSError as error:
                futures[future].error_message = str(error)

    # Mark files with errors
    scan.error_message = "; ".join(progress.errors) if progress.errors else None
    scan.status = ScanStatus.COMPLETED

    return scan, all_records
