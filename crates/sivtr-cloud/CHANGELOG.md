# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.14.0](https://github.com/Ariestar/sivtr/compare/sivtr-cloud-v0.13.0...sivtr-cloud-v0.14.0) - 2026-12-26

### Added

- *(thread)* introduce the Thread domain and native workbench ([#884](https://github.com/Ariestar/sivtr/pull/884))
- *(studio)* add session revisions, selective forks, cloud history and workbench ([#868](https://github.com/Ariestar/sivtr/pull/868))
- opt-in attachments and TUI lifecycle actions ([#855](https://github.com/Ariestar/sivtr/pull/855))
- *(sync)* validate cloud targets and report capacity ([#677](https://github.com/Ariestar/sivtr/pull/677))

### Fixed

- resolve Thread audit findings across daemon, sync, ACP and desktop ([#878](https://github.com/Ariestar/sivtr/pull/878))

### Other

- remove legacy web compatibility shims ([#877](https://github.com/Ariestar/sivtr/pull/877))
- unify archive, share, and web read paths ([#853](https://github.com/Ariestar/sivtr/pull/853))
- *(deps)* use zstd and humantime for cloud compression and durations ([#709](https://github.com/Ariestar/sivtr/pull/709))
- *(share)* one create path for scope and refs ([#708](https://github.com/Ariestar/sivtr/pull/708))
- *(cloud)* delete settings convenience wrappers ([#704](https://github.com/Ariestar/sivtr/pull/704))
- *(cloud)* build one runtime for settings and backend ([#700](https://github.com/Ariestar/sivtr/pull/700))
- *(cloud)* move cloud and share orchestration into core services ([#661](https://github.com/Ariestar/sivtr/pull/661))
- *(cloud)* move S3 transport and credentials into sivtr-cloud ([#655](https://github.com/Ariestar/sivtr/pull/655))
