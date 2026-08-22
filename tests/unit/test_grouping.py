"""Unit tests for SafeDupes grouping module."""

from safedupes.grouping import (
    calculate_recoverable_bytes,
    find_duplicate_groups,
    format_bytes,
    group_by_digest,
    group_by_size,
)
from safedupes.models import FileRecord


class TestGroupBySize:
    """Tests for group_by_size function."""

    def test_group_unique_sizes(self):
        """Files with unique sizes should not be grouped."""
        records = [
            FileRecord(path="/a", size=100),
            FileRecord(path="/b", size=200),
            FileRecord(path="/c", size=300),
        ]

        result = group_by_size(records)
        assert len(result) == 0  # No groups

    def test_group_same_size(self):
        """Files with same size should be grouped."""
        records = [
            FileRecord(path="/a", size=100),
            FileRecord(path="/b", size=100),
            FileRecord(path="/c", size=200),
        ]

        result = group_by_size(records)
        assert 100 in result
        assert len(result[100]) == 2
        assert 200 not in result  # Only one file of this size


class TestGroupByDigest:
    """Tests for group_by_digest function."""

    def test_group_unique_digests(self):
        """Files with unique digests should not be grouped."""
        records = [
            FileRecord(path="/a", digest="aaa"),
            FileRecord(path="/b", digest="bbb"),
        ]

        result = group_by_digest(records)
        assert len(result) == 0

    def test_group_same_digest(self):
        """Files with same digest should be grouped."""
        records = [
            FileRecord(path="/a", digest="abc123"),
            FileRecord(path="/b", digest="abc123"),
            FileRecord(path="/c", digest="def456"),
        ]

        result = group_by_digest(records)
        assert "abc123" in result
        assert len(result["abc123"]) == 2


class TestFindDuplicateGroups:
    """Tests for find_duplicate_groups function."""

    def test_no_duplicates(self):
        """Should return empty list when no duplicates."""
        records = [
            FileRecord(path="/a", size=100, digest="aaa"),
            FileRecord(path="/b", size=200, digest="bbb"),
        ]

        groups = find_duplicate_groups(records)
        assert len(groups) == 0

    def test_exact_duplicates(self):
        """Should group files with same size and digest."""
        records = [
            FileRecord(path="/dir1/file.txt", size=100, digest="abc123"),
            FileRecord(path="/dir2/file.txt", size=100, digest="abc123"),
            FileRecord(path="/dir3/other.txt", size=200, digest="def456"),
        ]

        groups = find_duplicate_groups(records)
        assert len(groups) == 1
        assert groups[0].count == 2
        assert groups[0].size == 100

    def test_same_size_different_content(self):
        """Files with same size but different content should NOT be grouped."""
        records = [
            FileRecord(path="/a", size=100, digest="aaa"),
            FileRecord(path="/b", size=100, digest="bbb"),  # Same size, different hash
        ]

        groups = find_duplicate_groups(records)
        assert len(groups) == 0  # Not duplicates!

    def test_empty_files(self):
        """Empty files with same hash should be grouped."""
        records = [
            FileRecord(
                path="/empty1",
                size=0,
                digest="e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
            FileRecord(
                path="/empty2",
                size=0,
                digest="e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
        ]

        groups = find_duplicate_groups(records)
        assert len(groups) == 1
        assert groups[0].count == 2


class TestCalculateRecoverableBytes:
    """Tests for calculate_recoverable_bytes function."""

    def test_no_groups(self):
        """Zero bytes recoverable with no groups."""
        assert calculate_recoverable_bytes([]) == 0

    def test_single_group(self):
        """Calculate recoverable bytes for single group."""
        from safedupes.models import DuplicateGroup

        group = DuplicateGroup(
            size=1000,
            count=3,  # 3 copies, keep 1, recover 2
        )

        # recoverable = size * (count - 1) = 1000 * 2 = 2000
        assert calculate_recoverable_bytes([group]) == 2000


class TestFormatBytes:
    """Tests for format_bytes function."""

    def test_bytes(self):
        assert format_bytes(0) == "0.0 B"
        assert format_bytes(100) == "100.0 B"

    def test_kilobytes(self):
        assert format_bytes(1024) == "1.0 KB"
        assert format_bytes(1536) == "1.5 KB"

    def test_megabytes(self):
        assert format_bytes(1024 * 1024) == "1.0 MB"

    def test_gigabytes(self):
        assert format_bytes(1024 * 1024 * 1024) == "1.0 GB"

    def test_terabytes(self):
        assert format_bytes(1024 * 1024 * 1024 * 1024) == "1.0 TB"
