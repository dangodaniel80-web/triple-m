# Triple M

Triple M (`triple-m`) is an AI agent that finds the everyday problems developers have with AI tools and solves them, one capability at a time.

## Status

Early build (milestone 2). The command-line program lists the problem backlog. No capability solves a problem yet.

## Build and run

You need Rust (stable). Install it from https://rustup.rs.

```bash
cargo build --workspace
cargo run -p triple-m-cli -- list
cargo test --workspace
```

On Windows, use the same commands in PowerShell or Command Prompt.

## Problems

The seven developer problems and their evidence are in [`problems.json`](problems.json).

## Security checks

Run the repository checker from the repo root:

```bash
python3 tools/check_skill.py .
python3 -m unittest discover -s tools
```

On Windows, use `py -3` in place of `python3`.

## Previous version

The earlier research skill was removed. It is kept in git history: the last commit with it is `408c3b8`, tagged `research-tool-final`.

```bash
git show 408c3b8:skills/triple-m/SKILL.md
```

## License

Triple M is free and open source under the [MIT License](LICENSE).
