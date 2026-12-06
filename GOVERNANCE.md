# Governance

OpenDuct is created and maintained by Ductile AI, Inc.

## Maintainers

Until the project has regular outside contributors, the maintainers are Ductile AI. Maintainers:

- review and merge pull requests - only maintainers merge, and every change to `main` goes through a pull request
  with every required check passed;
- decide the roadmap, releases and what is in or out of scope;
- handle security reports (see [SECURITY.md](SECURITY.md)) and enforce the [Code of Conduct](CODE_OF_CONDUCT.md);
- own the project's name, trademarks and repositories.

Every Contribution is made under the [Contributor License Agreement](CLA.md).

## How changes arrive today

Ductile AI writes OpenDuct in a working repository of its own and publishes it here. A release arrives as one pull
request holding everything since the release before, merged as one squashed commit once this repository's checks
pass. Such a pull request is opened and merged by maintainers; nobody outside Ductile AI reviews it. The history
of `main` is therefore one commit a release, and [CHANGELOG.md](CHANGELOG.md) is where what changed is written.

A pull request from anyone else is reviewed here by a maintainer. One that is accepted is carried into the working
repository, with its author named in the commit, and reaches `main` with the next release's pull request. No
outside pull request has been through this yet.

## Growing the project

OpenDuct is meant to become a community project. As regular contributors join, the intent is to invite them to
become maintainers, to write down how maintainers are added and how decisions are made, to merge their pull requests
here directly, and to update this document. Changes to
this document are made by pull request, like any other change.

## Decisions

Today most technical decisions are made by the maintainers as they work, and are recorded in `docs/` and in
[CHANGELOG.md](CHANGELOG.md). What is raised in this repository's issues and pull requests is decided there, in the
open. Where a decision changes how OpenDuct behaves on the wire, how it stores data or what it guarantees, it is
written up in `docs/`.
