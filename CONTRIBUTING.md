# Contributing to DAFRAP

First off, thank you for your interest in **DAFRAP**! We appreciate contributions from the open-source community to make AI agents safer, auditable, and deterministic.

## Code of Conduct
By participating, you are expected to uphold our [Code of Conduct](CODE_OF_CONDUCT.md).

---

## 🚀 Getting Started

### Prerequisites
- **Rust** (stable toolchain, 1.75+)
- **Python** (3.10+) for Python SDK and demo agent
- **Node.js** (18+) for TypeScript SDK

### Cloning and Building
```bash
git clone https://github.com/blaze9exe/dafrp.git
cd dafrp
cargo build --workspace
```

### Running Tests
```bash
cargo test --workspace
```

---

## 🛠️ Development Workflow

1. **Fork** the repository and create your feature branch from `main`:
   ```bash
   git checkout -b feature/amazing-feature
   ```
2. **Implement** your changes across the workspace (`dart-core`, `dart-proxy`, `dart-replay`, `dart-cli`, SDKs).
3. **Verify** all tests pass:
   ```bash
   cargo test --workspace
   ```
4. **Commit** your changes with clear commit messages:
   ```bash
   git commit -m "feat(proxy): add support for custom event filters"
   ```
5. **Push** to your fork and open a Pull Request against `main`.

---

## 📋 Pull Request Guidelines
- Ensure all tests pass without errors or warnings (`cargo test --workspace`).
- Include unit or integration tests for any new feature or bugfix.
- Keep PRs focused and well-scoped.
