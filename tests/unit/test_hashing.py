"""Unit tests for SafeDupes hashing module."""

import hashlib
import tempfile
from pathlib import Path

import pytest

from safedupes.hashing import compute_hash, quick_signature, verify_file_unchanged


class TestComputeHash:
    """Tests for compute_hash function."""

    def test_hash_empty_file(self):
        """Empty file should hash to SHA-256 of empty input."""
        with tempfile.NamedTemporaryFile(delete=False) as f:
            path = Path(f.name)

        try:
            result = compute_hash(path)
            expected = hashlib.sha256(b"").hexdigest()
            assert result == expected
        finally:
            path.unlink()

    def test_hash_small_file(self):
        """Small file should hash correctly."""
        content = b"Hello, World!"
        with tempfile.NamedTemporaryFile(delete=False) as f:
            f.write(content)
            path = Path(f.name)

        try:
            result = compute_hash(path)
            expected = hashlib.sha256(content).hexdigest()
            assert result == expected
        finally:
            path.unlink()

    def test_hash_large_file_chunked(self):
        """Large file should be hashed in chunks with same result."""
        # Create a 2MB file
        content = b"A" * (2 * 1024 * 1024)
        with tempfile.NamedTemporaryFile(delete=False) as f:
            f.write(content)
            path = Path(f.name)

        try:
            # Hash with default chunk size (1MB)
            result = compute_hash(path, chunk_size=1024 * 1024)
            # Hash all at once for comparison
            expected = hashlib.sha256(content).hexdigest()
            assert result == expected
        finally:
            path.unlink()

    def test_hash_nonexistent_file(self):
        """Should raise FileMissingError for nonexistent file."""
        from safedupes.errors import FileMissingError

        with pytest.raises(FileMissingError):
            compute_hash("/nonexistent/path/file.txt")

    def test_hash_directory(self):
        """Should raise HashError for directory."""
        from safedupes.errors import HashError

        with tempfile.TemporaryDirectory() as tmpdir:
            with pytest.raises(HashError):
                compute_hash(tmpdir)


class TestQuickSignature:
    """Tests for quick_signature function."""

    def test_signature_empty_file(self):
        """Empty file should return zeros."""
        with tempfile.NamedTemporaryFile(delete=False) as f:
            path = Path(f.name)

        try:
            result = quick_signature(path)
            assert result == (0, 0, 0)
        finally:
            path.unlink()

    def test_signature_small_file(self):
        """Small file should return size and hashes."""
        content = b"Hello, World!"
        with tempfile.NamedTemporaryFile(delete=False) as f:
            f.write(content)
            path = Path(f.name)

        try:
            size, start_hash, end_hash = quick_signature(path)
            assert size == len(content)
            assert start_hash > 0
            assert end_hash > 0
        finally:
            path.unlink()

    def test_signature_identical_files(self):
        """Identical files should have same signature."""
        content = b"Test content for signature"

        with tempfile.NamedTemporaryFile(delete=False) as f1:
            f1.write(content)
            path1 = Path(f1.name)

        with tempfile.NamedTemporaryFile(delete=False) as f2:
            f2.write(content)
            path2 = Path(f2.name)

        try:
            sig1 = quick_signature(path1)
            sig2 = quick_signature(path2)
            assert sig1 == sig2
        finally:
            path1.unlink()
            path2.unlink()

    def test_signature_different_files(self):
        """Different files should have different signatures."""
        with tempfile.NamedTemporaryFile(delete=False) as f1:
            f1.write(b"Content A")
            path1 = Path(f1.name)

        with tempfile.NamedTemporaryFile(delete=False) as f2:
            f2.write(b"Content B")
            path2 = Path(f2.name)

        try:
            sig1 = quick_signature(path1)
            sig2 = quick_signature(path2)
            # Size might be same, but hashes should differ
            assert sig1 != sig2
        finally:
            path1.unlink()
            path2.unlink()


class TestVerifyFileUnchanged:
    """Tests for verify_file_unchanged function."""

    def test_verify_unchanged(self):
        """Should return True for unchanged file."""
        content = b"Test content"
        with tempfile.NamedTemporaryFile(delete=False) as f:
            f.write(content)
            path = Path(f.name)

        try:
            digest = hashlib.sha256(content).hexdigest()
            stat = path.stat()

            result = verify_file_unchanged(
                path,
                expected_size=len(content),
                expected_mtime=stat.st_mtime,
                expected_digest=digest,
            )
            assert result is True
        finally:
            path.unlink()

    def test_verify_changed_content(self):
        """Should return False for changed content."""
        with tempfile.NamedTemporaryFile(delete=False) as f:
            f.write(b"Original content")
            path = Path(f.name)

        try:
            stat = path.stat()
            original_digest = compute_hash(path)

            # Change content
            with open(path, "wb") as fw:
                fw.write(b"Modified content")

            result = verify_file_unchanged(
                path,
                expected_size=16,  # Original size
                expected_mtime=stat.st_mtime,
                expected_digest=original_digest,
            )
            assert result is False
        finally:
            path.unlink()

    def test_verify_missing_file(self):
        """Should raise FileMissingError for missing file."""
        from safedupes.errors import FileMissingError

        with pytest.raises(FileMissingError):
            verify_file_unchanged(
                "/nonexistent/file.txt",
                expected_size=100,
                expected_mtime=0,
                expected_digest="abc123",
            )
