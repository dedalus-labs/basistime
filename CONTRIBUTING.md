# Contributing to realoj

Thanks for your interest in contributing! This document explains how to get involved.

## Quick Links

| Resource | Description |
|----------|-------------|
| [README](README.md) | Usage and installation |
| [Security Policy](SECURITY.md) | Reporting vulnerabilities |
| [Code of Conduct](CODE_OF_CONDUCT.md) | Community guidelines |

## AI Assistance Disclosure

> **If you use AI assistance to contribute, please disclose this in your PR.**

Maintainers calibrate review depth based on authorship. AI-generated code may have subtle bugs. Contributors should understand and be able to explain their code.

## Getting Started

1. **Fork and clone** the repository
2. **Install Rust**: `rustup update stable`
3. **Run tests**: `cargo test`
4. **Run lints**: `cargo clippy --all-targets`
5. **Format**: `cargo fmt`

## Development

```bash
# Clone your fork
git clone https://github.com/YOUR_USERNAME/realoj.git
cd realoj

# Run tests
cargo test

# Run tests with ClockBound feature
cargo test --features clockbound

# Lint
cargo clippy --all-targets --all-features

# Format check
cargo fmt -- --check
```

## Code Standards

All code must:

- Pass `cargo test`
- Pass `cargo clippy --all-targets`
- Pass `cargo fmt -- --check`
- Have doc comments on public items
- Include tests for new functionality

## Commit Messages

We use [Conventional Commits](https://conventionalcommits.org) for automated changelog generation:

```
<type>(<scope>): <description>
```

**Examples:**

```
feat(clockbound): add max_uncertainty enforcement
fix(assumed): handle negative offset edge case
docs: clarify commit_wait usage
```

**Types:**

| Type | Description | Triggers Release |
|------|-------------|------------------|
| `feat` | New feature | Minor bump |
| `fix` | Bug fix | Patch bump |
| `docs` | Documentation only | No release |
| `refactor` | Code refactoring | No release |
| `test` | Adding/updating tests | No release |
| `chore` | Maintenance | No release |

## Pull Requests

1. **Create a branch**: `git checkout -b feature/your-feature`
2. **Make changes** with tests
3. **Run the full test suite**: `cargo test --all-features`
4. **Push and open a PR** against `main`
5. **Address review feedback** promptly

PRs are squash-merged.

## What to Contribute

- **Documentation**: Improve doc comments, add examples
- **Testing**: Increase coverage, add edge cases
- **New backends**: Additional time sources (would need RFC discussion)

## Not Accepted

- Breaking API changes without discussion
- Dependencies that duplicate core functionality
- PRs without tests

## License

By contributing, you agree that your contributions will be licensed under the MIT License.

## Questions?

Open an issue with the `question` label.
