"""Safe quarantine operations for SafeDupes.

Handles moving files to quarantine with:
- Pre-move verification (size, mtime, digest)
- Atomic rename when possible
- Safe cross-device copy with verification
- Never overwrites existing files
- Manifest creation for audit trail
"""

import os
import tempfile
import uuid
from datetime import datetime
from pathlib import Path

from .config import Config, default_config
from .errors import ConflictError, FileChangedError, FileMissingError, HashError, QuarantineError
from .hashing import compute_hash, verify_file_unchanged
from .models import DuplicateGroup, QuarantineAction, QuarantineStatus


def generate_quarantine_path(original_path: str, quarantine_root: Path) -> Path:
    """Generate a unique quarantine path for a file.

    Creates a structured path: quarantine_root/YYYY-MM-DD/uuid_filename

    Args:
        original_path: Original file path
        quarantine_root: Root quarantine directory

    Returns:
        Unique quarantine path that doesn't exist yet
    """
    today = datetime.now().strftime("%Y-%m-%d")
    date_dir = quarantine_root / today
    date_dir.mkdir(parents=True, exist_ok=True)

    original = Path(original_path)
    # Create unique filename with UUID prefix
    unique_name = f"{uuid.uuid4().hex[:8]}_{original.name}"
    quarantine_path = date_dir / unique_name

    # Ensure uniqueness (unlikely collision but be safe)
    counter = 0
    while quarantine_path.exists():
        counter += 1
        unique_name = f"{uuid.uuid4().hex[:8]}_{counter}_{original.name}"
        quarantine_path = date_dir / unique_name

    return quarantine_path


def atomic_rename(src: Path, dst: Path) -> bool:
    """Move a file on one filesystem without overwriting an existing destination.

    Args:
        src: Source path
        dst: Destination path

    Returns:
        True if successful

    Raises:
        OSError: If rename fails
    """
    try:
        # ``os.rename`` replaces an existing destination on POSIX systems. A hard
        # link gives us the same-filesystem atomicity we need while refusing a
        # pre-existing destination, then unlinking the old path completes the move.
        os.link(src, dst)
        src.unlink()
        return True
    except OSError:
        return False


def safe_cross_device_move(src: Path, dst: Path, chunk_size: int = 1024 * 1024) -> bool:
    """Safely move a file across devices.

    Uses copy-to-temp, sync, atomic-rename, verify, then-remove pattern.

    Args:
        src: Source path
        dst: Destination path
        chunk_size: Chunk size for copying

    Returns:
        True if successful

    Raises:
        QuarantineError: If move fails
    """
    # Calculate expected hash before moving
    try:
        expected_hash = compute_hash(src, "sha256", chunk_size)
    except Exception as e:
        raise QuarantineError(f"Failed to hash source file: {e}", str(src)) from e

    # Copy to temporary file in destination directory
    dst_dir = dst.parent
    dst_dir.mkdir(parents=True, exist_ok=True)

    temp_fd, temporary_name = tempfile.mkstemp(dir=dst_dir, prefix=".safedupes_tmp_")
    temp_path = Path(temporary_name)

    try:
        # Copy with explicit sync
        with os.fdopen(temp_fd, "wb") as temp_file:
            with open(src, "rb") as src_file:
                while True:
                    chunk = src_file.read(chunk_size)
                    if not chunk:
                        break
                    temp_file.write(chunk)
                temp_file.flush()
                os.fsync(temp_file.fileno())

        # Linking the temporary file to its final name refuses a destination that
        # appeared after the preflight check. ``os.rename`` would overwrite it on
        # POSIX, which is never acceptable for a recovery tool.
        try:
            os.link(temp_path, dst)
            temp_path.unlink()
        except FileExistsError as error:
            # Destination appeared - conflict!
            temp_path.unlink(missing_ok=True)
            raise ConflictError(f"Destination already exists: {dst}", str(src), str(dst)) from error

        # Verify copied file
        actual_hash = compute_hash(dst, "sha256", chunk_size)
        if actual_hash != expected_hash:
            dst.unlink(missing_ok=True)
            raise QuarantineError(
                f"Hash mismatch after copy. Expected {expected_hash[:16]}..., got {actual_hash[:16]}...",
                str(src),
                str(dst),
            )

        # Remove original only after successful verification
        try:
            src.unlink()
        except OSError:
            # Original removal failed - this is non-fatal
            # The file now exists in both places
            pass

        return True

    except Exception as e:
        # Cleanup temp file on any error
        temp_path.unlink(missing_ok=True)
        raise QuarantineError(f"Cross-device move failed: {e}", str(src), str(dst)) from e


def quarantine_file(
    file_path: str, group: DuplicateGroup, config: Config | None = None, dry_run: bool = False
) -> QuarantineAction:
    """Quarantine a single file from a duplicate group.

    Safety checks:
    1. File must still exist
    2. File must not have changed (size, mtime, digest)
    3. Destination must not already exist
    4. Move must be atomic or verified

    Args:
        file_path: Path to file to quarantine
        group: Duplicate group this file belongs to
        config: Configuration (optional)
        dry_run: If True, don't actually move, just record what would happen

    Returns:
        QuarantineAction with result
    """
    if config is None:
        config = default_config

    action = QuarantineAction(
        group_id=group.id,
        original_path=file_path,
        quarantine_path="",  # Will be set if successful
        size=group.size,
        mtime=0.0,
        digest=group.digest,
        manifest_path="",
    )

    src_path = Path(file_path)

    # Check 1: File must exist
    if not src_path.exists():
        action.status = QuarantineStatus.FAILED
        action.error_message = f"File no longer exists: {file_path}"
        return action

    # Get current stats for verification
    try:
        stat = src_path.stat()
        current_size = stat.st_size
        current_mtime = stat.st_mtime
    except OSError as e:
        action.status = QuarantineStatus.FAILED
        action.error_message = f"Cannot stat file: {e}"
        return action

    # Check 2: Verify file unchanged
    # Find the specific file record to get its original mtime
    file_record = None
    for f in group.files:
        if f.path == file_path:
            file_record = f
            break

    if file_record:
        # Quick checks first
        if current_size != file_record.size:
            action.status = QuarantineStatus.FAILED
            action.error_message = (
                f"File size changed: was {file_record.size}, now {current_size}. "
                f"File may have been modified."
            )
            return action

        if abs(current_mtime - file_record.mtime) > 1.0:
            action.status = QuarantineStatus.FAILED
            action.error_message = (
                "File modification time changed significantly. File may have been modified."
            )
            return action

        # Full hash verification immediately before a move closes the gap between
        # scanning and a destructive-looking action.
        try:
            if not verify_file_unchanged(
                src_path, file_record.size, file_record.mtime, file_record.digest
            ):
                action.status = QuarantineStatus.FAILED
                action.error_message = "File content changed after scan. Cannot safely quarantine."
                return action
        except FileMissingError:
            action.status = QuarantineStatus.FAILED
            action.error_message = "File disappeared during quarantine"
            return action
        except HashError as e:
            action.status = QuarantineStatus.FAILED
            action.error_message = f"Hash verification failed: {e}"
            return action

    # Generate destination path
    dst_path = generate_quarantine_path(file_path, config.quarantine_root)

    if dry_run:
        action.quarantine_path = str(dst_path)
        action.status = QuarantineStatus.SUCCESS
        action.error_message = "Dry run - no changes made"
        return action

    # Check 3: Destination must not exist (should be guaranteed by generation)
    if dst_path.exists():
        action.status = QuarantineStatus.FAILED
        action.error_message = f"Destination already exists: {dst_path}"
        return action

    # Check 4: Perform the move
    try:
        # Try atomic rename first (same filesystem)
        if not atomic_rename(src_path, dst_path):
            # Fall back to cross-device move
            safe_cross_device_move(src_path, dst_path, config.hash_chunk_size)

        # Success
        action.quarantine_path = str(dst_path)
        action.mtime = current_mtime
        action.status = QuarantineStatus.SUCCESS

    except ConflictError as e:
        action.status = QuarantineStatus.FAILED
        action.error_message = str(e)
    except FileChangedError as e:
        action.status = QuarantineStatus.FAILED
        action.error_message = str(e)
    except QuarantineError as e:
        action.status = QuarantineStatus.FAILED
        action.error_message = str(e)
    except Exception as e:
        action.status = QuarantineStatus.FAILED
        action.error_message = f"Unexpected error: {e}"

    return action


def quarantine_group(
    group: DuplicateGroup,
    keep_path: str | None = None,
    config: Config | None = None,
    dry_run: bool = False,
) -> list[QuarantineAction]:
    """Quarantine all extra copies in a duplicate group.

    Args:
        group: Duplicate group to process
        keep_path: Path of file to keep (default: use recommendation)
        config: Configuration
        dry_run: If True, don't actually move files

    Returns:
        List of QuarantineAction results (one per file attempted)
    """
    if config is None:
        config = default_config

    actions: list[QuarantineAction] = []

    # Determine which file to keep
    keeper: str | None
    if keep_path:
        keeper = keep_path
    elif group.keeper_recommendation:
        keeper = group.keeper_recommendation
    else:
        # Keep the first file by default
        keeper = group.files[0].path if group.files else None

    # Quarantine all files except the keeper
    for file_record in group.files:
        if file_record.path == keeper:
            continue

        action = quarantine_file(file_record.path, group, config, dry_run)
        actions.append(action)

    return actions
