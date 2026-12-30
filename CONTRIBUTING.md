# Contributing to Seny UI

Thank you for helping. Bug reports, skins and code are all welcome.

## Report a bug

[Open an issue](../../issues/new/choose) with:

- your Windows version (press <kbd>Win</kbd> + <kbd>R</kbd>, type `winver`)
- what you did, what you expected and what happened
- `%APPDATA%\Seny UI\log.txt`

> [!NOTE]
> The log can contain file names from your PC. Have a look before you post it.

## Share a skin

1. Write it with the [skin guide](docs/SKINS.md).
2. Put the folder in `skins/` and open a pull request with a screenshot.
3. Use only pictures and fonts you made or may share, and name their license.

Skins cannot start programs or read files outside their own folder. Please keep it that way in code changes too.

## Change the code

This branch, `main`, is the Windows version. The Mac version lives in the [`mac` branch](../../tree/mac).

```bash
cargo test -p seny-core
cargo build --release -p seny --target x86_64-pc-windows-gnu
```

Most work happens in `core`, which has no Windows code. You can see your change without Windows:

```bash
cargo run --release -p seny-core --example screens -- "wallpapers/First Light.jpg" out 1.5
cargo run --release -p seny-core --example skins   -- "wallpapers/First Light.jpg" out 1.5
```

- Keep pull requests small and about one thing.
- Try changes in `app` on a real Windows PC and say which version you used.
- Changed something people can see? Run `bash tools/readme-images.sh` and add a line to [CHANGELOG.md](CHANGELOG.md).

By contributing you agree that your work is released under the [MIT License](LICENSE).
