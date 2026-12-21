# Security policy

Keycove holds people's passwords, so security reports get priority over everything else.

## Reporting a vulnerability

**Please do not open a public issue.** Report it privately through GitHub:
[Report a vulnerability](https://github.com/xacnio/keycove/security/advisories/new)
(the repository's *Security* tab, *Report a vulnerability*). If that doesn't work for you, email
[keycove@xacnio.dev](mailto:keycove@xacnio.dev) with "Security" in the subject.

Helpful to include:

* what an attacker can do, and what they need first (access to the synced files, the unlocked
  device, a malicious web page, …)
* the platform and version, and steps or a proof of concept
* whether you want to be credited, and under which name

**Never send real vault data, passwords or Secret Keys.** Make a test vault for the report.

## What happens next

* You get an answer within a week, usually sooner.
* We agree on a fix and a disclosure date together; 90 days is the default.
* Once a fixed version is out, the advisory is published and you are credited if you want to be.

Keycove is maintained by one person and has no bug bounty yet.

## Scope

In scope: the apps in this repository, the vault and sync formats, the crypto
([README](README.md#security)), autofill and passkey matching (a credential offered to the
wrong site or app), the browser extension and its native host.

Out of scope, as the threat model says: other programs of the same user while the vault is
unlocked, a device that is already compromised (root, jailbreak, malware with accessibility
access), and the security of Google Drive or iCloud themselves (they only ever see sealed files).

## Supported versions

Only the latest release gets security fixes.
