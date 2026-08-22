# Contributing to SafeDupes

Thank you for considering contributing to SafeDupes! This document provides guidelines and instructions for contributors.

## Code of Conduct

- Be respectful and inclusive
- Focus on constructive feedback
- Prioritize user safety and data integrity
- Acknowledge that filesystem operations carry real risk

## Getting Started

1. Fork the repository
2. Create a virtual environment: `python -m venv .venv`
3. Install development dependencies: `pip install -e ".[dev]"`
4. Run tests: `pytest`
5. Create a feature branch: `git checkout -b feature/your-feature`

## Development Workflow

### Before Coding

- Check existing issues and pull requests
- Discuss major changes in an issue first
- Ensure your idea aligns with the project's scope and safety model

### Coding Standards

**Python:**
- Target Python 3.12+
- Use type hints for all function signatures
- Follow PEP 8 style (enforced by ruff)
- Write docstrings for public functions and classes
- Keep functions focused and testable

**Code Structure:**
```python
def example_function(param: str, count: int = 0) -> bool:
    """Brief description of what this function does.

    Args:
        param: Description of parameter
        count: Description of count

    Returns:
        Description of return value

    Raises:
        ValueError: When something goes wrong
    """
    # Implementation
```

**Testing:**
- Write unit tests for domain logic
- Write integration tests for filesystem operations
- Use `tempfile.TemporaryDirectory()` for all filesystem tests
- Never modify real user directories in tests
- Test both success and failure paths

### Running Quality Checks

```bash
# Format code
ruff format .

# Lint
ruff check . --fix

# Type check
mypy safedupes

# Run tests
pytest -v

# Build package
python -m build
```

All checks must pass before merging.

## Pull Request Guidelines

### PR Title

Use conventional commits format:
- `feat: add incremental rescans`
- `fix: handle symlink loops correctly`
- `docs: update README with security model`
- `test: add integration tests for quarantine`

### PR Description

Include:
1. **What** — Brief summary of changes
2. **Why** — Problem being solved
3. **How** — Key implementation details
4. **Testing** — How you tested it
5. **Screenshots** — For UI changes (if applicable)

### Review Process

1. Maintainer reviews code and tests
2. Automated checks must pass (lint, type, tests)
3. At least one approval required
4. Squash merge for clean history

## Architecture Principles

### Domain Logic Independence

Keep core logic independent from frameworks:
- Scanner, hasher, grouper should work without FastAPI or Typer
- Framework adapters live at the edges
- This enables direct testing of business logic

### Safety First

Filesystem operations are dangerous:
- Always verify before modifying
- Use atomic operations where possible
- Provide dry-run modes
- Create audit trails (manifests)
- Fail safely and report clearly

### Local-First

Core functionality must work offline:
- No required API keys
- No cloud dependencies
- SQLite for local persistence
- Optional integrations disabled by default

### Python Percentage

Maintain ≥80% Python LOC ratio:
- Prefer server-rendered templates over client JavaScript
- Keep CSS minimal and purposeful
- Move interaction logic to Python/HTMX where practical

## Testing Strategy

### Unit Tests

Test pure functions in isolation:
```python
def test_group_by_size():
    records = [
        FileRecord(path="/a", size=100),
        FileRecord(path="/b", size=100),
        FileRecord(path="/c", size=200),
    ]
    groups = group_by_size(records)
    assert len(groups[100]) == 2
    assert 200 not in groups
```

### Integration Tests

Test filesystem operations with temporary directories:
```python
def test_quarantine_flow(tmp_path):
    # Setup test files
    src = tmp_path / "original.txt"
    src.write_text("content")

    # Perform quarantine
    config = Config(quarantine_root=tmp_path / "quarantine")
    action = quarantine_file(str(src), group, config)

    # Verify results
    assert action.status == QuarantineStatus.SUCCESS
    assert not src.exists()
    assert Path(action.quarantine_path).exists()
```

### Web Tests

Test HTTP endpoints:
```python
async def test_dashboard_endpoint(async_client):
    response = await async_client.get("/")
    assert response.status_code == 200
    assert b"SafeDupes" in response.content
```

## Documentation

### README Updates

Update README.md when:
- Adding new CLI commands
- Changing configuration options
- Modifying safety behavior
- Adding limitations

### Docstrings

All public functions and classes need docstrings with:
- Brief description
- Args section for parameters
- Returns section for return values
- Raises section for exceptions

### Changelog

Add entry to CHANGELOG.md (when created) for:
- New features
- Breaking changes
- Bug fixes
- Security improvements

## Release Process

1. Update version in `pyproject.toml`
2. Add changelog entry
3. Run all quality checks
4. Create git tag: `git tag v0.1.0`
5. Push tag: `git push origin v0.1.0`
6. Build and publish to PyPI (optional)

## Questions?

Open an issue with the "question" label for:
- Clarification on requirements
- Implementation guidance
- Design decisions
- Testing strategies

## Thank You

Contributions make open-source software possible. Whether it's a typo fix, bug report, or new feature, your time and expertise are valued.
