# Contributing

Thanks for taking a look. Ember is a project I build on my own, in a
private workspace where I also keep other games. This repository is
generated from that workspace at each release, so the way to contribute is
a little unusual.

## Issues

Issues are the best way to help: a bug, a question, something the docs
get wrong, an API that confused you. Please include:

- what you ran (the command, or a few lines of code);
- what you expected and what happened (the error or a screenshot);
- your OS, and the output of `rustc --version`;
- for the web build, the browser and anything in its console.

## Pull requests

Pull requests are welcome, but I do not merge them here: this repository
is overwritten at each release. Instead, I port the change into the
workspace by hand, credit you as a co-author (`Co-authored-by:` in the
commit), and it arrives here with the next release. I will say so on the
pull request and close it once the release is out.

To make that easy:

- keep a pull request to one change, with a test when it changes
  behaviour;
- run `make ci` first (format, clippy with warnings as errors, the
  architecture gates, every test);
- for a larger change, open an issue first, so I can say whether it fits
  before you spend time on it.

## How the code is organised

[DESIGN.md](DESIGN.md) covers the layers and the rules the gates check.
Code comments cite design decisions by number ("ADR-052"); each one is
summarised in [docs/decisions.md](docs/decisions.md). A change to the
design gets a new decision.

## Licence

By contributing, you agree that your contribution is licensed under the
same terms as the project: MIT or Apache-2.0, at the user's option.
