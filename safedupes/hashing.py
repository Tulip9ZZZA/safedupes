"""Chunked file hashing for SafeDupes."""

import hashlib
from pathlib import Path

from .config import Config, default_config
from .errors import FileMissingError, HashError


def compute_hash(path: str | Path, algorithm: str = "sha256", chunk_size: int | None = None) -> str:
    """Compute hash of a file using chunked reads.

    Args:
        path: Path to the file to hash
        algorithm: Hash algorithm to use (default: sha256)
        chunk_size: Size of chunks to read (default: from config)

    Returns:
        Hex digest of the file hash

    Raises:
        FileMissingError: If the file doesn't exist
        HashError: If hashing fails
    """
    config = (
        default_config
        if chunk_size is None
        else Config(
            hash_chunk_size=chunk_size,
            hash_algorithm=algorithm,
        )
    )

    path_obj = Path(path)

    if not path_obj.exists():
        raise FileMissingError(f"File not found: {path}", str(path))

    if not path_obj.is_file():
        raise HashError(f"Not a regular file: {path}", str(path))

    try:
        hasher = hashlib.new(algorithm)

        with open(path_obj, "rb") as f:
            while True:
                chunk = f.read(config.hash_chunk_size)
                if not chunk:
                    break
                hasher.update(chunk)

        return hasher.hexdigest()

    except PermissionError as e:
        raise HashError(f"Permission denied: {path}", str(path)) from e
    except OSError as e:
        raise HashError(f"IO error hashing {path}: {e}", str(path)) from e


def quick_signature(path: str | Path, sample_size: int = 4096) -> tuple[int, int, int]:
    """Compute a quick signature for preliminary duplicate detection.

    This samples the beginning, middle, and end of a file along with size
    to quickly filter out non-duplicates before full hashing.

    Args:
        path: Path to the file
        sample_size: Number of bytes to sample from each region

    Returns:
        Tuple of (file_size, start_hash, end_hash) where hashes are simple sums
    """
    path_obj = Path(path)

    if not path_obj.exists() or not path_obj.is_file():
        return (0, 0, 0)

    file_size = path_obj.stat().st_size

    if file_size == 0:
        return (0, 0, 0)

    try:
        with open(path_obj, "rb") as f:
            # Read beginning
            start_data = f.read(sample_size)
            start_hash = sum(start_data)

            # Read end
            if file_size > sample_size * 2:
                f.seek(-sample_size, 2)  # Seek from end
                end_data = f.read(sample_size)
                end_hash = sum(end_data)
            else:
                end_hash = start_hash

            return (file_size, start_hash, end_hash)

    except OSError:
        return (0, 0, 0)


def verify_file_unchanged(
    path: str | Path,
    expected_size: int,
    expected_mtime: float,
    expected_digest: str,
    chunk_size: int | None = None,
) -> bool:
    """Verify a file hasn't changed since scanning.

    Checks size, mtime, and full digest to ensure the file is identical
    to when it was scanned.

    Args:
        path: Path to verify
        expected_size: Expected file size
        expected_mtime: Expected modification time
        expected_digest: Expected SHA-256 digest
        chunk_size: Chunk size for hashing

    Returns:
        True if file matches all expected values

    Raises:
        FileMissingError: If file doesn't exist
        HashError: If verification fails
    """
    path_obj = Path(path)

    if not path_obj.exists():
        raise FileMissingError(f"File not found: {path}", str(path))

    stat = path_obj.stat()

    # Check size first (fastest)
    if stat.st_size != expected_size:
        return False

    # Check mtime (fast)
    if abs(stat.st_mtime - expected_mtime) > 1.0:  # 1 second tolerance
        return False

    # Full hash verification (slowest but definitive)
    actual_digest = compute_hash(path, "sha256", chunk_size)
    return actual_digest == expected_digest
