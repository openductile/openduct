# Examples

Each example works against any Kafka-protocol broker. Start OpenDuct first:

```sh
cargo run --release -p openduct -- serve --memory
```

| Example | Run it | What it shows |
|---|---|---|
| [sensor-telemetry](sensor-telemetry/src/main.rs) | `cargo run -p sensor-telemetry -- produce`, then `cargo run -p sensor-telemetry -- consume --from-beginning` | Simulated sensors sending readings, keyed by sensor so each one's readings stay in order on one partition, and a consumer following every partition with long polling. |
| [embedded-broker](embedded-broker/src/main.rs) | `cargo run -p embedded-broker -- ./edge-log` (it needs no separate broker) | OpenDuct inside your own program, with a durable log. Run it twice: the log survives restarts. |

`--bootstrap host:port` points an example at another broker.

[ci](ci) holds ready-made CI for workflows kept in a repository - GitHub Actions and GitLab CI that check and test
them on every change, push them to a test workspace after a merge and promote them to production - and two workflow
files to start from ([CI/CD for workflows](../docs/cicd.md)).

[cases](cases) holds a workflow with a goal and kept cases, and a changed version of it to compare
([kept cases](../docs/studio/cases.md)):

```sh
openduct workflow test examples/cases/month-end.yaml --cases
openduct workflow compare examples/cases/month-end.yaml examples/cases/month-end-counts-part-paid.yaml --cases examples/cases/month-end.cases
openduct workflow compare-models examples/cases/sort-a-message.yaml --cases --models small-1,large-1
openduct workflow test examples/cases/shop-assistant.yaml --cases    # an AI agent on recorded turns: no model asked
```
