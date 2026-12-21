# Contributing to Keycove

Thanks for helping. Bug reports, translations, fixes and ideas are all welcome.

## Before you start

* **Security issues** go through [SECURITY.md](SECURITY.md), never a public issue.
* For anything larger than a small fix, open an issue first so we can agree on the approach. It
  saves you from writing code that cannot be merged.
* Never paste real vault data, passwords, Secret Keys or sync files into an issue or a test.
  Make a test vault.

## Working on the code

* `cargo test` must pass. Changes to the vault engine need tests in the crate they touch.
* The texts are shared between Android and iOS: change them in
  `android/app/src/main/res/values*/` (iOS-only ones in `ios/Strings/`), then run
  `python scripts/ios_strings.py` and `python scripts/check_strings.py`. Every text needs its
  English and Turkish version.
* The iPhone app must still build for iOS 15; see [ios/README.md](ios/README.md).
* Commit messages are one short line in the
  [Conventional Commits](https://www.conventionalcommits.org) style:
  `fix(android): keep the picker open after rotation`.

## Licensing of contributions

Keycove is under two licenses, by folder: the core in `crates/` under the GPL-3.0-or-later, the
apps and everything else under the PolyForm Strict License (see [LICENSE.md](LICENSE.md)). So that
the maintainer can publish your contribution under these licenses and in the app stores, every
contributor signs the [Contributor License Agreement](CLA.md) once:

* Open your pull request. The CLA bot comments on it and asks you to sign.
* Post the sentence it asks for. You keep your copyright; the agreement gives the maintainer a license
  to use your contribution.

Pull requests can't be merged until the CLA is signed. Issues need no CLA, but don't paste code you
want included in an issue: send it as a pull request.
