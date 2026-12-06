# Portainer

Your [Portainer](https://www.portainer.io)'s Docker environments: each environment, its containers with their state
and health, a container's details, a container started, stopped or restarted, and the stacks.

## Source

Written by hand from Portainer's documentation, read on 2026-12-04: Accessing the Portainer API
(<https://docs.portainer.io/api/access>), the API usage examples (<https://docs.portainer.io/api/examples>) and the
CE API reference (<https://api-docs.portainer.io/?edition=ce&version=2.45.4>). Portainer passes
`/api/endpoints/<id>/docker/...` on to the environment's Docker API, whose requests and answers are Docker's own: for
those, Docker's Engine API reference (<https://docs.docker.com/reference/api/engine/>). Labels and descriptions are
our own words.

## Signing in

- **Address**: your Portainer's, such as `https://portainer.example.com:9443`. On your own network, OpenDuct reaches
  it only when started with `--allow-private-network`.
- **Access token**: in Portainer, your user name (top right) → **My account** → **Access tokens** → **Add access
  token**; copy it at once. It is sent in the `X-API-Key` header and reaches what its user may.

## Actions

- **List environments** (`list_environments`): `Id` (what the container actions take), `Name`, `Type`, `URL`,
  `Status` (1 up, 2 down).
- **List containers** (`list_containers`): an environment's running containers, or every one with `all`; only those
  of a `health` (`unhealthy`, `starting`, `healthy`, `none`) or `state` (`running`, `exited`, `restarting` ...) when
  given. Each with `Id`, `Names`, `Image`, `State` and `Status` (`Up 3 hours (unhealthy)`).
- **A container's details** (`get_container`): `State` with `Health` (`Status`, `FailingStreak`, the last checks'
  `Log`), `RestartCount`, `Config`.
- **Start, stop or restart a container** (`control_container`): `what` is `start`, `stop`, `restart`, `kill`,
  `pause` or `unpause`; `wait_seconds` before a stop or restart kills it.
- **List stacks** (`list_stacks`): `Id`, `Name`, `EndpointId`, `Type` (1 Swarm, 2 Compose), `Status` (1 active, 2
  inactive).

## Not done

Creating and removing containers, images, volumes and networks, deploying and updating stacks, Kubernetes
environments, Edge, users and teams, and container logs (Docker sends them as a stream).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - two environments, the unhealthy
containers, a container's health, a restart, a container that is not there, two stacks, and a token Portainer does not
know.

```sh
openduct app check apps/portainer --bar 80
openduct app test apps/portainer
```
