# Contributing to GameGirl

[Setup](docs/GETTING-STARTED.md) · [Local checks and CI](docs/DEVELOPMENT.md) · [Tests](docs/TESTING.md) · [日本語](docs/ja/CONTRIBUTING.md)

## Pull requests

- Keep each change focused on one behavior or documentation topic. Explain why it matters.
- Add a regression test for behavior changes. Cite the hardware reference or diagnostic ROM behind the expected result.
- Run the [local checks](docs/DEVELOPMENT.md#local-checks). Report commands, results and anything you could not verify. Distinguish mock devices from physical ones.
- Add dependencies only when they clearly reduce risk or complexity. Keep the default build independent of SDL2.

## Issues

For a bug, include the revision, OS, `rustc --version`, command, reproduction steps, expected and actual behavior, and relevant output. Identify the game by version or hash, or use a bundled fixture. For a feature request, describe the user-visible goal and how to test it.

Do not attach private ROMs, saves, camera images or sensitive logs. Follow the [security policy](SECURITY.md) for private reports.
