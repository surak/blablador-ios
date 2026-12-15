# Security policy

Blablador talks to the research LLM gateway at Forschungszentrum Jülich and stores API keys and chats on your
own devices. If you find a security problem, please report it privately rather than in a public issue.

## Reporting a vulnerability

Use GitHub's private vulnerability reporting:
<https://github.com/surak/blablador-ios/security/advisories/new>

Or email the maintainer, Alexandre Strube, at the address in the [commits](https://github.com/surak/blablador-ios/commits/main)
of this repository.

Please include what you found, the platform and version (it is shown in the about screen and in `bla --version`),
and the steps to reproduce it. You will hear back within a week; please give time for a fix before disclosing.

## Supported versions

Only the newest release of each app receives fixes. Update through the app, the store, or the downloads on
<https://surak.github.io/blablador-ios/>.

## What is in scope

- The apps under `Blablador/` (Apple), `android/`, `desktop/`, `cli/` (`bla`), `xbox/` and `shared/`.
- How API keys, chats and files are stored and sent, and the install and update scripts in `docs/` and `scripts/`.

## What is not in scope

- The Blablador service itself; report those to the operators at Forschungszentrum Jülich.
- Problems that need an attacker who already controls your machine or your API key.
