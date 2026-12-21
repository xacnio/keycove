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
apps and everything else under the PolyForm Strict License (see [LICENSE.md](LICENSE.md)). By sending
a contribution (a pull request, a patch or a translation) you agree that:

1. it is your own work, or you otherwise have the right to submit it under these terms;
2. it is licensed under the license of the folder it goes into; and
3. you also grant Alperen Çetin (xacnio), Keycove's maintainer, a perpetual, worldwide,
   non-exclusive, royalty-free and irrevocable license to use, modify, sublicense and distribute
   your contribution under other terms as well.

You keep your copyright.
