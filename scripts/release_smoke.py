"""Safe end-to-end release smoke test using only a temporary directory."""

from pathlib import Path
from tempfile import TemporaryDirectory

from safedupes.config import Config
from safedupes.grouping import find_duplicate_groups
from safedupes.manifests import create_manifest, restore_from_manifest
from safedupes.models import QuarantineStatus
from safedupes.quarantine import quarantine_group
from safedupes.scanner import scan_with_hashing


def main() -> None:
    """Exercise a real SafeDupes workflow without touching any real folders."""

    with TemporaryDirectory(prefix="safedupes-release-") as temporary_name:
        root = Path(temporary_name)
        source = root / "source"
        copies = root / "copies"
        source.mkdir()
        copies.mkdir()
        (source / "Gamelofi.mp3").write_bytes(b"verified audio bytes")
        (copies / "Gamelofi (1).mp3").write_bytes(b"verified audio bytes")
        (copies / "Gamelofi (2).mp3").write_bytes(b"different audio bytes")
        config = Config(database_path=root / "state.db", quarantine_root=root / "quarantine")
        config.ensure_directories()

        scan, records = scan_with_hashing([str(source), str(copies)], config)
        groups = find_duplicate_groups(records)
        assert scan.files_scanned == 3
        assert len(groups) == 1
        group = groups[0]
        keeper = group.keeper_recommendation or group.files[0].path

        preview = quarantine_group(group, keep_path=keeper, config=config, dry_run=True)
        assert len(preview) == 1
        assert Path(preview[0].original_path).exists()

        actions = quarantine_group(group, keep_path=keeper, config=config, dry_run=False)
        assert len(actions) == 1 and actions[0].status == QuarantineStatus.SUCCESS
        manifest_path = create_manifest(actions, config.manifest_root)
        assert not Path(actions[0].original_path).exists()
        assert Path(actions[0].quarantine_path).exists()

        Path(actions[0].original_path).write_text("destination conflict", encoding="utf-8")
        conflict = restore_from_manifest(manifest_path, config=config, dry_run=False)
        assert conflict.conflicts_detected == 1
        assert Path(actions[0].quarantine_path).exists()

        Path(actions[0].original_path).unlink()
        restored = restore_from_manifest(manifest_path, config=config, dry_run=False)
        assert restored.files_restored == 1
        assert Path(actions[0].original_path).exists()
        print(
            "SafeDupes release smoke test passed: preview, quarantine, conflict protection, and restore."
        )


if __name__ == "__main__":
    main()
