"""Custom exceptions for SafeDupes."""


class SafeDupesError(Exception):
    """Base exception for all SafeDupes errors."""

    pass


class ScanError(SafeDupesError):
    """Error during filesystem scanning."""

    def __init__(self, message: str, path: str | None = None):
        self.path = path
        super().__init__(message)


class HashError(SafeDupesError):
    """Error during file hashing."""

    def __init__(self, message: str, path: str | None = None):
        self.path = path
        super().__init__(message)


class QuarantineError(SafeDupesError):
    """Error during quarantine operation."""

    def __init__(
        self, message: str, original_path: str | None = None, quarantine_path: str | None = None
    ):
        self.original_path = original_path
        self.quarantine_path = quarantine_path
        super().__init__(message)


class RestoreError(SafeDupesError):
    """Error during restore operation."""

    def __init__(
        self, message: str, manifest_path: str | None = None, target_path: str | None = None
    ):
        self.manifest_path = manifest_path
        self.target_path = target_path
        super().__init__(message)


class FileChangedError(QuarantineError):
    """File changed after scan - cannot safely quarantine."""

    pass


class FileMissingError(SafeDupesError):
    """File no longer exists at expected path."""

    def __init__(self, message: str, path: str | None = None):
        self.path = path
        super().__init__(message)


class ConflictError(QuarantineError):
    """Destination file already exists - cannot overwrite."""

    pass


class DatabaseError(SafeDupesError):
    """Database operation error."""

    pass


class ValidationError(SafeDupesError):
    """Input validation error."""

    pass
