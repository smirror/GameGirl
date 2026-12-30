# GameGirl documentation

![GameGirl logo](images/gamegirl.png)

[Project overview](../README.md) · [日本語](ja/README.md)

## Play and configure

| I want to… | Start here |
| --- | --- |
| Install GameGirl and try a bundled ROM | [Getting started and troubleshooting](GETTING-STARTED.md) |
| Switch games, configure controls or resume a session | [Play guide](PLAY.md) and [controls](PLAY.md#controls) |
| Connect two systems on one computer | [Local link](PLAY.md#local-link) and [link demo](PLAY.md#link-demo) |
| Look up a command, cartridge type or save location | [Command line and saves](CONFIGURATION.md) |
| See what has been tested | [Games and resume](TESTING.md#games-and-resume) and [peripherals](TESTING.md#peripherals) |

## Develop and test

- [Local checks and CI](DEVELOPMENT.md) · [Tests and compatibility](TESTING.md) · [Contributing and reporting issues](../CONTRIBUTING.md)
- [Architecture and accuracy limits](ARCHITECTURE.md) · [Roadmap](../.planning/ROADMAP.md) · [Requirements](../.planning/REQUIREMENTS.md)

## Understand the hardware

These notes explain the hardware and the design choices behind the emulator. For what GameGirl actually implements, see [Architecture](ARCHITECTURE.md).

- [DMG hardware reference](gameboy_architecture_summary.md)
- [CPU instruction handling and peripheral design](dmg_core_design.md)
- [Specifications, reference implementations and test ROMs](hot_to_proceed.md)
