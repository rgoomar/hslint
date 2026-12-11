---
name: HLint parity mismatch
about: Report a file where hslint and HLint 3.11 produce different output or exit codes
title: "[parity] "
labels: bug
---

## Minimal reproducer

Paste a minimal `.hs` file that triggers the difference:

```haskell
module M where
```

If a `.hlint.yaml` file is needed, include the relevant snippet:

```yaml
```

## Command

```sh
hslint ...
hlint ...
```

## Output

**HLint 3.11 output (and exit code):**

```
```

**hslint output (and exit code):**

```
```

## Environment

- `hslint --version`:
- `hlint --version`:
- OS / architecture:
